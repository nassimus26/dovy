// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The release backend of the compiler written in Dovy
//! (`src/compiler/src/codegen/`, roadmap Phase 4 step 4) is checked against
//! this one's (`dovy_codegen_llvm`). `dovy mir-text` writes a lowered
//! program, `dovy llvm-ir` the LLVM IR this compiler's backend writes for
//! it, and `dovyc llvm-ir` must write the same IR, byte for byte, from the
//! MIR text. The host's triple is compared, then the other platforms
//! whose C conventions differ (Arm on macOS and Linux, Windows), on a few
//! programs that call C, and release builds split into parts.
//!
//! One conformance program in eight is taken, with every benchmark;
//! `DOVY_SELFHOST_ALL=1` takes them all.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The compiler written in Dovy, built once for the tests of this file:
/// two builds of one project at once would share its build directory.
fn dovyc(_dir: &Path) -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT.get_or_init(|| build_dovyc(&tempfile::tempdir().unwrap().keep())).clone()
}

fn build_dovyc(dir: &Path) -> PathBuf {
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg(root().join("src/compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(
        out.status.success(),
        "the compiler written in Dovy does not build:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

fn sorted(dir: PathBuf, file: Option<&str>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| match file {
            Some(f) => e.path().join(f),
            None => e.path(),
        })
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "dovy"))
        .collect();
    out.sort();
    out
}

fn programs() -> Vec<PathBuf> {
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let run = sorted(root().join("tests/conformance/run"), None);
    let mut out: Vec<PathBuf> =
        run.into_iter().enumerate().filter(|(i, _)| all || i % 8 == 0).map(|(_, p)| p).collect();
    out.extend(sorted(root().join("bench/general"), Some("main.dovy")));
    out
}

/// Compare the IR of `program` for `target` (the host's when `None`);
/// false when this compiler rejects the program here.
fn compare(exe: &Path, dir: &Path, program: &Path, target: Option<&str>, parts: Option<usize>) -> bool {
    let mir = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("mir-text").arg(program).output().expect("runs dovy");
    if !mir.status.success() {
        return false;
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_dovy"));
    command.arg("llvm-ir").arg(program);
    if let Some(t) = target {
        command.arg("--target").arg(t);
    }
    if let Some(n) = parts {
        command.arg("--parts").arg(n.to_string());
    }
    let want = command.output().expect("runs dovy");
    if !want.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&want.stdout).into_owned();
    let (first, ir) = text.split_once('\n').expect("a first line");
    let dot: Vec<&str> = first.strip_prefix("; dot ").expect("the dot features").split(' ').collect();
    let triple = ir
        .lines()
        .find_map(|l| l.strip_prefix("target triple = \""))
        .and_then(|l| l.strip_suffix('"'))
        .expect("a target triple");
    let path = dir.join("program.mir");
    std::fs::write(&path, &mir.stdout).unwrap();
    let mut command = Command::new(exe);
    command.arg("llvm-ir").arg(&path).arg(triple).args(&dot);
    if let Some(n) = parts {
        command.arg(n.to_string());
    }
    let got = command.output().expect("runs dovyc");
    assert!(
        got.status.success(),
        "dovyc llvm-ir failed on {} for {triple}:\n{}{}",
        program.display(),
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&got.stderr)
    );
    let got = String::from_utf8_lossy(&got.stdout);
    if ir != got {
        let line = ir.lines().zip(got.lines()).position(|(a, b)| a != b);
        panic!(
            "{} for {triple}: the LLVM IR differs at line {:?} ({} and {} lines):\n  rust: {:?}\n  dovy: {:?}",
            program.display(),
            line.map(|n| n + 1),
            ir.lines().count(),
            got.lines().count(),
            line.and_then(|n| ir.lines().nth(n)),
            line.and_then(|n| got.lines().nth(n)),
        );
    }
    true
}

