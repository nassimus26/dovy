// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Components of WASI 0.2 (chapter 23.5), of the programs in
//! `tests/web/component`, for the tests of both compilers: run by Wasmtime,
//! composed by `wasm-tools`, and asked over HTTP.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn has(tool: &str) -> bool {
    let there = Command::new(tool).arg("--version").output().is_ok_and(|o| o.status.success());
    assert!(
        there || std::env::var_os("DOVY_WEB_REQUIRED").is_none(),
        "DOVY_WEB_REQUIRED is set, but there is no {tool}"
    );
    if !there {
        eprintln!("skipped: {tool} is not installed");
    }
    there
}

fn wasmtime(dir: &Path, args: &[&str]) -> Output {
    Command::new("wasmtime").args(args).current_dir(dir).output().expect("wasmtime runs")
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let (path, name) = (e.path(), e.file_name());
        if !path.is_dir() {
            std::fs::copy(&path, to.join(name)).unwrap();
        } else if name != "target" {
            copy(&path, &to.join(name));
        }
    }
}

/// Whether the `dovy` that built the program `out` has the cryptography of
/// its target; it uses `crypto`.
pub fn carries_crypto(out: &Path, target: &str) -> bool {
    let at = out.with_file_name(".dovy-build").join(target).join("libdovy_runtime_crypto.a");
    let there = at.is_file();
    assert!(
        there || std::env::var_os("DOVY_WEB_REQUIRED").is_none(),
        "DOVY_WEB_REQUIRED is set, but there is no {at:?}"
    );
    if !there {
        eprintln!("skipped: this dovy has no cryptography for WebAssembly (no clang for it was there at its build)");
    }
    there
}

/// Run `out`, which prints the file `want`, by Wasmtime with sockets.
pub fn secured(out: &Path, want: &Path) {
    if !has("wasmtime") {
        return;
    }
    let args = ["run", "-S", "inherit-network", "--env", "DOVY_CHECK_LEAKS=1", out.to_str().unwrap()];
    let o = wasmtime(out.parent().unwrap(), &args);
    assert_eq!(text(&o.stdout), std::fs::read_to_string(want).unwrap(), "{out:?}: {}", text(&o.stderr));
    assert!(o.status.success(), "{out:?}: {}", text(&o.stderr));
}

/// Build each program into `dir` with `build`, which is given the source and
/// the file to write, and check what it does.
pub fn check(dir: &Path, build: &dyn Fn(&Path, &Path)) {
    if !has("wasmtime") || !has("wasm-tools") {
        return;
    }
    let from = root().join("tests/web/component");
    copy(&from, dir);
    std::fs::create_dir_all(dir.join("d")).unwrap();
    let made = |name: &str| {
        let project = dir.join(name);
        let source = if project.is_dir() { project } else { dir.join(format!("{name}.dovy")) };
        build(&source, &dir.join(format!("{name}.wasm")));
    };
    let want = |name: &str| std::fs::read_to_string(from.join(format!("{name}.out"))).unwrap();
    let leaks = "DOVY_CHECK_LEAKS=1";

    // What the host gives: clocks, random bytes, arguments, files.
    made("host");
    let o = wasmtime(dir, &["run", "--dir", "d", "--env", "A=b", "--env", leaks, "host.wasm", "one", "two"]);
    assert_eq!(text(&o.stdout), want("host"), "{}", text(&o.stderr));
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));

    // Sockets, with tasks that wait for them in turn.
    made("net");
    let o = wasmtime(dir, &["run", "-S", "inherit-network,allow-ip-name-lookup", "--env", leaks, "net.wasm"]);
    assert_eq!(text(&o.stdout), want("net"), "{}", text(&o.stderr));
    assert!(o.status.success(), "{}", text(&o.stderr));

    // Functions that are given, called by the host and by another program.
    made("calc");
    for (call, answer) in [("add(2, 3)", "5"), ("greet(\"you\", some(2))", "\"hello you 2\"")] {
        let o = wasmtime(dir, &["run", "--invoke", call, "calc.wasm"]);
        assert_eq!(text(&o.stdout).trim(), answer, "{call}: {}", text(&o.stderr));
    }
    made("use");
    let o = Command::new("wasm-tools")
        .args(["compose", "use.wasm", "-d", "calc.wasm", "-o", "whole.wasm"])
        .current_dir(dir)
        .output()
        .expect("wasm-tools runs");
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = wasmtime(dir, &["run", "--env", leaks, "whole.wasm"]);
    assert_eq!(text(&o.stdout), want("use"), "{}", text(&o.stderr));

    // A server's handler, called for each request.
    made("serve");
    let mut server = Command::new("wasmtime")
        .args(["serve", "-S", "cli", "--addr", "127.0.0.1:0"])
        .arg(dir.join("serve.wasm"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("wasmtime serves");
    let mut said = BufReader::new(server.stderr.take().unwrap());
    let mut line = String::new();
    said.read_line(&mut line).unwrap();
    let answers = line.split("http://").nth(1).map(|a| {
        let address = a.split('/').next().unwrap().trim();
        ["/one?x=1", "/missing"].map(|path| {
            let mut s = std::net::TcpStream::connect(address).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n").unwrap();
            let mut all = String::new();
            s.read_to_string(&mut all).unwrap();
            all
        })
    });
    server.kill().unwrap();
    server.wait().unwrap();
    let [one, missing] = answers.unwrap_or_else(|| panic!("wasmtime serve said: {line}"));
    assert!(one.starts_with("HTTP/1.1 200") && one.contains("/one?x=1 1 later"), "{one}");
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");
}
