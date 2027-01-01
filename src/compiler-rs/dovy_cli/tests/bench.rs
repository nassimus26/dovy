// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The benchmark programs of `bench/` (chapter 27.9) give the results of
//! their references. Timing runs with `dovy bench-gate`, on the gate
//! machines; this test checks correctness only, with the small sizes.

use std::process::Command;

#[test]
fn benchmarks_give_the_reference_results() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: benchmarks build in release mode, which needs clang 15 or later");
        return;
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["bench-gate", "--quick", "--suite"])
        .arg(&root)
        .output()
        .expect("runs dovy");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("give the reference results"), "{stdout}");
}