#[test]
fn the_dovy_compiler_writes_the_llvm_ir_of_the_rust_compiler() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut compared = 0;
    for program in &programs() {
        compared += usize::from(compare(&exe, dir.path(), program, None, None));
    }
    assert!(compared > 40, "only {compared} programs compared");
    // The C conventions of the other platforms, on programs that pass
    // structs and enums to C and back.
    let ffi: Vec<PathBuf> = sorted(root().join("tests/conformance/run"), None)
        .into_iter()
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("c_")))
        .collect();
    let mut other = 0;
    for target in ["aarch64-apple-darwin", "aarch64-unknown-linux-gnu", "x86_64-pc-windows-msvc"] {
        for program in &ffi {
            other += usize::from(compare(&exe, dir.path(), program, Some(target), None));
        }
    }
    assert!(other > 0, "no program calling C was compared on another platform");
    // A release build split across cores: the functions shared out as
    // this compiler shares them, each part with its declarations of the
    // others' functions and copies of their small ones.
    let mut split = 0;
    for program in sorted(root().join("bench/general"), Some("main.dovy")) {
        for parts in [2, 5] {
            split += usize::from(compare(&exe, dir.path(), &program, None, Some(parts)));
        }
    }
    assert!(split > 10, "only {split} split builds compared");
}

