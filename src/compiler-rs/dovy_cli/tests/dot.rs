// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dotAccumulate` (chapter 27.5) built for the machine it runs on, where
//! it is one `vpdpbusd` or `sdot` if the processor has it. The conformance
//! suite builds the same program for the portable target; here it must
//! print the same lines with the machine's own instructions.

use std::path::Path;
use std::process::Command;

#[test]
fn the_machines_own_dot_product_gives_the_same_lanes() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    let source = std::fs::read_to_string(programs.join("simd_dot_exact.dovy")).unwrap();
    let expected = std::fs::read_to_string(programs.join("simd_dot_exact.out")).unwrap().replace("\r\n", "\n");
    let dir = std::env::temp_dir().join(format!("dovy-dot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), source).unwrap();
    let exe = dir.join(if cfg!(windows) { "t.exe" } else { "t" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release", "--cpu", "native", "t.dovy", "-o"])
        .arg(&exe)
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(&exe).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), expected);
    let _ = std::fs::remove_dir_all(&dir);
}
