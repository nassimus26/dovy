// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The release backend of the compiler written in Dovy
//! (`compiler/src/codegen/`, roadmap Phase 3 step 4) is checked against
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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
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
        .arg(root().join("compiler"))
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
