// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy build --explain` (chapter 27.3): the report says, by source line
//! and with the source's names, what the optimizer did.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = "@Optimize
fun square(x: Int): Int = x * x

fun heavy(x: Int): Int {
    var t = x
    for i in 0..50 {
        t = t * 31 + i
        if t > 1000000 { t = t - 999999 }
        t = t * 7 + i * 3
        if t > 2000000 { t = t - 1999999 }
        t = t * 13 + i
        if t > 3000000 { t = t - 2999999 }
    }
    return t
}

fun total(xs: List<Int>): Int {
    var t = 0
    for x in xs {
        t += square(x)
    }
    return t
}

@Optimize
fun twice(x: Int): Int = square(x) * 2

fun main() {
    print(total([1, 2, 3]))
    print(heavy(1) + heavy(2) + heavy(3) + heavy(4) + heavy(5))
    print(twice(3))
}
";

fn dovy(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-explain-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hot.dovy"), PROGRAM).unwrap();
    dir
}

#[test]
fn release_report_names_lines_and_functions() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("release");
    let out = dovy(&dir, &["build", "--release", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report =
        std::fs::read_to_string(dir.join("release/hot.explain.txt")).expect("the report is beside the executable");
    assert!(report.contains("hot.dovy:20  in total\n    inlined `square` into `total`"), "{report}");
    assert!(report.contains("did not inline `heavy` into `main`: too costly to inline (cost "), "{report}");
    // Symbols and the generated entry point stay out of the report.
    assert!(!report.contains("_DV") && !report.contains("dovy_entry"), "{report}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dev_report_covers_optimize_functions() {
    if dovy_codegen_llvm::find_clang().is_err() || cfg!(windows) {
        eprintln!("skipped: mixed builds need clang 15 or later");
        return;
    }
    let dir = scratch("dev");
    let out = dovy(&dir, &["build", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report = std::fs::read_to_string(dir.join("hot.explain.txt")).unwrap();
    assert!(report.contains("inlined `square` into `twice`"), "{report}");
    // Only the @Optimize part went through LLVM.
    assert!(!report.contains("into `total`"), "{report}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_annotations_reach_the_release_inliner() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("hints");
    std::fs::write(
        dir.join("hot.dovy"),
        "@NoInline
fun square(x: Int): Int = x * x

@Cold
fun report(x: Int): Int = x + 1

@Inline
fun heavy(x: Int): Int {
    var t = x
    for i in 0..5 {
        t = t * 31 + i
        if t > 1000000 { t = t - 999999 }
        t = t * 7 + i * 3
        if t > 2000000 { t = t - 1999999 }
    }
    return t
}

fun main() {
    print(square(3) + square(4))
    print(heavy(1) + heavy(2) + heavy(3) + heavy(4) + heavy(5))
    print(report(2))
}
",
    )
    .unwrap();
    let out = dovy(&dir, &["build", "--release", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report = std::fs::read_to_string(dir.join("release/hot.explain.txt")).unwrap();
    assert!(report.contains("did not inline `square` into `main`: it should never be inlined"), "{report}");
    assert!(report.contains("did not inline `report` into `main`: it should never be inlined"), "{report}");
    assert!(report.contains("inlined `heavy` into `main`"), "{report}");
    let run = Command::new(dir.join("release/hot")).output().expect("it runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}
