// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Profile-guided optimization (chapter 27.3): `--pgo record` builds a
//! program that writes its profile when it runs, and `--pgo <recording>`
//! optimizes with it, with the same behaviour.

use std::path::Path;
use std::process::{Command, Output};

const PROGRAM: &str = "fun classify(n: Int): Int {
    if n % 97 == 0 { return 3 }
    if n % 2 == 0 { return 1 }
    return 2
}

fun main() {
    var t = 0
    for i in 0..20000 {
        t += classify(i)
    }
    print(t)
    require(t > 0, \"no work\")
}
";

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Whether this machine can record: clang, its profile runtime and
/// `llvm-profdata`.
fn can_record(dir: &Path) -> bool {
    if dovy_codegen_llvm::find_clang().is_err() || cfg!(windows) {
        return false;
    }
    let out = dovy(dir, &["build", "--release", "--pgo", "record", "hot.dovy"]);
    out.status.success()
}

#[test]
fn recorded_profile_optimizes_the_same_program() {
    let dir = std::env::temp_dir().join(format!("dovy-pgo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hot.dovy"), PROGRAM).unwrap();
    if !can_record(&dir) {
        eprintln!("skipped: recording needs clang with its profile runtime");
        return;
    }
    let run = Command::new(dir.join("release/hot")).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    let expected = text(&run.stdout);
    let raw: Vec<_> = std::fs::read_dir(dir.join("hot.pgo")).unwrap().collect();
    assert_eq!(raw.len(), 1, "one run, one raw profile");

    let out = dovy(&dir, &["build", "--release", "--pgo", "hot.pgo", "hot.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!text(&out.stderr).contains("out of date"), "{}", text(&out.stderr));
    assert!(dir.join(".dovy-build/release/hot.profdata").is_file());
    let optimized = Command::new(dir.join("release/hot")).output().unwrap();
    assert_eq!(text(&optimized.stdout), expected);
    // No profile is written by a build that uses one.
    assert_eq!(std::fs::read_dir(dir.join("hot.pgo")).unwrap().count(), 1);

    // A changed function is optimized without its stale profile, and said so.
    std::fs::write(dir.join("hot.dovy"), PROGRAM.replace("return 2", "if n % 5 == 0 { return 4 }\n    return 2"))
        .unwrap();
    let out = dovy(&dir, &["build", "--release", "--pgo", "hot.pgo", "hot.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("the profile is out of date for 1 function"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A loop the profile says is hot is checked as if its function were
/// `@Hot` (chapter 27.4): what the optimizer left in it is a warning. This
/// needs the profile of internal functions, named after the module rather
/// than the build's scratch directory, to reach the build that uses it.
#[test]
fn the_profile_names_hot_loops() {
    let dir = std::env::temp_dir().join(format!("dovy-pgo-hot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let program = "fun pick(xs: List<Int>, at: List<Int>): Int {
    var t = 0
    for i in at {
        t += xs[i]
    }
    return t
}

fun once(xs: List<Int>): Int {
    var t = 0
    for x in xs {
        t += x
    }
    return t
}

fun main() {
    var xs: List<Int> = []
    for i in 0..<100000 {
        xs.add(i % 7)
    }
    var t = 0
    for r in 0..<40 {
        t += pick(xs, xs)
    }
    print(t + once([1, 2, 3]))
}
";
    std::fs::write(dir.join("hot.dovy"), program).unwrap();
    if !can_record(&dir) {
        eprintln!("skipped: recording needs clang with its profile runtime");
        return;
    }
    let run = Command::new(dir.join("release/hot")).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    let out = dovy(&dir, &["build", "--release", "--pgo", "hot.pgo", "hot.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        err.contains(
            "index check left in a loop, and the profile says this loop is hot [perf-hot-loop]\n  --> hot.dovy:4"
        ),
        "{err}"
    );
    // The loop that ran three times is not hot.
    assert!(!err.contains("hot.dovy:12"), "{err}");
    // Without a profile or `@Hot`, the same build says nothing.
    let out = dovy(&dir, &["build", "--release", "hot.dovy"]);
    assert!(!text(&out.stderr).contains("perf-hot-loop"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pgo_needs_a_release_build_and_a_profile() {
    let dir = std::env::temp_dir().join(format!("dovy-pgo-errors-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    std::fs::write(dir.join("hot.dovy"), PROGRAM).unwrap();
    let out = dovy(&dir, &["build", "--pgo", "record", "hot.dovy"]);
    assert!(text(&out.stderr).contains("`--pgo` is for release builds"), "{}", text(&out.stderr));
    if dovy_codegen_llvm::find_clang().is_ok() {
        let out = dovy(&dir, &["build", "--release", "--pgo", "missing", "hot.dovy"]);
        assert!(text(&out.stderr).contains("no profile at"), "{}", text(&out.stderr));
        let out = dovy(&dir, &["build", "--release", "--pgo", "empty", "hot.dovy"]);
        assert!(text(&out.stderr).contains("holds no profile"), "{}", text(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
