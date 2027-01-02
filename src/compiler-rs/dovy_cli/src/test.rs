// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy test` (chapter 19.12).
//!
//! The project is checked twice: as the program alone, which must compile
//! without its test code (so that nothing outside test code can depend on
//! it, 19.2), then as the test view. The test view gets a generated runner
//! in the root package. It runs the selected tests in waves of at most
//! `--jobs` fibers, each in `catchFailure` and `timeout`, and prints one
//! marker line per result, which this module reads back.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dovy_hir::testing::{Profile, TestDecl, TestView, test_fn_name, tests_kept};

use crate::{Failure, project, testrun};

#[derive(clap::Args)]
pub struct TestArgs {
    /// Run only the tests whose package or name contains this text, or
    /// the one test with exactly this name.
    pub filter: Option<String>,
    /// At most this many tests at once; the default is the number of cores.
    #[arg(long)]
    pub jobs: Option<usize>,
    /// Stop after the first failure.
    #[arg(long)]
    pub fail_fast: bool,
    /// Only the tests with this `@Tag`.
    #[arg(long)]
    pub tag: Vec<String>,
    /// Leave out the tests with this `@Tag`.
    #[arg(long)]
    pub skip_tag: Vec<String>,
    /// Run the tests against the optimized build.
    #[arg(long)]
    pub release: bool,
    /// Only the tests affected by uncommitted changes.
    #[arg(long)]
    pub changed: bool,
    /// Measure line coverage of the project's own files: a report per
    /// file, and `target/test/lcov.info` for editors and CI.
    #[arg(long)]
    pub coverage: bool,
    /// Fail when line coverage is below this percentage (implies
    /// `--coverage`).
    #[arg(long, value_name = "PERCENT")]
    pub coverage_min: Option<f64>,
    /// Only the documentation examples.
    #[arg(long)]
    pub doc: bool,
    /// Build the tests for this target, such as `linux-arm64`, and run
    /// them through the target's runner (`[target.NAME] runner` in
    /// dovy.toml, or qemu or wine when installed).
    #[arg(long, value_name = "NAME")]
    pub target: Option<String>,
    /// The chip whose memory the tests are laid out in, for a target with
    /// no operating system (chapter 23.8), instead of that of `dovy.toml`.
    #[arg(long, value_name = "NAME")]
    pub chip: Option<String>,
    /// Run the tests once on each of these devices, such as
    /// `cuda,metal,cpu`: the one `gpu.Device.best()` opens (chapter 27.7). A
    /// device this machine does not have is said to be skipped.
    #[arg(long, value_name = "DEVICE[,DEVICE]", conflicts_with_all = ["no_run", "watch", "doc", "coverage", "coverage_min"])]
    pub device: Option<String>,
    /// Build the test runner and stop: its path is printed.
    #[arg(long)]
    pub no_run: bool,
    /// In a workspace, test the members of these groups (`kafka`,
    /// `drivers,kafka`, or `all`), chapter 12.6.
    #[arg(long, value_name = "GROUP[,GROUP]")]
    pub group: Option<String>,
    /// In a workspace, test this one member.
    #[arg(short = 'p', long = "package", value_name = "MEMBER")]
    pub package: Option<String>,
    /// The member this `dovy` was started for by the `dovy` testing the
    /// workspace.
    #[arg(long, hide = true, value_name = "DIR")]
    pub member: Option<PathBuf>,
    /// How results are reported: `human`, or `teamcity` service messages on
    /// standard output, one tree node per file and per test, as each test
    /// ends (IDE test trees read them).
    #[arg(long, value_enum, default_value_t = Format::Human)]
    pub format: Format,
    /// Run each test as a deterministic simulation (chapter 19.9) under
    /// this many schedules, each picked by a seed, to find interleavings
    /// that fail; a failure names its seed for `--schedule`.
    #[arg(long, value_name = "SCHEDULES", num_args = 0..=1, default_missing_value = "20")]
    pub race: Option<u32>,
    /// Run each test as a deterministic simulation under the one schedule
    /// this seed picks, which replays a failure `--race` found.
    #[arg(long, value_name = "SEED", conflicts_with = "race")]
    pub schedule: Option<i64>,
    /// Write the golden images that `toMatchGolden` compares with, instead
    /// of comparing (chapter 30.12).
    #[arg(long)]
    pub update_goldens: bool,
    /// Write the snapshots that `assertSnapshot` and `assertExpands` compare
    /// with, instead of comparing (chapter 19.10).
    #[arg(long)]
    pub update_snapshots: bool,
    /// Run the tests, then again whenever a file of the project changes
    /// (chapter 19.12).
    #[arg(long, conflicts_with = "no_run")]
    pub watch: bool,
    /// Record where each test spends the processor's time, in
    /// `target/test/profiles/`, with a page for a browser (chapter 19.14).
    #[arg(long, conflicts_with_all = ["race", "schedule", "no_run"])]
    pub cpu_profile: bool,
    /// In how many processes each benchmark runs, 0 for one that runs all.
    #[arg(skip)]
    pub forks: u32,
    /// Run the `bench` blocks instead of the tests: `dovy bench`.
    #[arg(skip)]
    pub bench: bool,
    /// What `dovy bench` saves and compares with.
    #[arg(skip)]
    pub against: crate::baseline::Against,
    /// Draw every `@Preview` of the project as a PNG file in this folder,
    /// and run no test (chapter 30.8: the IDE plugins show them).
    #[arg(long, value_name = "DIR", conflicts_with_all = ["watch", "doc", "coverage"])]
    pub previews: Option<PathBuf>,
}

#[derive(clap::Args)]
pub struct BenchArgs {
    /// Run only the benchmarks whose package or name contains this text,
    /// or the one benchmark with exactly this name.
    pub filter: Option<String>,
    /// Build the benchmarks without optimizing them, to check them quickly.
    #[arg(long)]
    pub dev: bool,
    /// Build the benchmark runner and stop: its path is printed.
    #[arg(long)]
    pub no_run: bool,
    /// Run each benchmark in this many new processes, one after the other,
    /// and join their results: what differs from a start to the next, and
    /// the time of a first run, are then in them. `[bench] forks` of
    /// dovy.toml says it for the project.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub forks: Option<u32>,
    /// Record where each benchmark spends the processor's time, in
    /// `target/test/profiles/`. Recording takes some time of its own.
    #[arg(long, conflicts_with = "no_run")]
    pub cpu_profile: bool,
    #[command(flatten)]
    pub against: crate::baseline::Against,
}

/// `dovy bench` (19.11): the project's `bench` blocks, built in release
/// mode and run one after the other, so that none measures another's work.
/// Each `measure` in them reports its times and allocations, printed as a
/// table by benchmark.
pub fn bench(args: &BenchArgs, offline: bool) -> Result<ExitCode, Failure> {
    let t = TestArgs {
        filter: args.filter.clone(),
        jobs: Some(1),
        fail_fast: false,
        tag: Vec::new(),
        skip_tag: Vec::new(),
        release: !args.dev,
        changed: false,
        coverage: false,
        coverage_min: None,
        device: None,
        doc: false,
        target: None,
        chip: None,
        no_run: args.no_run,
        group: None,
        package: None,
        member: None,
        format: Format::Human,
        race: None,
        schedule: None,
        update_goldens: false,
        update_snapshots: false,
        watch: false,
        cpu_profile: args.cpu_profile,
        forks: args.forks.unwrap_or(0),
        bench: true,
        against: args.against.clone(),
        previews: None,
    };
    run_in(&t, offline, None)
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Human,
    Teamcity,
}

/// A marker the runner starts its result lines with.
pub(crate) const MARK: char = '\u{1}';

pub fn run(args: &TestArgs, offline: bool) -> Result<ExitCode, Failure> {
    if let Some(name) = &args.target {
        let (triple, _) = crate::targets::resolve(name)?;
        crate::select_target(&triple)?;
    }
    // One member, for the `dovy` testing the workspace.
    if let Some(m) = &args.member {
        return Ok(member(args, offline, m));
    }
    if args.watch {
        return watched(args, offline);
    }
    once(args, offline)
}

