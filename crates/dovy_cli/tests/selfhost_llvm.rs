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

fn dovyc(dir: &Path) -> PathBuf {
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
