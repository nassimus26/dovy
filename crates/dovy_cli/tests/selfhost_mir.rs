// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The MIR of the compiler written in Dovy (`compiler/src/mir/`, roadmap
//! Phase 3 step 3) is checked against this one. `dovy mir-text` writes a
//! lowered program as text with nothing left out; `dovyc mir` reads that
//! text into its own MIR and writes it back, and the two must be the same
//! byte for byte. Every pass ported to Dovy is then checked the same way:
//! this compiler writes the program before and after the pass, and the
//! one written in Dovy must turn the first text into the second.
//!
//! Lowering a program takes this compiler seconds in a test build, so one
//! conformance program in eight is taken, with every benchmark;
//! `DOVY_SELFHOST_ALL=1` takes them all.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build `compiler/` with this compiler and give the executable.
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

/// The programs whose MIR is compared.
fn programs() -> Vec<PathBuf> {
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut run: Vec<PathBuf> = std::fs::read_dir(root().join("tests/conformance/run"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .collect();
    run.sort();
    let mut out: Vec<PathBuf> = run.into_iter().enumerate().filter(|(i, _)| all || i % 8 == 0).map(|(_, p)| p).collect();
    let mut bench: Vec<PathBuf> = std::fs::read_dir(root().join("bench/general"))
        .unwrap()
        .flatten()
        .map(|e| e.path().join("main.dovy"))
        .filter(|p| p.is_file())
        .collect();
    bench.sort();
    out.extend(bench);
    out
}

#[test]
fn the_dovy_compiler_reads_and_writes_the_mir_of_the_rust_compiler() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let programs = programs();
    assert!(programs.len() > 40, "only {} programs found", programs.len());
    let text = dir.path().join("program.mir");
    let mut compared = 0;
    for program in &programs {
        let want = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("mir-text").arg(program).output().expect("runs dovy");
        if !want.status.success() {
            // A program this compiler rejects on this platform has no MIR.
            continue;
        }
        std::fs::write(&text, &want.stdout).unwrap();
        let got = Command::new(&exe).arg("mir").arg(&text).output().expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc mir failed on {}:\n{}",
            program.display(),
            String::from_utf8_lossy(&got.stderr)
        );
        if want.stdout != got.stdout {
            let want = String::from_utf8_lossy(&want.stdout);
            let got = String::from_utf8_lossy(&got.stdout);
            let line = want.lines().zip(got.lines()).position(|(a, b)| a != b);
            panic!(
                "{}: the MIR differs at line {:?}:\n  rust: {:?}\n  dovy: {:?}",
                program.display(),
                line.map(|n| n + 1),
                line.and_then(|n| want.lines().nth(n)),
                line.and_then(|n| got.lines().nth(n)),
            );
        }
        compared += 1;
    }
    assert!(compared > 40, "only {compared} programs compared");
}