/// How often `--watch` reads the files again.
const EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// `dovy test --watch` (19.12): the tests run, and run again whenever a
/// file of what they are built from changes. It ends when it is stopped.
///
/// - What is watched is what `dovy run --watch` watches, with the test
///   code and the development dependencies: every source file, the
///   manifest, and the files under `config/` and `migrations/`, of the
///   project or of each member of the workspace the run covers.
/// - A change made while the tests run is seen when they end: what is
///   compared is what was on disk before the run started.
fn watched(args: &TestArgs, offline: bool) -> Result<ExitCode, Failure> {
    let deps = project::DepOptions { offline, dev: true, ..Default::default() };
    let seen = || -> Vec<crate::watchrun::Seen> {
        match crate::workspace_members(None, args.group.as_deref(), args.package.as_deref()) {
            Ok(None) => vec![crate::watchrun::seen(None, &deps)],
            Ok(Some(members)) => members.iter().map(|m| crate::watchrun::seen(Some(m), &deps)).collect(),
            Err(message) => vec![Err(message)],
        }
    };
    let mut last = None;
    loop {
        let now = seen();
        if last.as_ref() != Some(&now) {
            if last.is_some() {
                eprintln!("[tests] change seen, running");
            }
            let passed = match once(args, offline) {
                Ok(code) => code == ExitCode::SUCCESS,
                Err(Failure::Reported) => false,
                Err(Failure::Message(message)) => {
                    eprintln!("error: {message}");
                    false
                }
            };
            eprintln!("[tests] {}; waiting for a change", if passed { "passed" } else { "failed" });
            last = Some(now);
        }
        std::thread::sleep(EVERY);
    }
}

/// One run of the tests: the project around the working directory, or
/// each member of the workspace that is selected.
fn once(args: &TestArgs, offline: bool) -> Result<ExitCode, Failure> {
    let Some(members) = crate::workspace_members(None, args.group.as_deref(), args.package.as_deref())? else {
        return run_in(args, offline, None);
    };
    // Several members are built at once and tested one after the other
    // (12.6); `--jobs 1` asks for nothing at once.
    let at_once = if args.jobs == Some(1) { 1 } else { crate::members::jobs(None, members.len()) };
    if at_once > 1 {
        let deps = project::DepOptions { offline, dev: true, ..Default::default() };
        project::settle_workspace(&members, &deps);
        // The tests of two members may want the same port, file or
        // database, and `@Serial` (19.1) orders only the tests of one
        // program: each member runs its tests when the members before it
        // are done, as it does one member at a time.
        let turns = std::env::temp_dir().join(format!("dovy-test-turns-{}", std::process::id()));
        let alive = crate::members::give_turns(&turns)?;
        let ok = crate::members::each(&members, at_once, Some(&turns), |m| Some(format!("Testing {}", m.display())));
        drop(alive);
        let _ = std::fs::remove_dir_all(&turns);
        return Ok(if ok? { ExitCode::SUCCESS } else { ExitCode::from(1) });
    }
    let mut code = ExitCode::SUCCESS;
    for m in members {
        eprintln!("Testing {}", m.display());
        let c = member(args, offline, &m);
        if c != ExitCode::SUCCESS {
            code = c;
        }
    }
    Ok(code)
}

/// The tests of one member of a workspace: how they ended, with what
/// stopped them reported under the member's name.
fn member(args: &TestArgs, offline: bool, m: &Path) -> ExitCode {
    match run_in(args, offline, Some(m)) {
        Ok(c) => c,
        Err(Failure::Reported) => ExitCode::from(1),
        Err(Failure::Message(e)) => {
            eprintln!("error: {}: {e}", m.display());
            ExitCode::from(1)
        }
    }
}

/// The program, with its arguments, that runs what is built for the
/// target of this run (19.12), or nothing when this machine runs it
/// itself: `DOVY_TEST_RUNNER`, then `[target.NAME] runner` of the
/// manifest, then an emulator known for the pair of machines and found
/// on the `PATH`.
pub(crate) fn runner_program(runners: &[(String, Vec<String>)]) -> Result<Vec<String>, String> {
    use crate::targets;
    if !targets::cross() {
        return Ok(Vec::new());
    }
    let name = targets::name_of(targets::current());
    if let Some(words) = std::env::var("DOVY_TEST_RUNNER").ok().filter(|w| !w.trim().is_empty()) {
        return Ok(words.split_whitespace().map(str::to_string).collect());
    }
    if let Some((_, words)) = runners.iter().find(|(n, _)| n == name) {
        return Ok(words.clone());
    }
    let on_path = |program: &str| {
        std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(program).is_file()))
    };
    // A microcontroller (23.8): what starts a program on the chip.
    if targets::board(targets::current())
        && let Some(words) = crate::board::runner()
    {
        if on_path(&words[0]) {
            return Ok(words);
        }
        return Err(format!(
            "`{}` starts programs on this chip, and it is not installed; install it, or name another program in \
             dovy.toml, `[target.{name}]` then `runner = \"...\"`",
            words[0]
        ));
    }
    let known = known_runners(targets::host_name(), name, &|dir| Path::new(dir).is_dir());
    let Some(known) = known else { return Ok(Vec::new()) };
    if let Some(found) = known.iter().find(|words| on_path(&words[0])) {
        return Ok(found.clone());
    }
    let mut tried: Vec<&str> = known.iter().map(|w| w[0].as_str()).collect();
    tried.dedup();
    let tried = match tried.as_slice() {
        [] => String::new(),
        names => format!(" ({} is not installed)", names.join(" or ")),
    };
    Err(format!(
        "the tests built for {name} do not run on this machine ({}), and no program that runs them was found{tried}; \
         name one in dovy.toml, `[target.{name}]` then `runner = \"...\"`, or build them without running: `--no-run`",
        targets::host_name()
    ))
}

/// The emulators that run programs of `target` on `host`, best first, each
/// with its arguments: `None` when `host` runs them itself (the same
/// system and processor), an empty list when nothing known does.
/// `is_dir` says whether a directory is there: the C library of another
/// processor, which qemu is pointed at.
fn known_runners(host: &str, target: &str, is_dir: &dyn Fn(&str) -> bool) -> Option<Vec<Vec<String>>> {
    let part = |name: &str, i: usize| name.split('-').nth(i).unwrap_or("").to_string();
    let (host_os, host_arch) = (part(host, 0), part(host, 1));
    let (os, arch) = (part(target, 0), part(target, 1));
    if os == host_os && arch == host_arch {
        return None;
    }
    // Rosetta runs Intel programs on Apple silicon.
    if os == "macos" && host_os == "macos" && host_arch == "arm64" {
        return None;
    }
    let one = |program: &str| vec![program.to_string()];
    // A module for WASI: a host that sees the working directory.
    if target == "wasm32-wasi" {
        let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        return Some(vec![words(&["wasmtime", "run", "--dir=."]), words(&["wasmer", "run", "--dir=."])]);
    }
    if os == "windows" && host_os != "windows" && arch == host_arch {
        return Some(vec![one("wine64"), one("wine")]);
    }
    if os == "linux" && host_os == "linux" {
        let (cpu, root) = match arch.as_str() {
            "arm64" => ("aarch64", "/usr/aarch64-linux-gnu"),
            _ => ("x86_64", "/usr/x86_64-linux-gnu"),
        };
        return Some(
            [format!("qemu-{cpu}"), format!("qemu-{cpu}-static")]
                .into_iter()
                .map(|q| if is_dir(root) { vec![q, "-L".to_string(), root.to_string()] } else { vec![q] })
                .collect(),
        );
    }
    Some(Vec::new())
}

/// Whether `f` is test code of `unit`: a `*_test.dovy` file, or one under
/// the project's `tests/` or `benches/` (chapter 19.1).
pub(crate) fn is_test_file(unit: &project::Unit, f: &project::File) -> bool {
    f.path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("_test"))
        || unit
            .root
            .as_ref()
            .is_some_and(|root| f.path.starts_with(root.join("tests")) || f.path.starts_with(root.join("benches")))
}

