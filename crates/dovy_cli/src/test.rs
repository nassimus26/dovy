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
use std::path::Path;
use std::process::ExitCode;

use dovy_hir::testing::{TestDecl, TestView, test_fn_name, tests_in};

use crate::{Failure, project};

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
    /// Measure line and branch coverage.
    #[arg(long)]
    pub coverage: bool,
    /// Only the documentation examples.
    #[arg(long)]
    pub doc: bool,
    /// In a workspace, test the members of these groups (`kafka`,
    /// `drivers,kafka`, or `all`), chapter 12.6.
    #[arg(long, value_name = "GROUP[,GROUP]")]
    pub group: Option<String>,
    /// In a workspace, test this one member.
    #[arg(short = 'p', long = "package", value_name = "MEMBER")]
    pub package: Option<String>,
}

/// A marker the runner starts its result lines with.
const MARK: char = '\u{1}';

pub fn run(args: &TestArgs, offline: bool) -> Result<ExitCode, Failure> {
    let Some(members) = crate::workspace_members(None, args.group.as_deref(), args.package.as_deref())? else {
        return run_in(args, offline, None);
    };
    let mut code = ExitCode::SUCCESS;
    for m in members {
        eprintln!("Testing {}", m.display());
        match run_in(args, offline, Some(&m)) {
            Ok(c) if c == ExitCode::SUCCESS => {}
            Ok(c) => code = c,
            Err(Failure::Reported) => code = ExitCode::from(1),
            Err(Failure::Message(e)) => {
                eprintln!("error: {}: {e}", m.display());
                code = ExitCode::from(1);
            }
        }
    }
    Ok(code)
}