/// Compare the object `dovyc object` builds from the MIR of `program`
/// with the one this compiler's backend builds: clang run the same way,
/// and the same trace table read back from the same DWARF. False when
/// this compiler rejects the program here.
fn compare_object(
    exe: &Path,
    dir: &Path,
    program: &Path,
    target: Option<&str>,
    mode: &str,
    parts: Option<usize>,
) -> bool {
    let mir = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("mir-text").arg(program).output().expect("runs dovy");
    if !mir.status.success() {
        return false;
    }
    let want = dir.join("want.o");
    let mut command = Command::new(env!("CARGO_BIN_EXE_dovy"));
    command.arg("llvm-ir").arg(program).arg("--object").arg(&want);
    if let Some(t) = target {
        command.arg("--target").arg(t);
    }
    match mode {
        "release" => drop(command.arg("--release")),
        "mixed" => drop(command.arg("--mixed")),
        _ => {}
    }
    if let Some(n) = parts {
        command.arg("--parts").arg(n.to_string());
    }
    // Optimized whole builds also write the `--explain` report.
    let explain = mode != "dev" && parts.is_none();
    if explain {
        command.arg("--explain").arg(dir.join("want.txt"));
    }
    let out = command.output().expect("runs dovy");
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let first = text.lines().next().expect("a first line");
    let dot: Vec<&str> = first.strip_prefix("; dot ").expect("the dot features").split(' ').collect();
    let triple = text
        .lines()
        .find_map(|l| l.strip_prefix("target triple = \""))
        .and_then(|l| l.strip_suffix('"'))
        .expect("a target triple")
        .to_string();
    let path = dir.join("program.mir");
    std::fs::write(&path, &mir.stdout).unwrap();
    let got = dir.join("got.o");
    let mut command = Command::new(exe);
    command.arg("object").arg(&path).arg(&triple).args(&dot).arg(&got);
    command.arg(mode);
    if let Some(n) = parts {
        command.arg(n.to_string());
    }
    if explain {
        command.arg(format!("--explain={}", dir.join("got.txt").display()));
    }
    let run = command.output().expect("runs dovyc");
    assert!(
        run.status.success() && run.stdout.is_empty(),
        "dovyc object failed on {} for {triple}:\n{}{}",
        program.display(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    let pairs: Vec<(PathBuf, PathBuf)> = match parts {
        None => vec![(want, got)],
        Some(n) => (0..n.max(2)).map(|i| (dir.join(format!("want.o.{i}")), dir.join(format!("got.o.{i}")))).collect(),
    };
    // The same warnings of code generation (`perf-hot-loop`), and the
    // same report.
    assert_eq!(
        codegen_warnings(&out.stderr),
        codegen_warnings(&run.stderr),
        "{} for {triple} ({mode}): the warnings differ",
        program.display()
    );
    if explain {
        let (w, g) = (std::fs::read_to_string(dir.join("want.txt")), std::fs::read_to_string(dir.join("got.txt")));
        assert_eq!(w.unwrap(), g.unwrap(), "{} for {triple} ({mode}): the reports differ", program.display());
    }
    for (w, g) in pairs {
        let (w, g) = (std::fs::read(&w).unwrap(), std::fs::read(&g).unwrap());
        assert!(
            w == g,
            "{} for {triple} ({}): the objects differ ({} and {} bytes)",
            program.display(),
            mode,
            w.len(),
            g.len()
        );
    }
    true
}

/// The warnings of code generation in `stderr`, without the front end's.
fn codegen_warnings(stderr: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(stderr)
        .split("\n\n")
        .filter(|w| w.contains("[perf-hot-loop]") || w.contains("the profile is out of date"))
        .map(str::to_string)
        .collect()
}

/// A `@Hot` function whose loop keeps its index and overflow checks.
const HOT: &str = "@Hot
fun pick(xs: List<Int>, at: List<Int>): Int {
    var total = 0
    for i in at {
        total += xs[i]
    }
    return total
}

fun main() {
    print(pick([1, 2, 3], [0, 2]))
}
";

/// `dovyc object` runs clang and adds the trace table: the objects are
/// the same as this compiler's, release and dev, whole, split and mixed, with
/// ELF, Mach-O and COFF read back, and so are the `--explain` reports and
/// the `perf-hot-loop` warnings. Run on x86-64 Linux only, which
/// builds the objects of the other platforms too (to save CI minutes),
/// and skipped without clang, as release builds are.
#[test]
fn the_dovy_compiler_builds_the_objects_of_the_rust_compiler() {
    if !(cfg!(target_os = "linux") && cfg!(target_arch = "x86_64")) {
        eprintln!("selfhost objects: SKIPPED, checked on x86-64 Linux");
        return;
    }
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("selfhost objects: SKIPPED, clang is missing");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let run = sorted(root().join("tests/conformance/run"), None);
    let benches = sorted(root().join("bench/general"), Some("main.dovy"));
    let mut compared = 0;
    for program in run.iter().step_by(60) {
        compared += usize::from(compare_object(&exe, dir.path(), program, None, "dev", None));
    }
    for program in benches.iter().take(1) {
        compared += usize::from(compare_object(&exe, dir.path(), program, None, "release", None));
    }
    compared += usize::from(compare_object(&exe, dir.path(), &run[0], None, "release", Some(3)));
    // The half of a mixed dev build LLVM compiles: the `@Optimize` functions.
    let optimize = root().join("tests/conformance/run/optimize.dovy");
    compared += usize::from(compare_object(&exe, dir.path(), &optimize, None, "mixed", None));
    // Checks left in the loops of a `@Hot` function: `perf-hot-loop`.
    let hot = dir.path().join("hot.dovy");
    std::fs::write(&hot, HOT).unwrap();
    compared += usize::from(compare_object(&exe, dir.path(), &hot, None, "release", None));
    assert!(compared > 5, "only {compared} objects compared");
    // Mach-O and COFF, and Arm64 ELF, read back on any host.
    let calls = root().join("tests/conformance/run/c_calls.dovy");
    for target in ["aarch64-apple-darwin", "x86_64-apple-darwin", "aarch64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
    {
        assert!(compare_object(&exe, dir.path(), &calls, Some(target), "dev", None), "c_calls on {target}");
    }
}

/// The runtime library `dovy build` writes beside its objects, for
/// `dovyc build` to link with: the directory that holds it.
fn runtime_dir(dir: &Path) -> PathBuf {
    let project = dir.join("runtime");
    std::fs::create_dir_all(&project).unwrap();
    // A program without `crypto` and one with it: each writes its runtime
    // library (the one with AWS-LC is the compiler's own).
    std::fs::write(project.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    std::fs::write(
        project.join("digest.dovy"),
        "import crypto\n\nfun main() {\n    print(crypto.sha256(\"hello\".bytes()).count)\n}\n",
    )
    .unwrap();
    for program in ["hello.dovy", "digest.dovy"] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .arg(program)
            .current_dir(&project)
            .output()
            .expect("runs dovy");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    project.join(".dovy-build")
}

/// A program with what `--pgo` of a recording tells apart: a call through a
/// method table, a function value, a loop on the line of its checks.
const SAMPLED: &str = "trait Shape {
    fun area(k: Int): Int
}
class A(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 7
}
class B(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 11
}

fun sum(shapes: List<any Shape>, n: Int): Int {
    var t = 0
    for i in 0..<n { t += shapes[i % shapes.count].area(i) }
    return t
}

fun apply(n: Int, f: (Int) -> Int): Int {
    var t = 0
    for i in 0..<n {
        t += f(i)
    }
    return t
}

fun main() {
    let shapes: List<any Shape> = [A(1), B(2)]
    print(sum(shapes, 1000))
    print(apply(100) { it % 5 })
}
";

/// A recording of it, from when it had two lines less above `sum`, and some
/// samples of a function that is gone.
const SAMPLES: &str = "dovyrec 1 99 cpu release/llvm/0.6.0
cpu 1000000 100 0
60\tB.area sampled.dovy:8\tsum sampled.dovy:11\tmain sampled.dovy:25
15\tmemcpy\tsum sampled.dovy:11\tmain sampled.dovy:25
5\tmain.<lambda:26> sampled.dovy:26\tapply sampled.dovy:18\tmain sampled.dovy:26
10\t(sleeping)\tmain sampled.dovy:25
20\tgone sampled.dovy:40\tmain sampled.dovy:25
";

/// `--pgo prod.dovyrec`: the sample profile made of a recording and the IR
/// of the build that follows it are the same, byte for byte, and so is what
/// both compilers say of it; the program runs as it did.
#[test]
fn the_dovy_compiler_follows_a_recording_as_the_rust_compiler_does() {
    let kept = tempfile::tempdir().unwrap();
    let dir = kept.path();
    let exe = dovyc(dir);
    std::fs::write(dir.join("sampled.dovy"), SAMPLED).unwrap();
    std::fs::write(dir.join("prod.dovyrec"), SAMPLES).unwrap();
    std::fs::write(dir.join("waits.dovyrec"), "waits 1 99\n").unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
    let run = |command: &mut Command, args: &[&str]| {
        let out = command.args(args).current_dir(dir).env("NO_COLOR", "1").output().expect("runs");
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    };
    let dovy = || Command::new(env!("CARGO_BIN_EXE_dovy"));
    let (ok, mir, err) = run(&mut dovy(), &["mir-text", "sampled.dovy"]);
    assert!(ok, "{err}");
    std::fs::write(dir.join("sampled.mir"), mir).unwrap();
    let (ok, want, said) = run(&mut dovy(), &["llvm-ir", "sampled.dovy", "--pgo", "prod.dovyrec"]);
    assert!(ok, "{said}");
    assert!(said.contains("pgo: 80% of the samples matched (80 of 100, 1 recording)"), "{said}");
    let (first, want) = want.split_once('\n').unwrap();
    let triple = want.lines().find_map(|l| l.strip_prefix("target triple = \"")?.strip_suffix('"')).unwrap();
    let mut args = vec!["llvm-ir", "sampled.mir", triple];
    args.extend(first.strip_prefix("; dot ").unwrap().split(' '));
    args.push("--pgo=prod.dovyrec");
    let (ok, got, err) = run(&mut Command::new(&exe), &args);
    assert!(ok, "{got}{err}");
    assert_eq!(err, said);
    let differs = want.lines().zip(got.lines()).find(|(a, b)| a != b);
    assert!(want == got, "the profile or the IR differs: {differs:?}");
    assert!(want.contains("use-sample-profile") && want.contains("discriminator: 2"), "the IR is not marked");

    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("selfhost recording: no build, clang is missing");
        return;
    }
    let runtime = runtime_dir(dir);
    let (std, prelude) = (root().join("src/std"), root().join("src/compiler-rs/dovy_hir/src"));
    let output = format!("followed{}", std::env::consts::EXE_SUFFIX);
    let build = |recording: &[&str]| {
        let mut command = Command::new(&exe);
        command.args(["build", "--release", "sampled.dovy", "-o", &output]);
        command.arg("--std").arg(&std).arg("--prelude").arg(&prelude).arg("--runtime").arg(&runtime);
        let mine = run(&mut command, recording);
        let theirs = run(dovy().args(["build", "--release", "sampled.dovy"]), recording);
        // Each names its own program last.
        let said = |err: &str| err.lines().filter(|l| !l.starts_with("Built ")).collect::<Vec<_>>().join("\n");
        assert_eq!((mine.0, said(&mine.2)), (theirs.0, said(&theirs.2)));
        mine
    };
    let (ok, _, err) = build(&["--pgo", "prod.dovyrec", "--pgo", "prod.dovyrec"]);
    assert!(ok && err.contains("(160 of 200, 2 recordings)"), "{err}");
    assert!(err.contains("the profile says this loop is hot"), "{err}");
    let program = run(&mut Command::new(dir.join(&output)), &[]);
    assert_eq!(
        program,
        run(&mut Command::new(dir.join("release").join(format!("sampled{}", std::env::consts::EXE_SUFFIX))), &[])
    );
    assert!(program.0);
    let (ok, _, err) = build(&["--pgo", "waits.dovyrec"]);
    assert!(!ok && err.contains("is a recording of waits"), "{err}");
    let (ok, _, err) = build(&["--pgo", "prod.dovyrec", "--pgo", "record"]);
    assert!(!ok && err.contains("`--pgo` is given more than once"), "{err}");

    // `--pgo auto`: the benchmarks of a project, run and recorded.
    let project = dir.join("mixer");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("dovy.toml"), "[package]\nname = \"mixer\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(
        project.join("src/main.dovy"),
        "fun mixed(n: Int): Int {\n    var t = 0\n    for i in 0..<n { t = t * 31 % 1000003 + i % 7 }\n    return t\n}\n\nfun main() {\n    print(mixed(10))\n}\n",
    )
    .unwrap();
    std::fs::write(
        project.join("src/main_test.dovy"),
        "import perf.{measure, consume}\n\nbench \"mixing\" {\n    measure { consume(mixed(200000)) }\n}\n",
    )
    .unwrap();
    let mut command = Command::new(&exe);
    command.args(["build", "--release", "--pgo", "auto", "mixer"]);
    command.arg("--std").arg(&std).arg("--prelude").arg(&prelude).arg("--runtime").arg(&runtime);
    let (ok, _, err) = run(&mut command, &[]);
    assert!(ok && err.contains("pgo: running the project's benchmarks"), "{err}");
    assert!(err.contains("% of the samples matched"), "{err}");
    let profile = std::fs::read_to_string(project.join("target/release/mixer.samples.prof")).unwrap();
    assert!(profile.contains("5mixed:"), "{profile}");
}

/// What a conformance program printed, its status and its error output
/// against the files beside it, as tests/conformance.rs compares them.
fn behaves_as_specified(program: &Path, out: &std::process::Output) -> Result<(), String> {
    let text = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
    // The compiler's own warnings lead what `dovy run` wrote on the
    // standard error; `dovyc build` does not write them yet.
    let file = |ext: &str| {
        std::fs::read_to_string(program.with_extension(ext)).map(|s| {
            let s = s.replace("\r\n", "\n");
            // The compiler says where: a program may write warnings too.
            let placed = s.lines().nth(1).is_some_and(|l| l.trim_start().starts_with("--> "));
            if !s.starts_with("warning: ") || !placed {
                return s;
            }
            let at = s.find("\nfailure:").map_or(s.len(), |i| i + 1);
            s[at..].to_string()
        })
    };
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    let code = out.status.code();
    if let Ok(status) = file("status") {
        let want: i32 = status.trim().parse().expect("a `.status` file holds a number");
        // The warnings may be the program's own, about its configuration.
        let whole = std::fs::read_to_string(program.with_extension("stderr")).unwrap_or_default();
        let whole = whole.replace("\r\n", "\n");
        if code != Some(want) || (whole != stderr && file("stderr").unwrap_or_default() != stderr) {
            return Err(format!("status {code:?}, expected {want}\n{stderr}"));
        }
    } else if let Ok(failure) = file("fail") {
        if code != Some(70) || failure != stderr {
            return Err(format!("status {code:?}, expected the failure\n{failure}--- got\n{stderr}"));
        }
        return Ok(());
    } else if code != Some(0) {
        return Err(format!("failed with {code:?}\n{stderr}"));
    }
    let want = file("out").unwrap_or_default();
    if want != stdout {
        return Err(format!("printed\n{stdout}--- expected\n{want}"));
    }
    Ok(())
}

/// `dovyc build` builds a program from its sources alone, as `dovy build`
/// does: the driver loads it with the standard library, lowering and the
/// passes make its MIR, the backend its object, and `cc` links it with the
/// runtime. The programs it builds behave as the conformance suite says,
/// in dev and release builds. A sample of the suite, on x86-64 Linux, on
/// Intel Macs and on Windows (x86-64 and Arm64), where dev builds go
/// through the compiler's own code generators: `DOVY_SELFHOST_ALL=1` takes every
/// program. Programs that import C headers are left out: this compiler
/// does not write their bindings yet.
#[test]
fn the_dovy_compiler_builds_programs_that_run() {
    if !((cfg!(any(target_os = "linux", target_os = "macos")) && cfg!(target_arch = "x86_64")) || cfg!(windows)) {
        eprintln!("selfhost build: SKIPPED, checked on x86-64 Linux, on Intel Macs and on Windows");
        return;
    }
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("selfhost build: SKIPPED, clang is missing");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let runtime = runtime_dir(dir.path());
    let run = root().join("tests/conformance/run");
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some();
    let programs: Vec<PathBuf> = sorted(run.clone(), None)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .filter(|p| !std::fs::read_to_string(p).unwrap_or_default().contains("import c "))
        .collect();
    let (mut built, mut failures) = (0, Vec::new());
    for (i, program) in programs.iter().enumerate() {
        // Each time, how deep the code generators' own code goes.
        let stacks = program.ends_with("fiber_stacks.dovy") || program.ends_with("wide_frames.dovy");
        if !all && i % 20 != 2 && !stacks {
            continue;
        }
        // One program in three is built for release.
        let release = !stacks && (if all { i } else { i / 20 }) % 3 == 1;
        let name = program.file_name().unwrap().to_str().unwrap();
        let output = dir.path().join(program.file_stem().unwrap()).with_extension(std::env::consts::EXE_EXTENSION);
        let mut build = Command::new(&exe);
        build.arg("build").arg(name).arg("-o").arg(&output).current_dir(&run);
        build
            .arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"));
        build.arg("--runtime").arg(&runtime);
        if release {
            build.arg("--release");
        }
        let b = build.output().expect("runs dovyc");
        let errors = String::from_utf8_lossy(&b.stderr);
        // The runtime with AWS-LC is written only by a build that needs it.
        if errors.contains("no libdovy_runtime_crypto.a") || errors.contains("no dovy_runtime_crypto.lib") {
            continue;
        }
        if !b.status.success() {
            failures.push(format!(
                "{name}: dovyc build failed ({})\n{}{errors}",
                b.status,
                String::from_utf8_lossy(&b.stdout)
            ));
            continue;
        }
        let input = std::fs::read(program.with_extension("in")).ok();
        let args = std::fs::read_to_string(program.with_extension("args")).unwrap_or_default();
        let mut command = Command::new(&output);
        command.args(args.lines()).current_dir(&run).env("DOVY_PROFILE", "dev");
        // The full engine of `script` (chapter 31.10) runs scripts in this
        // `dovy`.
        command.env("DOVY_SCRIPT_WORKER", env!("CARGO_BIN_EXE_dovy"));
        command.stdin(if input.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() });
        command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let mut child = command.spawn().expect("the program starts");
        if let Some(bytes) = input {
            use std::io::Write;
            let mut stdin = child.stdin.take().unwrap();
            std::thread::spawn(move || stdin.write_all(&bytes));
        }
        let out = child.wait_with_output().expect("the program runs");
        built += 1;
        if let Err(e) = behaves_as_specified(program, &out) {
            failures.push(format!("{name} ({}): {e}", if release { "release" } else { "dev" }));
        }
        let _ = std::fs::remove_file(&output);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(built >= 10, "only {built} programs built");
    builds_at_once(&exe, &runtime, dir.path());
    debugs_native_code(&exe, &runtime, dir.path());
    compiles_itself_to_a_fixed_point(&exe, &runtime, dir.path());
}

/// Builds of one program started at the same moment by the Dovy compiler
/// write the same objects beside it: each holds the lock of the build
/// directory while it writes and links them (`objectsLocked` in
/// src/compiler/src/driver/cachelock.dovy), so none links the half-written
/// object of another.
fn builds_at_once(exe: &Path, runtime: &Path, dir: &Path) {
    let project = dir.join("crowd");
    std::fs::create_dir_all(&project).unwrap();
    let output = project.join("crowd").with_extension(std::env::consts::EXE_EXTENSION);
    for round in 0..3 {
        let mut text = String::new();
        for i in 0..300 {
            text.push_str(&format!("fun step{i}(x: Int): Int = (x * {} + {i}) % 1000003\n", i + 3));
        }
        text.push_str("fun main() {\n    var x = 1\n");
        for i in 0..300 {
            text.push_str(&format!("    x = step{i}(x)\n"));
        }
        text.push_str(&format!("    print(\"round {round} ${{x > 0}}\")\n}}\n"));
        std::fs::write(project.join("crowd.dovy"), text).unwrap();
        let builds: Vec<_> = (0..3)
            .map(|_| {
                let mut build = Command::new(exe);
                build.arg("build").arg("crowd.dovy").arg("-o").arg(&output).current_dir(&project);
                build
                    .arg("--std")
                    .arg(root().join("src/std"))
                    .arg("--prelude")
                    .arg(root().join("src/compiler-rs/dovy_hir/src"));
                build.arg("--runtime").arg(runtime);
                build.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
                build.spawn().expect("runs dovyc")
            })
            .collect();
        for b in builds {
            let b = b.wait_with_output().unwrap();
            assert!(b.status.success(), "builds at once, round {round}:\n{}", String::from_utf8_lossy(&b.stderr));
        }
        let run = Command::new(&output).output().expect("the program starts");
        assert!(run.status.success(), "builds at once, round {round}");
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), format!("round {round} true\n"));
    }
}

