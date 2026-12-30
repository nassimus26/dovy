// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Rust crates in programs for WebAssembly (chapters 15.4 and 23.5): the
//! project of `rustkit/`, with one of everything the bridge binds, built by
//! `dovy` and by the compiler written in Dovy, and run by Node as a page's
//! program and under WASI. What Rust's own library does not have there (its
//! threads; in a page its files) is left out or fails as it says. Cargo
//! starts with an empty home, as on a new machine: the crates of Rust's own
//! library are fetched by the first build, and later ones need no network.
//!
//! The test runs when this `dovy` carries the two runtimes and `wasm-ld`,
//! Cargo and Node 25 or later are installed; `DOVY_WEB_REQUIRED`, as in CI,
//! makes it fail instead of being skipped.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Whether what the test needs is here; says why not, which is a failure
/// where everything is installed (`DOVY_WEB_REQUIRED`).
fn ready(o: &Output) -> bool {
    let asked = |program: &str, args: &[&str]| {
        let o = Command::new(program).args(args).output();
        o.ok().filter(|o| o.status.success()).map(|o| text(&o.stdout).trim().to_string())
    };
    let node: u32 = asked("node", &["-p", "process.versions.node.split('.')[0]"]).map_or(0, |v| v.parse().unwrap_or(0));
    let built = text(&o.stderr);
    let why = if built.contains("carries the runtime for") || built.contains("needs LLVM's") {
        built
    } else if asked("cargo", &["--version"]).is_none() {
        "Cargo is not installed".into()
    } else if node < 25 {
        "Node 25 or later is not installed".into()
    } else {
        assert!(o.status.success(), "{built}");
        return true;
    };
    assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "DOVY_WEB_REQUIRED is set, but: {why}");
    eprintln!("skipped: {why}");
    false
}

fn project(dir: &Path) {
    let bus = include_str!("rustkit/app/bus.dovy");
    // The one that asks Rust for threads.
    let apart = "print(bus.emit_apart(3))";
    assert!(bus.contains(apart));
    for (name, text) in [
        (
            "dovy.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\nkit = { path = \"kit\" }\n\n[rust-instances]\nkit = [\"largest<i64>\", \"Floats = Stack<f64>\"]\n",
        ),
        ("kit/Cargo.toml", "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ("kit/src/lib.rs", include_str!("rustkit/kit.rs")),
        ("src/main.dovy", include_str!("rustkit/app/main.dovy")),
        ("src/more.dovy", include_str!("rustkit/app/more.dovy")),
        ("src/bus.dovy", &bus.replace(apart, "print(bus.emit(3))")),
        ("src/wide.dovy", include_str!("rustkit/app/wide.dovy")),
    ] {
        let to = dir.join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, text).unwrap();
    }
}

#[test]
fn programs_for_webassembly_use_rust_crates() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rust-wasm");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let hello = dir.join("hello.dovy");
    std::fs::write(&hello, "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    let dovy =
        |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).env("NO_COLOR", "1").output().unwrap();
    // Each target's runtime, where the build of `dovy` leaves it.
    for target in ["wasm32-web", "wasm32-wasi"] {
        let out = dir.join("hello.wasm");
        if !ready(&dovy(&["build", "--target", target, "-o", out.to_str().unwrap(), hello.to_str().unwrap()])) {
            return;
        }
    }
    let dovyc = dir.join("dovyc.exe");
    let o = dovy(&["build", "-o", dovyc.to_str().unwrap(), root().join("compiler").to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));

    let cargo_home = dir.join("cargo-home");
    let build = |side: &str, target: &str, out: &Path, more: &[&str]| {
        let mut c = Command::new(if side == "dovy" { Path::new(env!("CARGO_BIN_EXE_dovy")) } else { &dovyc });
        c.args(["build", ".", "--target", target, "-o"]).arg(out).args(more).current_dir(dir.join(side));
        c.env("NO_COLOR", "1").env("CARGO_HOME", &cargo_home);
        if side == "dovyc" {
            c.env("DOVY_STD", root().join("std"))
                .env("DOVY_PRELUDE", root().join("crates/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", dir.join(".dovy-build").join(target));
        }
        c
    };
    // Without a network, the first build says what it needs one for.
    for side in ["dovy", "dovyc"] {
        project(&dir.join(side));
        let out = dir.join("none.wasm");
        let o = build(side, "wasm32-web", &out, &["--offline"]).output().unwrap();
        let e = text(&o.stderr);
        assert!(
            !o.status.success() && e.contains("are not on this machine, and --offline does not fetch"),
            "{side}: {e}"
        );
        let mut c = build(side, "wasm32-web", &out, &[]);
        c.env("CARGO_HTTP_PROXY", "http://127.0.0.1:9").env("CARGO_NET_RETRY", "0");
        let o = c.output().unwrap();
        let e = text(&o.stderr);
        assert!(!o.status.success() && e.contains("which needs the network the first time"), "{side}: {e}");
    }

    let expected = include_str!("rustkit/expected.txt");
    for (side, target, more) in
        [("dovy", "wasm32-web", None), ("dovy", "wasm32-wasi", None), ("dovyc", "wasm32-web", Some("--offline"))]
    {
        let what = format!("{side} for {target}");
        let out = dir.join(format!("{side}-{target}.wasm"));
        let o = build(side, target, &out, more.as_slice()).output().unwrap();
        assert!(o.status.success(), "{what}: {}", text(&o.stderr));
        let web = target == "wasm32-web";
        let mut c = Command::new("node");
        if web {
            c.arg(root().join("tests/web/run.mjs")).arg(out.with_extension("js"));
        } else {
            c.arg("--no-warnings").arg(root().join("tests/web/wasi.mjs")).arg(&out);
        }
        let ran = c.output().unwrap();
        // A page has no files.
        let expected = if web {
            expected.replace("<t>\ntrue\n", "<t>\nfalse\n").replace("Error NotFound", "Error Unsupported")
        } else {
            expected.to_string()
        };
        assert_eq!(text(&ran.stdout), expected, "{what}: {}", text(&ran.stderr));
        assert!(ran.status.success(), "{what}: {}", text(&ran.stderr));
    }
}