/// `dovy test` in the project at `dir`, or the current directory.
fn run_in(args: &TestArgs, offline: bool, dir: Option<&Path>) -> Result<ExitCode, Failure> {
    for (on, what, when) in [
        (args.release, "--release", "with the LLVM backend, in Phase 2"),
        (args.changed, "--changed", "with the query graph's file dependencies, in Phase 2"),
        (args.coverage, "--coverage", "with the LLVM backend's instrumentation, in Phase 2"),
        (args.doc, "--doc", "with `dovy doc`, in Phase 2"),
    ] {
        if on {
            return Err(format!("`dovy test {what}` arrives {when}").into());
        }
    }
    let deps = project::DepOptions { offline, dev: true, ..Default::default() };
    let tmp = std::env::temp_dir().join("dovy-test");
    let unit = project::load(dir, crate::targets::host_triple(), &tmp, &deps)?;
    let Some(root) = unit.root.clone() else { return Err("`dovy test` runs in a project".to_string().into()) };
    let is_test = |f: &project::File| {
        f.path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("_test"))
            || f.path.starts_with(root.join("tests"))
    };
    let test_files: Vec<bool> = unit.files.iter().map(is_test).collect();

    // The program alone: test code must not be needed to compile it.
    let mut program = unit.clone();
    let keep: Vec<usize> = (0..unit.files.len()).filter(|i| !test_files[*i]).collect();
    program.files = keep.iter().map(|i| unit.files[*i].clone()).collect();
    if !unit.file_scope.is_empty() {
        program.file_scope = keep.iter().map(|i| unit.file_scope[*i]).collect();
    }
    crate::check_and_lower(&program, None)?;

    // The test view, with the runner.
    let parses: Vec<_> = unit.files.iter().map(|f| f.parse()).collect();
    let tests = tests_in(&parses);
    let jobs = args.jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get())).max(1);
    let selected = select(&tests, &unit, args);
    let ignored: Vec<usize> =
        selected.iter().copied().filter(|k| tests[*k].ignore.is_some() && !exact(args, &tests[*k])).collect();
    let to_run: Vec<usize> = selected.iter().copied().filter(|k| !ignored.contains(k)).collect();

    let mut view_unit = unit.clone();
    view_unit.files.push(project::File {
        display: "<test runner>".into(),
        path: root.join("<test runner>"),
        text: runner(&tests, &to_run, jobs, args.fail_fast),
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
    let mir = crate::check_and_lower(&view_unit, Some(&view))?;

    let out_dir = root.join("target").join("test");
    view_unit.out_dir = out_dir.clone();
    let exe = out_dir.join(project::exe_name(&format!("{}_test", unit.name), crate::targets::host_triple()));
    crate::emit(&view_unit, &mir, &exe, false, &crate::Extra::default())?;

    let started = std::time::Instant::now();
    let output = std::process::Command::new(&exe)
        .current_dir(&root)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let elapsed = started.elapsed();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let results = read_results(&stdout);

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
    let crashed = !output.status.success() && !args.fail_fast || (!output.status.success() && failed.is_empty());

    let other = test_output(&stdout);
    for r in &failed {
        let t = &tests[r.k];
        let file = &unit.files[t.file].display;
        eprintln!("\nFAIL test \"{}\" ({file}, {} ms)", t.name, r.ms);
        for line in r.message.lines() {
            eprintln!("  {line}");
        }
    }
    if (!failed.is_empty() || crashed) && !other.trim().is_empty() {
        eprintln!("\noutput of the tests:\n{other}");
    }
    if crashed && !not_run.is_empty() {
        let names: Vec<String> = not_run.iter().map(|k| format!("\"{}\"", tests[*k].name)).collect();
        eprintln!("\nthe test runner stopped ({}) before finishing: {}", output.status, names.join(", "));
    }
    let skipped = tests.len() - selected.len();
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
    eprintln!("\ntest result: {verdict}. {summary}; {:.2} s", elapsed.as_secs_f64());

    let xml = junit(&unit, &tests, &results, &ignored, elapsed.as_secs_f64());
    let _ = std::fs::write(out_dir.join("junit.xml"), xml);
    Ok(if verdict == "ok" { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// The tests a run selects, by filter and tag, in order.
fn select(tests: &[TestDecl], unit: &project::Unit, args: &TestArgs) -> Vec<usize> {
    let any_exact = args.filter.as_ref().is_some_and(|f| tests.iter().any(|t| &t.name == f));
    (0..tests.len())
        .filter(|k| {
            let t = &tests[*k];
            if t.table {
                return false;
            }
            let package = &unit.files[t.file].package;
            let by_name = match &args.filter {
                None => true,
                Some(f) if any_exact => &t.name == f,
                Some(f) => t.name.contains(f.as_str()) || package.contains(f.as_str()),
            };
            by_name
                && (args.tag.is_empty() || t.tags.iter().any(|g| args.tag.contains(g)))
                && !t.tags.iter().any(|g| args.skip_tag.contains(g))
        })
        .collect()
}

/// A test named exactly runs even when it is ignored.
fn exact(args: &TestArgs, t: &TestDecl) -> bool {
    args.filter.as_deref() == Some(t.name.as_str())
}

/// The runner's source: `__outcome_K` turns each test's `Err` into text;
/// `__run` times it, catches its failure and applies its time limit;
/// `__main` starts the tests in waves.
fn runner(tests: &[TestDecl], to_run: &[usize], jobs: usize, fail_fast: bool) -> String {
    let mut s = String::from(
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

fun __run(k: Int, limit: Int, body: () -> String): Bool {
    let start = nowNanos()
    let caught = catchFailure { timeout(Duration(limit)) { body() } }
    let ms = (nowNanos() - start) / 1000000
    var text = ""
    match caught {
        Ok(r) -> {
            text = r ?? "timed out after ${limit / 1000000} ms"
        }
        Err(f) -> {
            text = "failure: ${f.message}\n${f.trace}"
        }
    }
    if text == "" {
        print("\u{1}pass $k $ms")
        return true
    }
    print("\u{1}fail $k $ms\n$text\n\u{1}end")
    return false
}
"#,
    );
    for k in to_run {
        let f = test_fn_name(*k);
        writeln!(
            s,
            "\nfun __outcome_{k}(): String {{\n    match {f}() {{\n        Ok(_) -> return \"\"\n        Err(e) -> return __describe(e)\n    }}\n}}"
        )
        .unwrap();
    }
    // Waves: parallel tests in groups of `jobs`, then each `@Serial` one
    // alone.
    let (serial, parallel): (Vec<usize>, Vec<usize>) = to_run.iter().partition(|k| tests[**k].serial);
    let mut waves: Vec<Vec<usize>> = parallel.chunks(jobs).map(<[usize]>::to_vec).collect();
    waves.extend(serial.into_iter().map(|k| vec![k]));
    s.push_str("\nfun __main() {\n    var ok = true\n");
    for (w, wave) in waves.iter().enumerate() {
        if w > 0 && fail_fast {
            s.push_str("    if not ok {\n        return\n    }\n");
        }
        for k in wave {
            let limit = tests[*k].timeout();
            writeln!(s, "    let t{k} = async {{ __run({k}, {limit}, {{ __outcome_{k}() }}) }}").unwrap();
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
    out.sort_by_key(|o| o.k);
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

fn package_or_root(package: &str, name: &str) -> String {
    if package.is_empty() { name.to_string() } else { package.to_string() }
}