/// `dovy test` in the project at `dir`, or the current directory.
fn run_in(args: &TestArgs, offline: bool, dir: Option<&Path>) -> Result<ExitCode, Failure> {
    // `--release` tests the optimized build (19.12), where
    // `@When(profile = "release")` holds (12.7).
    dovy_hir::facts::set_release(args.release);
    crate::set_cpu_features(args.release, None);
    let perf = args.bench || args.cpu_profile;
    let deps = project::DepOptions { offline, dev: true, perf, ..Default::default() };
    let tmp = std::env::temp_dir().join("dovy-test");
    let target = crate::targets::current();
    let mut unit = project::load(dir, target, &tmp, &deps)?;
    let Some(root) = unit.root.clone() else { return Err("`dovy test` runs in a project".to_string().into()) };
    let forks = if args.forks > 0 { args.forks } else { unit.bench_forks };
    let mut against = args.against.clone();
    against.regress = against.regress.or(Some(unit.bench_regress.clone()));
    let before = if args.bench {
        let mut again: Vec<String> = vec!["bench".into()];
        again.extend(args.filter.clone());
        again.extend((!args.release).then(|| "--dev".into()));
        again.extend(offline.then(|| "--offline".into()));
        if forks > 0 {
            again.extend(["--forks".into(), forks.to_string()]);
        }
        against.ready(&root, &again)?
    } else {
        None
    };
    // What runs the tests of another target, found before anything is built.
    crate::board::select(target, args.chip.as_deref(), &unit.board)?;
    let through = if args.no_run { Vec::new() } else { runner_program(&unit.runners)? };
    let mut test_files: Vec<bool> = unit.files.iter().map(|f| is_test_file(&unit, f)).collect();
    // The examples in the documentation of the project's own files are
    // tests too (18.6): one generated file for each file that has some,
    // with the name and the path of its source, so that a failure and an
    // editor's test tree point there.
    let written = unit.files.len();
    for i in 0..written {
        let f = &unit.files[i];
        let own = !f.generated && f.path.starts_with(&root) && unit.file_scope.get(i).is_none_or(|s| *s == 0);
        let Some(text) = own.then(|| crate::docexamples::tests(&f.text)).flatten() else { continue };
        let examples = project::File {
            display: f.display.clone(),
            path: f.path.clone(),
            text,
            package: f.package.clone(),
            generated: true,
            script: false,
        };
        unit.files.push(examples);
        if !unit.file_scope.is_empty() {
            unit.file_scope.push(0);
        }
        test_files.push(true);
    }

    // `--previews`: one generated test that draws every `@Preview`.
    let mut previews_file = None;
    if let Some(dir) = &args.previews {
        let marked = unit.files[..written].iter().any(|f| f.path.starts_with(&root) && f.text.contains("@Preview"));
        if !marked {
            return Err("no function of the project is marked `@Preview`".to_string().into());
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        // The project's own package: a generated test belongs to it.
        let package = unit.files[..written]
            .iter()
            .find(|f| f.path.starts_with(&root) && !f.generated)
            .map(|f| f.package.clone())
            .unwrap_or_default();
        // In the `ui` package itself, its own functions need no import.
        let own = package == "ui" || unit.name == "ui";
        let call = if own { "writePreviews" } else { "ui.writePreviews" };
        let import = if own { "" } else { "import ui\n\n" };
        let quoted = dir.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
        unit.files.push(project::File {
            display: "<previews>".into(),
            path: root.join("<previews>"),
            text: format!("{import}test \"dovy previews\" {{\n    for path in {call}(\"{quoted}\") {{\n        print(path)\n    }}\n}}\n"),
            package,
            generated: true,
            script: false,
        });
        if !unit.file_scope.is_empty() {
            unit.file_scope.push(0);
        }
        test_files.push(true);
        previews_file = Some(unit.files.len() - 1);
    }

    // The program alone: test code must not be needed to compile it.
    let mut program = unit.clone();
    let keep: Vec<usize> = (0..unit.files.len()).filter(|i| !test_files[*i]).collect();
    program.files = keep.iter().map(|i| unit.files[*i].clone()).collect();
    if !unit.file_scope.is_empty() {
        program.file_scope = keep.iter().map(|i| unit.file_scope[*i]).collect();
    }
    crate::check_and_lower(&program, None, None)?;

    // The test view, with the runner.
    let parses = unit.parses();
    let tests = tests_kept(&parses);
    // A microcontroller has one processor, and little memory for stacks.
    let at_once = match crate::targets::board(target) {
        true => 1,
        false => std::thread::available_parallelism().map_or(4, |n| n.get()),
    };
    let jobs = args.jobs.unwrap_or(at_once).max(1);
    // `--changed`: only the tests the uncommitted changes can affect.
    let changed = if args.changed { Some(crate::changed::changed(&unit, &root)?) } else { None };
    if let Some(c) = &changed {
        eprintln!("{}", c.note);
    }
    let mut selected = select(&tests, &unit, args, changed.as_ref().map(|c| c.affected.as_slice()));
    if args.doc {
        selected.retain(|k| tests[*k].file >= written);
    }
    if let Some(file) = previews_file {
        selected = (0..tests.len()).filter(|k| tests[*k].file == file).collect();
    }
    let ignored: Vec<usize> =
        selected.iter().copied().filter(|k| tests[*k].ignore.is_some() && !exact(args, &tests[*k])).collect();
    let to_run: Vec<usize> = selected.iter().copied().filter(|k| !ignored.contains(k)).collect();

    // The directory and the name of each file, when a test compares with
    // snapshots (19.10).
    let snapshots = unit.files.iter().any(|f| f.text.contains("assertSnapshot") || f.text.contains("assertExpands"));
    let places: Vec<(String, String)> =
        unit.files.iter().filter(|_| snapshots).map(|f| place(&f.path, &root)).collect();
    let timeout = unit.test_timeout;
    // Another target's runner, objects and reports have a directory of
    // their own, `target/test/NAME`.
    let mut out_dir = root.join("target").join("test");
    if crate::targets::cross() {
        out_dir = out_dir.join(crate::targets::name_of(target));
    }
    let profiles = profiles(&tests, &to_run, args, &out_dir);
    let mut view_unit = unit.clone();
    view_unit.files.push(project::File {
        display: "<test runner>".into(),
        path: root.join("<test runner>"),
        text: runner(
            &tests,
            &to_run,
            jobs,
            args.fail_fast,
            &schedules(args),
            args.bench,
            &places,
            &unit.compared,
            timeout,
            &profiles,
        ),
        package: unit.files.first().map(|f| f.package.clone()).unwrap_or_default(),
        generated: true,
        script: false,
    });
    if !view_unit.file_scope.is_empty() {
        view_unit.file_scope.push(0);
    }
    let runner_file = view_unit.files.len() - 1;
    let mut view_files = test_files.clone();
    view_files.push(true);
    let view = TestView { test_files: view_files, runner: Some(runner_file) };
    let mut mir = crate::check_and_lower(&view_unit, Some(&view), None)?;
    let coverage = args.coverage || args.coverage_min.is_some();
    // The project's own files, outside its tests: the ones measured, by
    // their index in the program's file table.
    let own: Vec<usize> = (0..unit.files.len())
        .filter(|i| !test_files[*i] && !unit.files[*i].generated && unit.files[*i].path.starts_with(&root))
        .collect();
    let measured: Vec<Option<usize>> =
        mir.files.iter().map(|f| own.iter().copied().find(|i| Path::new(&f.path) == unit.files[*i].path)).collect();
    if coverage {
        dovy_mir::opt::cover(&mut mir, &|file| measured.get(file as usize).is_some_and(|m| m.is_some()));
    }

    // The optimized runner and its objects go beside the dev ones; the
    // reports stay in `target/test`.
    let build_dir = if args.release { out_dir.join("release") } else { out_dir.clone() };
    view_unit.out_dir = build_dir.clone();
    let exe = build_dir.join(project::exe_name(&format!("{}_test", unit.name), target));
    crate::emit(&view_unit, &mir, &exe, args.release, &crate::Extra::default())?;
    if args.no_run {
        eprintln!("Built {}", exe.display());
        return Ok(ExitCode::SUCCESS);
    }

    if !crate::members::await_turn() {
        return Err(Failure::Reported);
    }
    // One run, on the device named or on the one the program chooses.
    let run_on = |device: Option<&str>| -> Result<bool, Failure> {
        let tree = (args.format == Format::Teamcity).then(|| Tree::start(&unit, &tests, &to_run, &ignored));
        let started = std::time::Instant::now();
        let keys_file = out_dir.join("coverage.keys");
        // What a process covered, the first of the run and those after it.
        let keys_of =
            |turn: usize| if turn == 0 { keys_file.clone() } else { keys_file.with_extension(format!("keys{turn}")) };
        let mut start = |turn: usize, done: &[usize]| {
            let _ = std::fs::remove_file(keys_of(turn));
            let mut command = match through.split_first() {
                Some((program, arguments)) => {
                    let mut c = std::process::Command::new(program);
                    c.args(arguments).arg(&exe);
                    c
                }
                None => std::process::Command::new(&exe),
            };
            if coverage {
                command.env("DOVY_COVERAGE_OUT", keys_of(turn));
            }
            if args.update_goldens {
                command.env("DOVY_UPDATE_GOLDENS", "1");
            }
            if args.update_snapshots {
                command.env("DOVY_UPDATE_SNAPSHOTS", "1");
            }
            if let Some(device) = device {
                command.env("DOVY_DEVICE", device);
                // Each kernel variant is compared with the portable kernel.
                if std::env::var_os("DOVY_COMPARE_VARIANTS").is_none() {
                    command.env("DOVY_COMPARE_VARIANTS", "0.001");
                }
            }
            if through.is_empty() {
                command.env(testrun::QUIT_ENDS, "1");
            }
            command.env(testrun::DONE, done.iter().map(usize::to_string).collect::<Vec<_>>().join(" "));
            command
                .current_dir(&root)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::inherit())
                .spawn()
                .map_err(|e| match through.first() {
                    Some(program) => {
                        format!("cannot run {program}, which runs the tests built for another target: {e}")
                    }
                    None => format!("cannot run {}: {e}", exe.display()),
                })
        };
        // Read the results as the tests end, so a test tree fills in live.
        let mut pending = String::new();
        let mut line = |text: &str| {
            let Some(tree) = &tree else { return };
            let bare = text.trim_end_matches(['\n', '\r']);
            if pending.is_empty() && bare.starts_with(&format!("{MARK}begin ")) {
                return;
            }
            if bare.starts_with(MARK) || !pending.is_empty() {
                pending.push_str(text);
                let done = bare.starts_with(&format!("{MARK}pass ")) || bare == format!("{MARK}end");
                if done {
                    for r in read_results(&pending) {
                        tree.result(&unit, &tests, &r);
                    }
                    pending.clear();
                }
            } else {
                tree.output(text);
            }
        };
        let nanos = |n: i64| std::time::Duration::from_nanos(n.max(0) as u64);
        let watch = testrun::Watch {
            limit: &|k| tests.get(k).map_or(std::time::Duration::MAX, |t| nanos(t.timeout_nanos.unwrap_or(timeout))),
            grace: nanos(unit.test_grace),
            direct: through.is_empty(),
            again: !args.fail_fast,
        };
        for p in profiles.values() {
            clear_profile(p)?;
        }
        let watched = if args.bench && forks > 0 {
            forked(&to_run, forks, &watch, &mut start, &mut line)?
        } else {
            testrun::run(&to_run, &watch, &mut start, &mut line)?
        };
        let stdout = &watched.stdout;
        let elapsed = started.elapsed();
        let results = read_results(stdout);
        if let Some(tree) = &tree {
            tree.finish(&unit, &tests, &to_run, &results);
        }

        let mut failed = Vec::new();
        let mut passed = 0;
        for r in &results {
            if r.passed {
                passed += 1;
            } else {
                failed.push(r);
            }
        }
        let ran: Vec<usize> = results.iter().map(|r| r.k).collect();
        let not_run: Vec<usize> = to_run.iter().copied().filter(|k| !ran.contains(k)).collect();
        // A runner that ends well without running every test did not run
        // them: another target's runner program that is not one, for example.
        let unfinished = !not_run.is_empty() && (failed.is_empty() || !args.fail_fast);
        // A process ended for a test that did not stop is that test's failure.
        let well = watched.status.is_none_or(|s| s.success());
        let crashed = !well && !args.fail_fast || (!well && failed.is_empty()) || unfinished;

        let other = test_output(stdout);
        for r in &failed {
            let t = &tests[r.k];
            let file = &unit.files[t.file].display;
            eprintln!("\nFAIL test \"{}\" ({file}, {} ms)", t.name, r.ms);
            for line in r.message.lines() {
                eprintln!("  {line}");
            }
            if let Some(p) = profiles.get(&r.k).filter(|p| p.path.is_file()) {
                eprintln!("  profile: {}", near(&p.path, &root));
            }
        }
        // `DOVY_TEST_SLOWEST=n`: the n slowest tests, to see where the time
        // of a run goes on a slow machine.
        if let Some(n) = std::env::var("DOVY_TEST_SLOWEST").ok().and_then(|v| v.parse::<usize>().ok()) {
            let mut by_time: Vec<_> = results.iter().collect();
            by_time.sort_by_key(|r| std::cmp::Reverse(r.ms));
            for r in by_time.into_iter().take(n) {
                let t = &tests[r.k];
                eprintln!("slow: {} ms  \"{}\" ({})", r.ms, t.name, unit.files[t.file].display);
            }
        }
        if (!failed.is_empty() || crashed) && !other.trim().is_empty() {
            eprintln!("\noutput of the tests:\n{other}");
        }
        if crashed && !not_run.is_empty() {
            let names: Vec<String> = not_run.iter().map(|k| format!("\"{}\"", tests[*k].name)).collect();
            let how = watched.status.map_or("it was ended".to_string(), |s| s.to_string());
            eprintln!("\nthe test runner stopped ({how}) before finishing: {}", names.join(", "));
        }
        let mut checked = true;
        if args.bench {
            let (tables, results) = bench_table(stdout, &tests, &unit);
            let (changes, passes) = against.finish(&root, before.as_deref(), &results)?;
            print!("{tables}{changes}");
            checked = passes;
        }
        report_profiles(&profiles, &tests, &root);
        // Tests and benchmarks are counted apart: the others are not filtered out.
        let skipped = tests.iter().filter(|t| t.bench == args.bench).count() - selected.len();
        let mut summary = format!("{passed} passed, {} failed", failed.len());
        if !ignored.is_empty() {
            write!(summary, ", {} ignored", ignored.len()).unwrap();
        }
        if skipped > 0 {
            write!(summary, ", {skipped} filtered out").unwrap();
        }
        if args.fail_fast && !not_run.is_empty() && !crashed {
            write!(summary, ", {} not run after the first failure", not_run.len()).unwrap();
        }
        let verdict = if failed.is_empty() && !crashed { "ok" } else { "FAILED" };
        let what = if args.bench { "bench" } else { "test" };
        eprintln!("\n{what} result: {verdict}. {summary}; {:.2} s", elapsed.as_secs_f64());

        let xml = junit(&unit, &tests, &results, &ignored, elapsed.as_secs_f64());
        let report = device.map_or("junit.xml".to_string(), |d| format!("junit-{}.xml", d.replace([':', '/'], "-")));
        let _ = std::fs::write(out_dir.join(report), xml);
        let mut ok = verdict == "ok" && checked;
        if coverage {
            let keys: String =
                (0..watched.turns).map(|t| std::fs::read_to_string(keys_of(t)).unwrap_or_default()).collect();
            let mut seen = vec![std::collections::HashSet::new(); own.len()];
            for (file, line) in crate::coverage::read_keys(&keys) {
                if let Some(Some(i)) = measured.get(file as usize) {
                    let k = own.iter().position(|o| o == i).expect("a measured file is one of the project's own");
                    seen[k].insert(line);
                }
            }
            let files: Vec<crate::coverage::Measured<'_>> = own
                .iter()
                .map(|i| crate::coverage::Measured { display: &unit.files[*i].display, text: &unit.files[*i].text })
                .collect();
            let c = crate::coverage::measure(&files, &seen);
            eprint!("\n{}", c.text);
            let _ = std::fs::write(out_dir.join("lcov.info"), &c.lcov);
            if let Some(min) = args.coverage_min
                && c.percent < min
            {
                eprintln!("coverage {:.1}% is below the minimum of {min}%", c.percent);
                ok = false;
            }
        }
        Ok(ok)
    };
    let Some(devices) = &args.device else {
        return Ok(if run_on(None)? { ExitCode::SUCCESS } else { ExitCode::from(1) });
    };
    let (mut ran, mut ok) = (0, true);
    for device in devices.split(',').map(str::trim).filter(|d| !d.is_empty()) {
        if let Some(why) = device_missing(device)? {
            eprintln!("\nskipped on {device}: {why}");
            continue;
        }
        eprintln!("\non {device}:");
        ran += 1;
        ok &= run_on(Some(device))?;
    }
    if ran == 0 {
        eprintln!("\ntest result: FAILED. No device of `--device {devices}` is on this machine: no test ran");
    }
    Ok(if ok && ran > 0 { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// Why this machine has no device `name`, a backend or one of its GPUs
/// (`cuda:1`), as far as its driver's library says; the program tells the rest
/// when it opens it.
fn device_missing(name: &str) -> Result<Option<String>, Failure> {
    let backend = name.split(':').next().unwrap_or(name);
    let named = |var: &str, files: &[&str]| -> bool {
        match std::env::var(var) {
            Ok(file) if !file.is_empty() => loads(&file),
            _ => files.iter().any(|f| loads(f)),
        }
    };
    let there = match backend {
        "cpu" => true,
        "metal" => {
            cfg!(all(target_os = "macos", target_arch = "aarch64"))
                || std::env::var("DOVY_METAL_LIBRARY").is_ok_and(|f| !f.is_empty())
        }
        "cuda" => named("DOVY_CUDA_LIBRARY", &["libcuda.so.1", "libcuda.so"]),
        "rocm" => named("DOVY_HIP_LIBRARY", &["libamdhip64.so.6", "libamdhip64.so"]),
        "vulkan" => loads("libvulkan.so.1") || loads("libvulkan.so"),
        _ => {
            return Err(format!("`--device` takes `cuda`, `rocm`, `metal`, `vulkan` and `cpu`, not `{name}`").into());
        }
    };
    Ok((!there).then(|| match backend {
        "metal" => "it needs a Mac with Apple silicon".to_string(),
        "cuda" => "libcuda, the CUDA driver, is not installed".to_string(),
        "rocm" => "libamdhip64, ROCm's HIP, is not installed".to_string(),
        _ => "libvulkan, the Vulkan loader, is not installed".to_string(),
    }))
}

/// Whether the library `file` loads here.
#[cfg(unix)]
fn loads(file: &str) -> bool {
    let Ok(file) = std::ffi::CString::new(file) else { return false };
    // SAFETY: a NUL-terminated name; what the library does when it loads is
    // what it does in the tests that are about to use it.
    !unsafe { libc::dlopen(file.as_ptr(), libc::RTLD_NOW) }.is_null()
}

/// The `gpu` package opens these drivers on Linux and macOS only.
#[cfg(not(unix))]
fn loads(_: &str) -> bool {
    false
}

/// What is recorded of a test, and where.
struct Profiled {
    what: Profile,
    path: PathBuf,
}

impl Profiled {
    /// The files of the recording: one for each kind, as `Recording.save`
    /// names them.
    fn files(&self) -> Vec<PathBuf> {
        let name = self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let more = ["memory", "locks"].map(|kind| self.path.with_file_name(format!("{name}-{kind}.dovyrec")));
        std::iter::once(self.path.clone()).chain(more).collect()
    }
}

/// The tests recorded: those with `@Profile`, and all of them with
/// `--cpu-profile`. Not those that run under schedules, whose clock is not the
/// machine's.
fn profiles(
    tests: &[TestDecl],
    to_run: &[usize],
    args: &TestArgs,
    out_dir: &Path,
) -> std::collections::BTreeMap<usize, Profiled> {
    let mut out = std::collections::BTreeMap::new();
    let mut names: Vec<String> = Vec::new();
    let dir = std::env::var_os(crate::pgo::PROFILES).map_or_else(|| out_dir.join("profiles"), PathBuf::from);
    for k in to_run {
        let all = args.cpu_profile.then_some(Profile { cpu: true, memory: false, locks: false });
        let Some(what) = tests[*k].profile.or(all).filter(|_| args.race.is_none() && args.schedule.is_none()) else {
            continue;
        };
        // The test's name as its snapshots have it; a second test of the
        // same name has `-2`.
        let mut name = String::new();
        for c in tests[*k].name.chars() {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                name.push(c);
            } else if !name.ends_with('_') {
                name.push('_');
            }
        }
        let same = names.iter().filter(|n| **n == name).count();
        names.push(name.clone());
        if same > 0 {
            name = format!("{name}-{}", same + 1);
        }
        out.insert(*k, Profiled { what, path: dir.join(format!("{name}.dovyrec")) });
    }
    out
}

/// Makes the directory of a recording, without the files of an earlier run.
fn clear_profile(p: &Profiled) -> Result<(), String> {
    let dir = p.path.parent().unwrap_or(&p.path);
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    for f in p.files() {
        let _ = std::fs::remove_file(f.with_extension("html"));
        let _ = std::fs::remove_file(f);
    }
    Ok(())
}

/// Draws the page of each recording and names the files.
fn report_profiles(profiles: &std::collections::BTreeMap<usize, Profiled>, tests: &[TestDecl], root: &Path) {
    let mut drawn = true;
    let mut out = String::new();
    for (k, p) in profiles {
        let mut files = Vec::new();
        for f in p.files().into_iter().filter(|f| f.is_file()) {
            let page = f.with_extension("html");
            drawn &= crate::serve::page(&f, &page);
            files.push(near(&f, root));
            files.extend(page.is_file().then(|| near(&page, root)));
        }
        if !files.is_empty() {
            writeln!(out, "  \"{}\": {}", tests[*k].name, files.join(", ")).unwrap();
        }
    }
    if out.is_empty() {
        return;
    }
    eprint!("\nprofiles:\n{out}");
    if !drawn {
        eprintln!("  no pages: they are drawn by `dovy-monitor`, which is not beside `dovy` nor on PATH");
    }
}

/// `path` from `root`, with `/`.
fn near(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).display().to_string().replace('\\', "/")
}

/// Runs each benchmark in `forks` processes of its own, one after the other:
/// what they printed, as if one had.
fn forked(
    to_run: &[usize],
    forks: u32,
    watch: &testrun::Watch<'_>,
    start: &mut dyn FnMut(usize, &[usize]) -> Result<std::process::Child, String>,
    line: &mut dyn FnMut(&str),
) -> Result<testrun::Ran, String> {
    let mut all = testrun::Ran { stdout: String::new(), status: None, turns: 0 };
    for k in to_run {
        for fork in 1..=forks {
            let others: Vec<usize> = to_run.iter().copied().filter(|o| o != k).collect();
            let mut one = |turn: usize, done: &[usize]| start(turn, &[&others, done].concat());
            let ran = testrun::run(&[*k], watch, &mut one, line)?;
            all.turns += ran.turns;
            let good = ran.status.is_some_and(|s| s.success());
            let passed = format!("{MARK}pass {k} ");
            let ok = good && ran.stdout.lines().any(|l| l.starts_with(&passed));
            for l in ran.stdout.lines() {
                // It passes once, with the last of its processes.
                if !(ok && fork < forks && l.starts_with(&passed)) {
                    all.stdout.push_str(l);
                    all.stdout.push('\n');
                }
            }
            if all.status.is_none_or(|s| s.success()) {
                all.status = ran.status;
            }
            if !ok {
                break;
            }
        }
    }
    Ok(all)
}

/// What one `measure` gave: its times in nanoseconds, and what its runs cost.
#[derive(Clone, Default)]
struct Measured {
    label: String,
    runs: i64,
    median: i64,
    mean: i64,
    spread: i64,
    p99: i64,
    allocations: i64,
    bytes: i64,
    samples: i64,
    lock_waits: i64,
    lock_nanos: i64,
    cycle_nanos: i64,
    /// For one run, what the processor counted: instructions, cycles, cache
    /// misses and mispredicted branches; -1 for what the system does not tell.
    hardware: [i64; 4],
    /// The most bytes of a run alive at one moment; -1 when not known.
    peak: i64,
    /// Half of the 95% confidence interval of the mean.
    half: f64,
}

impl Measured {
    /// The fields of a `\x01measure` line, its label first.
    fn read(f: &[&str], nth: usize) -> Measured {
        let n = |i: usize| f.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        Measured {
            label: if f[0].is_empty() { format!("#{nth}") } else { f[0].to_string() },
            runs: n(1),
            median: n(2),
            mean: n(3),
            spread: n(4),
            p99: n(5),
            allocations: n(6),
            bytes: n(7),
            samples: n(8),
            lock_waits: n(9),
            lock_nanos: n(10),
            cycle_nanos: n(11),
            hardware: [12, 13, 14, 15].map(|i| f.get(i).and_then(|v| v.parse().ok()).unwrap_or(-1)),
            peak: f.get(16).and_then(|v| v.parse().ok()).unwrap_or(-1),
            half: 2.0 * n(4) as f64 / (n(8).max(1) as f64).sqrt(),
        }
    }

    /// The same `measure` in several processes as one: the median of the
    /// medians, the mean of the means, and the largest p99. Runs of one
    /// process are alike, so the interval of the mean comes from how far
    /// the processes are apart (Student's t), or from the spread of the
    /// runs when that says more.
    fn joined(all: &[Measured]) -> Measured {
        let n = all.len() as i64;
        if n == 1 {
            return all[0].clone();
        }
        let sum = |of: &dyn Fn(&Measured) -> i64| all.iter().map(of).sum::<i64>();
        let most = |of: &dyn Fn(&Measured) -> i64| all.iter().map(of).max().unwrap_or(0);
        let mut medians: Vec<i64> = all.iter().map(|m| m.median).collect();
        medians.sort_unstable();
        let mean = sum(&|m| m.mean) / n;
        let square = |v: i64| (v as f64) * (v as f64);
        let between = all.iter().map(|m| square(m.mean - mean)).sum::<f64>() / (n - 1) as f64;
        let within = all.iter().map(|m| square(m.spread)).sum::<f64>() / n as f64;
        const T: [f64; 10] = [12.71, 4.30, 3.18, 2.78, 2.57, 2.45, 2.36, 2.31, 2.26, 2.23];
        let t = T.get(n as usize - 2).copied().unwrap_or(2.1);
        let spread = (between + within).sqrt();
        let samples = sum(&|m| m.samples);
        Measured {
            label: all[0].label.clone(),
            runs: sum(&|m| m.runs),
            median: medians[(medians.len() - 1) / 2],
            mean,
            spread: spread.floor() as i64,
            p99: most(&|m| m.p99),
            allocations: most(&|m| m.allocations),
            bytes: most(&|m| m.bytes),
            samples,
            lock_waits: sum(&|m| m.lock_waits),
            lock_nanos: sum(&|m| m.lock_nanos),
            cycle_nanos: sum(&|m| m.cycle_nanos),
            hardware: [0, 1, 2, 3].map(|i| {
                let known = all.iter().all(|m| m.hardware[i] >= 0);
                if known { sum(&|m| m.hardware[i]) / n } else { -1 }
            }),
            peak: if all.iter().all(|m| m.peak >= 0) { most(&|m| m.peak) } else { -1 },
            half: (t * (between / n as f64).sqrt()).max(2.0 * spread / (samples.max(1) as f64).sqrt()),
        }
    }

    /// Its figures as `--save` keeps them.
    fn fields(&self) -> Vec<String> {
        let all = [
            self.runs,
            self.median,
            self.mean,
            self.spread,
            self.p99,
            self.allocations,
            self.bytes,
            self.samples,
            self.lock_waits,
            self.lock_nanos,
            self.cycle_nanos,
        ];
        all.iter()
            .map(i64::to_string)
            .chain([format!("{:.2}", self.half)])
            .chain(self.hardware.iter().chain([&self.peak]).map(i64::to_string))
            .collect()
    }
}

/// The results of `dovy bench`, from the runner's `\x01bench K` lines and
/// the `\x01measure` lines each `measure` prints after them: one table per
/// benchmark, a row per `measure`; and the lines `--save` keeps.
fn bench_table(stdout: &str, tests: &[TestDecl], unit: &project::Unit) -> (String, String) {
    // Each benchmark with its rows, and each row with what each of its
    // processes gave.
    let mut benches: Vec<(usize, Vec<Vec<Measured>>)> = Vec::new();
    let mut nth = 0;
    for line in stdout.lines() {
        if let Some(k) = line.strip_prefix("\u{1}bench ").and_then(|k| k.trim().parse::<usize>().ok()) {
            nth = 0;
            if k < tests.len() && benches.last().is_none_or(|b| b.0 != k) {
                benches.push((k, Vec::new()));
            }
        } else if let Some(rest) = line.strip_prefix("\u{1}measure\t") {
            let f: Vec<&str> = rest.split('\t').collect();
            let Some((_, rows)) = benches.last_mut().filter(|_| f.len() >= 8) else { continue };
            nth += 1;
            let m = Measured::read(&f, nth);
            // The row at this place, when an earlier process made it.
            match rows.get_mut(nth - 1).filter(|r| r[0].label == m.label) {
                Some(row) => row.push(m),
                None => rows.push(vec![m]),
            }
        }
    }
    let mut out = String::new();
    let mut results = String::new();
    for (k, rows) in benches {
        let t = &tests[k];
        let file = &unit.files[t.file].display;
        writeln!(out, "\nbench \"{}\" ({file})", t.name).unwrap();
        if rows.is_empty() {
            out.push_str("  no `measure` ran\n");
            continue;
        }
        let rows: Vec<Measured> = rows.iter().map(|r| Measured::joined(r)).collect();
        // What most benchmarks have none of is shown when there is some.
        let waits = rows.iter().any(|m| m.lock_waits != 0);
        let cycles = rows.iter().any(|m| m.cycle_nanos != 0);
        let mut head = vec!["", "runs", "median", "mean", "± spread", "p99", "allocations/run", "bytes/run"];
        let peaks = rows.iter().any(|m| m.peak >= 0);
        head.extend(peaks.then_some("peak bytes"));
        head.extend(if waits { &["lock waits", "waited"][..] } else { &[] });
        head.extend(cycles.then_some("cycle collector"));
        // What the processor counted, where the system tells it.
        let known = [0, 1, 2, 3].map(|i| rows.iter().any(|m| m.hardware[i] >= 0));
        let per_cycle = known[0] && known[1];
        for (i, name) in ["instructions/run", "cycles/run", "cache misses/run", "branch misses/run"].iter().enumerate()
        {
            head.extend(known[i].then_some(*name));
            head.extend((i == 1 && per_cycle).then_some("per cycle"));
        }
        let mut table: Vec<Vec<String>> = vec![head.iter().map(|h| h.to_string()).collect()];
        for m in &rows {
            results.push_str(&crate::baseline::line(&file.to_string(), &t.name, &m.label, &m.fields()));
            let mut row = vec![
                m.label.clone(),
                m.runs.to_string(),
                duration_text(m.median),
                duration_text(m.mean),
                duration_text(m.spread),
                duration_text(m.p99),
                m.allocations.to_string(),
                m.bytes.to_string(),
            ];
            row.extend(peaks.then(|| if m.peak < 0 { "-".into() } else { m.peak.to_string() }));
            if waits {
                row.extend([m.lock_waits.to_string(), duration_text(m.lock_nanos)]);
            }
            row.extend(cycles.then(|| duration_text(m.cycle_nanos)));
            for (i, n) in m.hardware.iter().enumerate() {
                row.extend(known[i].then(|| if *n < 0 { "-".into() } else { n.to_string() }));
                if i == 1 && per_cycle {
                    let (done, cycles) = (m.hardware[0], m.hardware[1]);
                    row.push(if done < 0 || cycles <= 0 {
                        "-".into()
                    } else {
                        format!("{:.2}", done as f64 / cycles as f64)
                    });
                }
            }
            table.push(row);
        }
        let widths: Vec<usize> =
            (0..head.len()).map(|c| table.iter().map(|r| r[c].chars().count()).max().unwrap_or(0)).collect();
        for r in &table {
            let mut line = String::from(" ");
            for (c, w) in widths.iter().enumerate() {
                let pad = " ".repeat(w - r[c].chars().count());
                if c == 0 {
                    write!(line, " {}{pad}", r[c]).unwrap();
                } else {
                    write!(line, "  {pad}{}", r[c]).unwrap();
                }
            }
            writeln!(out, "{}", line.trim_end()).unwrap();
        }
    }
    (out, results)
}

/// A time in nanoseconds with three significant digits and its unit.
pub fn duration_text(nanos: i64) -> String {
    let n = nanos.max(0) as f64;
    let (v, unit) = if n < 1e3 {
        (n, "ns")
    } else if n < 1e6 {
        (n / 1e3, "µs")
    } else if n < 1e9 {
        (n / 1e6, "ms")
    } else {
        (n / 1e9, "s")
    };
    let digits = if v >= 100.0 {
        0
    } else if v >= 10.0 {
        1
    } else {
        2
    };
    if unit == "ns" { format!("{nanos} ns") } else { format!("{v:.digits$} {unit}") }
}

/// The tests a run selects, by filter and tag, in order.
fn select(tests: &[TestDecl], unit: &project::Unit, args: &TestArgs, affected: Option<&[bool]>) -> Vec<usize> {
    let any_exact = args.filter.as_ref().is_some_and(|f| tests.iter().any(|t| named(t, f)));
    (0..tests.len())
        .filter(|k| {
            let t = &tests[*k];
            if t.table || t.bench != args.bench {
                return false;
            }
            if affected.is_some_and(|a| !a[t.file]) {
                return false;
            }
            let package = &unit.files[t.file].package;
            let by_name = match &args.filter {
                None => true,
                Some(f) if any_exact => named(t, f),
                Some(f) => t.name.contains(f.as_str()) || package.contains(f.as_str()),
            };
            by_name
                && (args.tag.is_empty() || t.tags.iter().any(|g| args.tag.contains(g)))
                && !t.tags.iter().any(|g| args.skip_tag.contains(g))
        })
        .collect()
}

/// Whether `filter` is exactly the name of `t`: that of a benchmark with
/// parameters is the one of all its runs too.
fn named(t: &TestDecl, filter: &str) -> bool {
    t.name == filter || t.of == filter
}

/// A test named exactly runs even when it is ignored.
fn exact(args: &TestArgs, t: &TestDecl) -> bool {
    args.filter.as_ref().is_some_and(|f| named(t, f))
}

/// The runner's source: `__outcome_K` turns each test's `Err` into text;
/// `__run` times it, catches its failure and applies its time limit;
/// `__main` starts the tests in waves.
/// The seeds of the schedules each test runs under (`--race`,
/// `--schedule`); none for a normal run.
fn schedules(args: &TestArgs) -> Vec<i64> {
    match (args.race, args.schedule) {
        (_, Some(seed)) => vec![seed],
        (Some(n), None) => (1..=i64::from(n.max(1))).collect(),
        (None, None) => Vec::new(),
    }
}

/// The directory of a test's file from the project's, with `/`, and the
/// file's name without its extension.
fn place(path: &Path, root: &Path) -> (String, String) {
    let near = path.strip_prefix(root).unwrap_or(path);
    let dir = near.parent().map(|p| p.display().to_string().replace('\\', "/")).filter(|d| !d.is_empty());
    let stem = near.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    (dir.unwrap_or_else(|| ".".into()), stem)
}

/// `text` as a string of the runner's source.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' | '"' | '$' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[allow(clippy::too_many_arguments)]
fn runner(
    tests: &[TestDecl],
    to_run: &[usize],
    jobs: usize,
    fail_fast: bool,
    seeds: &[i64],
    bench: bool,
    places: &[(String, String)],
    compared: &str,
    timeout: i64,
    profiles: &std::collections::BTreeMap<usize, Profiled>,
) -> String {
    // A benchmark's `measure` reports to the runner (`perf.reportTo`).
    let mut s = String::from(if bench || !profiles.is_empty() { "import perf\n\n" } else { "" });
    s.push_str(
        r#"fun __describe(e: any Error): String {
    var text = "error: ${e.message}"
    var next = e.cause
    while true {
        let c = next ?? break
        text = text + "\n  caused by: ${c.message}"
        next = c.cause
    }
    return text
}

// The tests that an earlier process of this run has the results of.
lazy let __done: List<String> = (__envVar("DOVY_TEST_DONE") ?? "").split(" ")

fun __run(k: Int, limit: Int, body: () -> String): Bool {
    if __done.contains("$k") {
        return true
    }
    if __watched {
        print("\u{1}begin $k")
    }
    let start = nowNanos()
    let caught = catchFailure { __withTestFakes { timeout(Duration(limit)) { body() } } }
    let nanos = nowNanos().wrappingSub(start)
    let ms = nanos / 1000000
    var text = ""
    match caught {
        Ok(r) -> {
            text = r ?? "timed out after ${limit / 1000000} ms"
        }
        Err(f) -> {
            text = "failure: ${f.message}\n${f.trace}"
        }
    }
    // Past its limit a test has failed, even one that then ended well.
    if text == "" and nanos >= limit and __watched {
        text = "timed out after ${limit / 1000000} ms: it ended after $ms ms"
    }
    if text == "" {
        print("\u{1}pass $k $ms")
        return true
    }
    print("\u{1}fail $k $ms\n$text\n\u{1}end")
    return false
}

// Runs a test as a deterministic simulation under each schedule in turn
// (19.9): the first that fails, with its seed. Each schedule is the test
// run anew, so each has its own fakes: what `test.http`, `test.env`, the
// test's disk and its clock kept under one schedule is not there under
// the next.
fun __scheduled(seeds: List<Int>, body: () -> String): String {
    for seed in seeds {
        let text = deterministic<String>(seed = seed, explore = true) {
            let caught = catchFailure { __withTestFakes { body() } }
            match caught {
                Ok(r) -> r
                Err(f) -> "failure: ${f.message}\n${f.trace}"
            }
        }
        if text != "" {
            return "$text\nunder schedule $seed: `dovy test --schedule $seed` replays it"
        }
    }
    return ""
}
"#,
    );
    // Benchmarks take the time they take: only tests are watched.
    writeln!(s, "\nconst __watched: Bool = {}", !bench).unwrap();
    for k in to_run {
        // Refused already: the build ends with why.
        if !tests[*k].problems.is_empty() {
            writeln!(s, "\nfun __outcome_{k}(): String = \"\"").unwrap();
            continue;
        }
        let call = format!("{}({})", test_fn_name(tests[*k].func), tests[*k].args);
        let call = if tests[*k].softly { format!("__softTest {{ {call} }}") } else { call };
        let call = match places.get(tests[*k].file) {
            Some((dir, stem)) => {
                format!("__snapshotTest({}, {}, {}, {{ {call} }})", quoted(dir), quoted(stem), quoted(&tests[*k].name))
            }
            None => call,
        };
        let call = if compared.is_empty() { call } else { format!("__comparedAs({compared}, {{ {call} }})") };
        let call = match profiles.get(k) {
            Some(Profiled { what: p, path }) => {
                let at = quoted(&path.to_string_lossy());
                format!("perf.__profiled({at}, {}, {}, {}, {{ {call} }})", p.cpu, p.memory, p.locks)
            }
            None => call,
        };
        writeln!(
            s,
            "\nfun __outcome_{k}(): String {{\n    match {call} {{\n        Ok(_) -> return \"\"\n        Err(e) -> return __describe(e) + __errorTrace()\n    }}\n}}"
        )
        .unwrap();
    }
    // Waves: parallel tests in groups of `jobs`, then each `@Serial` one
    // alone, and each one recorded: a recording is of the whole program.
    let (serial, parallel): (Vec<usize>, Vec<usize>) =
        to_run.iter().partition(|k| tests[**k].serial || profiles.contains_key(*k));
    let mut waves: Vec<Vec<usize>> = parallel.chunks(jobs).map(<[usize]>::to_vec).collect();
    waves.extend(serial.into_iter().map(|k| vec![k]));
    s.push_str("\nfun __main() {\n    var ok = true\n");
    if bench {
        s.push_str("    perf.reportTo(true)\n");
    }
    for (w, wave) in waves.iter().enumerate() {
        if w > 0 && fail_fast {
            s.push_str("    if not ok {\n        return\n    }\n");
        }
        for k in wave {
            let limit = tests[*k].timeout_nanos.unwrap_or(timeout);
            if bench {
                writeln!(s, "    if not __done.contains(\"{k}\") {{\n        print(\"\\u{{1}}bench {k}\")\n    }}")
                    .unwrap();
            }
            if seeds.is_empty() {
                writeln!(s, "    let t{k} = async {{ __run({k}, {limit}, {{ __outcome_{k}() }}) }}").unwrap();
            } else {
                let list = seeds.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
                writeln!(
                    s,
                    "    let t{k} = async {{ __run({k}, {limit}, {{ __scheduled([{list}], {{ __outcome_{k}() }}) }}) }}"
                )
                .unwrap();
            }
        }
        for k in wave {
            writeln!(s, "    if not await t{k} {{\n        ok = false\n    }}").unwrap();
        }
    }
    s.push_str("}\n");
    s
}