/// The Dovy compiler builds itself (a dev build, by its own code
/// generator), and the compiler it built builds itself again to the same
/// bytes (the fixed point of Phase 4).
fn compiles_itself_to_a_fixed_point(exe: &Path, runtime: &Path, dir: &Path) {
    let build = |compiler: &Path, out: &Path| {
        let b = Command::new(compiler)
            .arg("build")
            .arg(root().join("src/compiler"))
            .arg("-o")
            .arg(out)
            .arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .arg("--runtime")
            .arg(runtime)
            .output()
            .expect("runs dovyc");
        assert!(
            b.status.success(),
            "{} build compiler failed ({}):\n{}{}",
            compiler.display(),
            b.status,
            String::from_utf8_lossy(&b.stdout),
            String::from_utf8_lossy(&b.stderr)
        );
        std::fs::read(out).expect("the compiler was written")
    };
    // One name in two folders: a Windows executable names its debug file.
    let name = format!("dovyc{}", std::env::consts::EXE_SUFFIX);
    let (first, second) = (dir.join("first").join(&name), dir.join("second").join(&name));
    std::fs::create_dir_all(first.parent().unwrap()).unwrap();
    std::fs::create_dir_all(second.parent().unwrap()).unwrap();
    let one = build(exe, &first);
    let two = build(&first, &second);
    assert!(one == two, "the compiler the Dovy compiler built builds a different compiler");
}

