// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conformance suite in `tests/conformance`: see its README.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance")
}

fn dovy(dir: &Path, args: &[&str]) -> Output {
    dovy_with_input(dir, args, None, None)
}

/// Run `dovy`, with `input` as its standard input when given, and the
/// program on `threads` carriers when given.
fn dovy_with_input(dir: &Path, args: &[&str], input: Option<Vec<u8>>, threads: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dovy"));
    if let Some(n) = threads {
        command.env("DOVY_THREADS", n);
    }
    let mut child = command
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("dovy runs");
    if let Some(bytes) = input {
        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || stdin.write_all(&bytes));
    }
    child.wait_with_output().expect("dovy runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn programs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .collect();
    out.sort();
    out
}

fn bless() -> bool {
    std::env::var_os("DOVY_BLESS").is_some()
}

/// Compare with the expected file, or write it when blessing. Returns a
/// description of the difference.
fn expect(path: &Path, actual: &str) -> Option<String> {
    if bless() {
        std::fs::write(path, actual).unwrap();
        return None;
    }
    let expected = std::fs::read_to_string(path).map(|s| s.replace("\r\n", "\n")).unwrap_or_default();
    (expected != actual).then(|| format!("{}:\n--- expected\n{expected}--- actual\n{actual}", path.display()))
}

#[test]
fn programs_run_as_specified() {
    let dir = suite().join("run");
    let mut failures = Vec::new();
    for program in programs(&dir) {
        let name = program.file_name().unwrap().to_str().unwrap();
        let input = std::fs::read(program.with_extension("in")).ok();
        // `name.args`: the program's command line, one argument a line.
        let extra = std::fs::read_to_string(program.with_extension("args")).unwrap_or_default();
        let mut args = vec!["run", name];
        if !extra.is_empty() {
            args.push("--");
            args.extend(extra.lines());
        }
        let out = dovy_with_input(&dir, &args, input.clone(), None);
        let fail_file = program.with_extension("fail");
        // On a single carrier too: fibers that never park must still let
        // the others run, through preemption (chapter 11.1). In this loop,
        // since `dovy run` builds every program at the same place.
        if !bless() {
            let one = dovy_with_input(&dir, &args, input, Some("1"));
            if one.status.code() != out.status.code() || one.stdout != out.stdout {
                failures.push(format!(
                    "{name}: on one carrier, exited with {:?} and printed\n{}{}",
                    one.status.code(),
                    text(&one.stdout),
                    text(&one.stderr)
                ));
            }
        }
        let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
        // `name.status`: the exit status `main` gives, with what it wrote
        // on the standard error in `name.stderr`.
        if let Ok(status) = std::fs::read_to_string(program.with_extension("status")) {
            let want: i32 = status.trim().parse().expect("a `.status` file holds a number");
            if out.status.code() != Some(want) {
                failures.push(format!("{name}: expected status {want}, got {:?}\n{stderr}", out.status.code()));
                continue;
            }
            failures.extend(expect(&program.with_extension("stderr"), &stderr));
            failures.extend(expect(&program.with_extension("out"), &stdout));
            continue;
        }
        if fail_file.exists() || (bless() && out.status.code() == Some(70)) {
            if out.status.code() != Some(70) {
                failures.push(format!("{name}: expected a failure (status 70), got {:?}\n{stderr}", out.status.code()));
                continue;
            }
            failures.extend(expect(&fail_file, &stderr));
        } else if !out.status.success() {
            failures.push(format!("{name}: failed with {:?}\n{stderr}", out.status.code()));
            continue;
        }
        failures.extend(expect(&program.with_extension("out"), &stdout));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn errors_are_reported_as_specified() {
    let dir = suite().join("errors");
    let mut failures = Vec::new();
    for program in programs(&dir) {
        let name = program.file_name().unwrap().to_str().unwrap();
        let out = dovy(&dir, &["check", name]);
        if out.status.success() {
            failures.push(format!("{name}: compiled, but must not"));
            continue;
        }
        failures.extend(expect(&program.with_extension("err"), &text(&out.stderr)));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