struct Outcome {
    k: usize,
    passed: bool,
    ms: u64,
    message: String,
}

/// The runner's marker lines: `\x01pass K MS`, and `\x01fail K MS`, the
/// message, then `\x01end`.
fn read_results(stdout: &str) -> Vec<Outcome> {
    let mut out = Vec::new();
    let mut lines = stdout.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix(MARK) else { continue };
        let parts: Vec<&str> = rest.split(' ').collect();
        let (Some(kind), Some(k), Some(ms)) = (parts.first(), parts.get(1), parts.get(2)) else { continue };
        let (Ok(k), Ok(ms)) = (k.parse(), ms.parse()) else { continue };
        let mut message = String::new();
        if *kind == "fail" {
            for l in lines.by_ref() {
                if l == format!("{MARK}end") {
                    break;
                }
                message.push_str(l);
                message.push('\n');
            }
        }
        // The runner's own frames say nothing about the test.
        let message: Vec<&str> = message.lines().filter(|l| !l.contains("<test runner>")).collect();
        let mut message = message.join("\n");
        if let Some(rest) = message.strip_prefix("failure: assertion failed") {
            message = format!("assertion failed{rest}");
        }
        out.push(Outcome { k, passed: *kind == "pass", ms, message });
    }
    // The first result of a test is its result.
    out.sort_by_key(|o| o.k);
    out.dedup_by_key(|o| o.k);
    out
}

