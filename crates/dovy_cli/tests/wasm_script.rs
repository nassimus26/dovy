// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A script built as a WebAssembly component (`dovy build --script`,
//! chapter 31.8) and run by a program with the package `wasm`: it gives
//! what the same script gives from its source, within the same grants and
//! limits, and a component that pretends to be the script gets no more. The
//! program is built by both compilers.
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
        .arg("-o")
        .arg(out)
        .args(args)
        .arg(source)
        .current_dir(root().join("tests/wasm_script"))
        .env("NO_COLOR", "1")
        .env("DOVY_VERIFY_MIR", "0")
        .output()
        .expect("dovy runs")
}

/// `component` with the section of `script` that says what it is.
fn pretending(component: &[u8], script: &[u8]) -> Vec<u8> {
    let name = b"\x0bdovy-script";
    let at = script.windows(name.len()).rposition(|w| w == name).expect("the script has its section");
    let section = &script[at..];
    let mut out = component.to_vec();
    out.push(0);
    let mut n = section.len();
    while n > 127 {
        out.push((n & 127) as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
    out.extend_from_slice(section);
    out
}

#[test]
fn a_script_runs_as_a_component_as_it_does_from_source() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm-script");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("rt")).unwrap();
    let project = root().join("tests/wasm_script");
    let exe = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let skipped = |why: &str| {
        assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "{why}");
        eprintln!("skipped: {why}");
    };
    let script = dir.join("deals.wasm");
    let o = dovy(&["--target", "wasm32-wasi", "--script"], &script, Path::new("rules/deals.dovy"));
    let e = text(&o.stderr);
    if !o.status.success() && (e.contains("carries the runtime for") || e.contains("needs LLVM's")) {
        return skipped(&e);
    }
    assert!(o.status.success(), "{e}");
    let plain = dir.join("plain.wasm");
    let o = dovy(&["--release", "--target", "wasm32-wasi"], &plain, Path::new("hostile.dovy"));
    assert!(o.status.success(), "{}", text(&o.stderr));
    let hostile = dir.join("hostile.wasm");
    std::fs::write(&hostile, pretending(&std::fs::read(&plain).unwrap(), &std::fs::read(&script).unwrap())).unwrap();
    let o = dovy(&["--release"], &exe("by-dovy"), &project);
    let e = text(&o.stderr);
    if !o.status.success() && e.contains("cannot download") {
        return skipped(&e);
    }
    assert!(o.status.success(), "{e}");
    let want = std::fs::read_to_string(project.join("host.out")).unwrap().replace("\r\n", "\n");
    // Twice: the second time with the machine code that the first one kept.
    let check = |name: &str| {
        for _ in 0..2 {
            let o = Command::new(exe(name))
                .arg(&script)
                .arg(dir.join(format!("{name}-code")))
                .arg(&hostile)
                .current_dir(&project)
                .env("DOVY_SCRIPT_WORKER", env!("CARGO_BIN_EXE_dovy"))
                .output()
                .expect("it runs");
            assert_eq!(text(&o.stdout), want, "{name}: {}", text(&o.stderr));
            assert!(o.status.success(), "{name}: {}", text(&o.stderr));
        }
        assert_eq!(std::fs::read_dir(dir.join(format!("{name}-code"))).unwrap().count(), 2);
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
