// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy build --size-report` and `size-budget` (chapter 23.7).

use std::path::Path;
use std::process::{Command, Output};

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

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-size-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn report_lists_parts_and_why_they_are_there() {
    let dir = scratch("report");
    std::fs::write(
        dir.join("app.dovy"),
        "fun total(xs: List<Int>): Int {\n    var t = 0\n    for x in xs {\n        t += x\n    }\n    return t\n}\n\nfun main() {\n    print(total([1, 2, 3]))\n}\n",
    )
    .unwrap();
    let out = dovy(&dir, &["build", "--size-report", "app.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(report.starts_with("Size of `app`: "), "{report}");
    assert!(report.contains("program `app`"), "{report}");
    assert!(report.contains("runtime: scheduler and fibers"), "{report}");
    assert!(report.contains("`main` calls `dovy_rt_print`") || report.contains("calls `dovy_rt_"), "{report}");
    assert!(report.contains("reached: `main` → `total`"), "{report}");
    // Symbols are named as the reader knows them.
    assert!(!report.contains("_DV3app"), "{report}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_release_build_over_its_budget_fails() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("budget");
    let out = dovy(&dir, &["new", "small"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let project = dir.join("small");
    let manifest = project.join("dovy.toml");
    let base = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, format!("{base}\n[profile.release]\nsize-budget = \"10 KB\"\n")).unwrap();
    let out = dovy(&project, &["build", "--release"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("over its size budget of 10240 bytes"), "{}", text(&out.stderr));
    std::fs::write(&manifest, format!("{base}\n[profile.release]\nsize-budget = \"4 MB\"\n")).unwrap();
    let out = dovy(&project, &["build", "--release"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runtime components nothing reaches are left out (chapter 23.7): a
/// program without fibers has no preemption polls, so none of the
/// scheduler's slow paths, and one without a type that can be part of a
/// cycle has no cycle collector. A program with such a type has it.
#[test]
fn unreached_runtime_components_are_left_out() {
    let dir = scratch("components");
    std::fs::write(dir.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    std::fs::write(
        dir.join("cyclic.dovy"),
        "class Node(pub value: Int) {\n    pub var next: Node? = null\n}\n\nfun main() {\n    let a = Node(1)\n    a.next = a\n    print(a.value)\n}\n",
    )
    .unwrap();
    let out = dovy(&dir, &["build", "--size-report", "hello.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(!report.contains("runtime: cycle collector"), "{report}");
    assert!(!report.contains("dovy_rt_preempt_poll"), "{report}");
    let out = dovy(&dir, &["build", "--size-report", "cyclic.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(report.contains("runtime: cycle collector"), "{report}");
    assert!(report.contains("`main` calls `dovy_rt_use_cycles`"), "{report}");
    // The cycle is still collected at the end.
    let out = Command::new(dir.join("cyclic")).env("DOVY_CHECK_LEAKS", "1").output().expect("runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}