/// The tests' own output: every line outside the runner's markers.
fn test_output(stdout: &str) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for l in stdout.lines() {
        if let Some(rest) = l.strip_prefix(MARK) {
            in_block = rest.starts_with("fail ");
            continue;
        }
        if !in_block {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

fn junit(unit: &project::Unit, tests: &[TestDecl], results: &[Outcome], ignored: &[usize], secs: f64) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\u{1}', "")
    };
    let failures = results.iter().filter(|r| !r.passed).count();
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    writeln!(
        x,
        "<testsuite name=\"{}\" tests=\"{}\" failures=\"{failures}\" skipped=\"{}\" time=\"{secs:.3}\">",
        esc(&unit.name),
        results.len() + ignored.len(),
        ignored.len()
    )
    .unwrap();
    for r in results {
        let t = &tests[r.k];
        let class = package_or_root(&unit.files[t.file].package, &unit.name);
        write!(
            x,
            "  <testcase classname=\"{}\" name=\"{}\" file=\"{}\" time=\"{:.3}\"",
            esc(&class),
            esc(&t.name),
            esc(&unit.files[t.file].display),
            r.ms as f64 / 1000.0
        )
        .unwrap();
        if r.passed {
            x.push_str("/>\n");
        } else {
            let first = r.message.lines().next().unwrap_or("");
            writeln!(x, ">\n    <failure message=\"{}\">{}</failure>\n  </testcase>", esc(first), esc(&r.message))
                .unwrap();
        }
    }
    for k in ignored {
        let t = &tests[*k];
        let class = package_or_root(&unit.files[t.file].package, &unit.name);
        writeln!(
            x,
            "  <testcase classname=\"{}\" name=\"{}\"><skipped message=\"{}\"/></testcase>",
            esc(&class),
            esc(&t.name),
            esc(t.ignore.as_deref().unwrap_or(""))
        )
        .unwrap();
    }
    x.push_str("</testsuite>\n");
    x
}