/// The debug information of the compiler's own dev code generator (chapter
/// 20.1): `gdb` stops on a source line, names the functions and shows
/// arguments, locals, values and enums as written; the DWARF verifies.
fn debugs_native_code(exe: &Path, runtime: &Path, dir: &Path) {
    const PROGRAM: &str = r#"value Point(x: Int, y: Int)

enum Shape {
    Circle(r: Float)
    Rect(w: Float, h: Float)
}

fun area(s: Shape): Float = match s {
    Shape.Circle(r) -> 3.0 * r * r
    Shape.Rect(w, h) -> w * h
}

fun add(a: Int, b: Int): Int {
    let total = a + b
    let p = Point(a, total)
    return p.x + p.y
}

fun main() {
    let n = add(3, 4)
    print("$n ${area(Shape.Rect(2.0, 3.0))}")
}
"#;
    let source = dir.join("debugged.dovy");
    std::fs::write(&source, PROGRAM).unwrap();
    let output = dir.join("debugged").with_extension(std::env::consts::EXE_EXTENSION);
    let b = Command::new(exe)
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .arg("--std")
        .arg(root().join("src/std"))
        .arg("--prelude")
        .arg(root().join("src/compiler-rs/dovy_hir/src"))
        .arg("--runtime")
        .arg(runtime)
        .output()
        .expect("runs dovyc");
    assert!(b.status.success(), "dovyc build failed:\n{}", String::from_utf8_lossy(&b.stderr));
    if cfg!(windows) {
        // No DWARF there: Windows debuggers read CodeView.
        eprintln!("native debug information: SKIPPED on Windows");
        return;
    }
    if Command::new("gdb").arg("--version").output().is_err() {
        eprintln!("native debug information: SKIPPED, gdb is missing");
        return;
    }
    let script = dir.join("debugged.gdb");
    std::fs::write(
        &script,
        "set pagination off\nbreak debugged.dovy:15\nbreak area\nrun\nbt 2\nprint total\nnext\nprint p\ncontinue\nprint s\n",
    )
    .unwrap();
    let out =
        Command::new("gdb").arg("-q").arg("-batch").arg("-x").arg(&script).arg(&output).output().expect("runs gdb");
    let shown = String::from_utf8_lossy(&out.stdout);
    for expected in [
        "add (a=3, b=4) at",
        "debugged.dovy:15",
        "in main () at",
        "$1 = 7",
        "$2 = {x = 3, y = 7}",
        "area (s=...) at",
        "{variant = Rect, Rect = {w = 2, h = 3}}",
    ] {
        assert!(
            shown.contains(expected),
            "gdb does not show `{expected}`:\n{shown}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
