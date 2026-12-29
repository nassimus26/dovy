// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A WebAssembly component written in Dovy, run by a program written in
//! Dovy (`packages/wasm`, chapter 23.5): what it is granted works, and
//! nothing else is reached. The program is built by both compilers.
//!
//! The test runs when this `dovy` carries the runtime for WASI, `wasm-ld`
//! is installed and Wasmtime's library can be downloaded;
//! `DOVY_WEB_REQUIRED`, as in CI, makes it fail instead of being skipped.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod paths;

fn root() -> PathBuf {
    paths::real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn dovy(args: &[&str], out: &Path, source: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .args(args)
        .arg("-o")
        .arg(out)
        .arg(source)
        .current_dir(root().join("tests/wasm_host"))
        .env("NO_COLOR", "1")
        .env("DOVY_VERIFY_MIR", "0")
        .output()
        .expect("dovy runs")
}

#[test]
fn a_program_runs_components_with_what_it_grants() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm-host");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("rt")).unwrap();
    let project = root().join("tests/wasm_host");
    let exe = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let skipped = |why: &str| {
        assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "{why}");
        eprintln!("skipped: {why}");
    };
    let guest = dir.join("guest.wasm");
    let o = dovy(&["--target", "wasm32-wasi"], &guest, Path::new("guest.dovy"));
    let e = text(&o.stderr);
    if !o.status.success() && (e.contains("carries the runtime for") || e.contains("needs LLVM's")) {
        return skipped(&e);
    }
    assert!(o.status.success(), "{e}");
    let o = dovy(&[], &exe("by-dovy"), &project);
    let e = text(&o.stderr);
    if !o.status.success() && e.contains("cannot download") {
        return skipped(&e);
    }
    assert!(o.status.success(), "{e}");
    let want = std::fs::read_to_string(project.join("host.out")).unwrap().replace("\r\n", "\n");
    let check = |name: &str| {
        let o = Command::new(exe(name)).arg(&guest).arg(dir.join(format!("{name}-files"))).output().expect("it runs");
        assert_eq!(text(&o.stdout), want, "{name}: {}", text(&o.stderr));
        assert!(o.status.success(), "{name}: {}", text(&o.stderr));
    };
    check("by-dovy");

    // `dovyc`, with the runtime that `dovy` leaves beside a program.
    if cfg!(windows) {
        return;
    }
    std::fs::write(dir.join("rt/hello.dovy"), "import crypto\n\nfun main() {\n    print(crypto.random(1).count)\n}\n")
        .unwrap();
    let o = dovy(&[], &dir.join("rt/hello"), &dir.join("rt/hello.dovy"));
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = dovy(&[], &exe("dovyc"), &root().join("compiler"));
    assert!(o.status.success(), "the compiler written in Dovy does not build:\n{}", text(&o.stderr));
    let o = Command::new(exe("dovyc"))
        .args(["build", ".", "-o"])
        .arg(exe("by-dovyc"))
        .arg("--std")
        .arg(root().join("std"))
        .arg("--prelude")
        .arg(root().join("crates/dovy_hir/src"))
        .arg("--runtime")
        .arg(dir.join("rt/.dovy-build"))
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovyc runs");
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    check("by-dovyc");
}