/// TeamCity service messages for an IDE's test tree, in the id-based form:
/// node 0 is the run, each file a suite under it, each test a node under its
/// file. Tests run in parallel, so a test's node opens when its result comes.
struct Tree {
    /// The suite node of each file that has selected tests, by file index.
    suites: std::collections::BTreeMap<usize, usize>,
}

impl Tree {
    fn start(unit: &project::Unit, tests: &[TestDecl], to_run: &[usize], ignored: &[usize]) -> Tree {
        let mut suites = std::collections::BTreeMap::new();
        for k in to_run.iter().chain(ignored) {
            let file = tests[*k].file;
            if !suites.contains_key(&file) {
                let id = suites.len() + 1;
                suites.insert(file, id);
            }
        }
        println!("##teamcity[enteredTheMatrix]");
        println!("##teamcity[testingStarted]");
        for (file, id) in &suites {
            let f = &unit.files[*file];
            println!(
                "##teamcity[testSuiteStarted nodeId='{id}' parentNodeId='0' name='{}' locationHint='dovy://{}']",
                tc(&f.display),
                tc(&f.path.to_string_lossy())
            );
        }
        let tree = Tree { suites };
        for k in ignored {
            let (id, parent) = tree.ids(tests, *k);
            println!(
                "##teamcity[testStarted nodeId='{id}' parentNodeId='{parent}' name='{}' locationHint='{}']",
                tc(&tests[*k].name),
                tc(&location(unit, &tests[*k]))
            );
            println!(
                "##teamcity[testIgnored nodeId='{id}' message='{}']",
                tc(tests[*k].ignore.as_deref().unwrap_or("ignored"))
            );
            println!("##teamcity[testFinished nodeId='{id}']");
        }
        tree
    }

    /// The node of test `k` and of its file.
    fn ids(&self, tests: &[TestDecl], k: usize) -> (String, usize) {
        (format!("t{k}"), self.suites.get(&tests[k].file).copied().unwrap_or(0))
    }

    fn result(&self, unit: &project::Unit, tests: &[TestDecl], r: &Outcome) {
        let (id, parent) = self.ids(tests, r.k);
        let t = &tests[r.k];
        println!(
            "##teamcity[testStarted nodeId='{id}' parentNodeId='{parent}' name='{}' locationHint='{}']",
            tc(&t.name),
            tc(&location(unit, t))
        );
        if !r.passed {
            let first = r.message.lines().next().unwrap_or("failed");
            println!("##teamcity[testFailed nodeId='{id}' message='{}' details='{}']", tc(first), tc(&r.message));
        }
        println!("##teamcity[testFinished nodeId='{id}' duration='{}']", r.ms);
    }

    /// A line the tests printed, outside any test's node.
    fn output(&self, text: &str) {
        print!("{text}");
    }

    /// Closes the suites; tests that never reported (the runner stopped)
    /// show as failed.
    fn finish(&self, unit: &project::Unit, tests: &[TestDecl], to_run: &[usize], results: &[Outcome]) {
        for k in to_run {
            if !results.iter().any(|r| r.k == *k) {
                let missing = Outcome {
                    k: *k,
                    passed: false,
                    ms: 0,
                    message: "the test runner stopped before this test finished".to_string(),
                };
                self.result(unit, tests, &missing);
            }
        }
        for id in self.suites.values() {
            println!("##teamcity[testSuiteFinished nodeId='{id}']");
        }
        println!("##teamcity[testingFinished]");
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
    }
}

/// Where a test is written: `dovy://FILE:LINE`, the line counted from 1.
fn location(unit: &project::Unit, t: &TestDecl) -> String {
    let f = &unit.files[t.file];
    let offset = usize::from(t.range.start()).min(f.text.len());
    let line = f.text[..offset].matches('\n').count() + 1;
    format!("dovy://{}:{line}", f.path.to_string_lossy())
}

/// Escapes a value of a TeamCity service message.
fn tc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '|' => out.push_str("||"),
            '\'' => out.push_str("|'"),
            '\n' => out.push_str("|n"),
            '\r' => out.push_str("|r"),
            '[' => out.push_str("|["),
            ']' => out.push_str("|]"),
            '\u{85}' => out.push_str("|x"),
            '\u{2028}' => out.push_str("|l"),
            '\u{2029}' => out.push_str("|p"),
            '\u{1}' => {}
            c => out.push(c),
        }
    }
    out
}

fn package_or_root(package: &str, name: &str) -> String {
    if package.is_empty() { name.to_string() } else { package.to_string() }
}

#[cfg(test)]
mod tests {
    use super::known_runners;

    #[test]
    fn runners_known_for_a_pair_of_machines() {
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let none = |_: &str| false;
        // The same system and processor runs directly, whatever the C library.
        assert_eq!(known_runners("linux-x64", "linux-x64-musl", &none), None);
        assert_eq!(known_runners("windows-x64", "windows-x64-gnu", &none), None);
        assert_eq!(known_runners("macos-arm64", "macos-x64", &none), None);
        assert_eq!(
            known_runners("linux-x64", "linux-arm64", &none),
            Some(vec![words(&["qemu-aarch64"]), words(&["qemu-aarch64-static"])])
        );
        assert_eq!(
            known_runners("linux-arm64", "linux-x64-musl", &|d| d == "/usr/x86_64-linux-gnu").unwrap()[0],
            words(&["qemu-x86_64", "-L", "/usr/x86_64-linux-gnu"])
        );
        assert_eq!(known_runners("linux-x64", "windows-x64", &none), Some(vec![words(&["wine64"]), words(&["wine"])]));
        // Nothing known runs these.
        assert_eq!(known_runners("linux-x64", "windows-arm64", &none), Some(Vec::new()));
        assert_eq!(known_runners("linux-x64", "macos-arm64", &none), Some(Vec::new()));
        assert_eq!(known_runners("macos-x64", "macos-arm64", &none), Some(Vec::new()));
    }
}
