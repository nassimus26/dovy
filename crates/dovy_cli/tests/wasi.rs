// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for `wasm32-wasi` (chapter 23.5): programs of the conformance
//! suite run by Node's WASI and compared with their recorded output, leaks
//! included, and what the host gives a program: arguments, the
//! environment, the standard input and files.
//!
//! The target is tested when this `dovy` carries its runtime
//! (`DOVY_RUNTIME_TARGETS=wasm32-wasip2`) and `wasm-ld` and Node 22 or
//! later are installed; otherwise the test says what it skipped, or fails
//! when `DOVY_WEB_REQUIRED` is set, as in CI.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn build(source: &Path, out: &Path, more: &[&str]) -> Result<(), String> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.args(["build", "--target", "wasm32-wasi"]).args(more).arg("-o").arg(out).arg(source);
    let o = c.env("NO_COLOR", "1").output().expect("dovy runs");
    if o.status.success() { Ok(()) } else { Err(text(&o.stderr)) }
}

fn skipped(why: &str) {
    assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "DOVY_WEB_REQUIRED is set, but: {why}");
    eprintln!("skipped: {why}");
}

/// Whether the target can be built and run here; says why not.
fn ready(dir: &Path) -> bool {
    std::fs::create_dir_all(dir).unwrap();
    let hello = dir.join("hello.dovy");
    std::fs::write(&hello, "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    if let Err(why) = build(&hello, &dir.join("hello.wasm"), &[]) {
        assert!(why.contains("carries the runtime for") || why.contains("needs LLVM's"), "{why}");
        skipped(&why);
        return false;
    }
    let node = Command::new("node").args(["-p", "process.versions.node.split('.')[0]"]).output();
    let version: u32 = node.ok().and_then(|o| text(&o.stdout).trim().parse().ok()).unwrap_or(0);
    if version < 22 {
        skipped("Node 22 or later is not installed");
        return false;
    }
    true
}

/// Run `program` in `dir` with `input` on its standard input.
fn run(dir: &Path, program: &Path, args: &[&str], input: Option<&Path>) -> Output {
    let mut c = Command::new("node");
    c.arg("--no-warnings").arg(root().join("tests/web/wasi.mjs")).arg(program).args(args).current_dir(dir);
    c.env("DOVY_CHECK_LEAKS", "1").env("GREETING", "salut").env("TMPDIR", "/tmp");
    c.stdin(input.map_or(Stdio::null(), |p| std::fs::File::open(p).unwrap().into()));
    c.output().expect("node runs")
}

/// Programs of `tests/conformance/run`, one for each part of the runtime.
const PROGRAMS: [&str; 28] = [
    "strings",
    "string_api",
    "sort_strings",
    "maps",
    "floats",
    "traits",
    "generics",
    "classes",
    "cycles",
    "close_failure",
    "cast_failure",
    "stack_trace",
    "json",
    "regex",
    "sort_radix",
    // What waits, on the one stack.
    "fibers",
    "cancellation",
    "task_failure",
    "unawaited_failure",
    "deadlock",
    "read_line",
    // Files.
    "fs_files",
    "fs_open_files",
    "fs_walk",
    "fs_remove_all",
    "fs_rename_open",
    "fs_modified",
    "fs_stdin",
];

/// C code: its functions and what it calls back, structs by value and in
/// memory, inline functions, and C's library, which wasi-libc gives.
const C: [&str; 12] = [
    "c_import",
    "c_calls",
    "c_writes",
    "c_fn_fields",
    "c_inline",
    "c_narrow",
    "c_enums",
    "c_structs",
    "c_pointers",
    "c_variadic",
    "c_callbacks",
    "c_callback_lock",
];

#[test]
fn conformance_programs_run_under_wasi() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasi");
    if ready(&dir) {
        check(&dir, &PROGRAMS);
    }
}

#[test]
fn c_code_runs_under_wasi() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasi-c");
    if !ready(&dir) {
        return;
    }
    let suite = root().join("tests/conformance/run");
    match build(&suite.join("c_inline.dovy"), &dir.join("c_inline.wasm"), &[]) {
        Err(e) if e.contains("needs wasi-libc") => return skipped(&e),
        _ => {}
    }
    // What `c_import` reads.
    std::fs::copy(suite.join("c_import.h"), dir.join("c_import.h")).unwrap();
    check(&dir, &C);
}

/// Programs of the conformance suite, built into `dir`, print what is
/// recorded.
fn check(dir: &Path, programs: &[&str]) {
    let suite = root().join("tests/conformance/run");
    let mut wrong = Vec::new();
    for name in programs {
        let out = dir.join(format!("{name}.wasm"));
        if let Err(e) = build(&suite.join(format!("{name}.dovy")), &out, &[]) {
            wrong.push(format!("{name}: {e}"));
            continue;
        }
        let status = std::fs::read_to_string(suite.join(format!("{name}.status"))).ok();
        let status: i32 = status.map_or(0, |s| s.trim().parse().unwrap());
        let want = std::fs::read_to_string(suite.join(format!("{name}.out"))).unwrap();
        let input = suite.join(format!("{name}.in"));
        let o = run(dir, &out, &[], input.is_file().then_some(&input));
        let got = text(&o.stdout);
        let failed = suite.join(format!("{name}.fail")).exists();
        if failed {
            // The message and the trace.
            let want = std::fs::read_to_string(suite.join(format!("{name}.fail"))).unwrap();
            let err = text(&o.stderr).replace(&format!("{}/", suite.display()), "");
            if !err.starts_with(&want) {
                wrong.push(format!("{name}: not the trace\n{want}but\n{err}"));
            }
        }
        if got != want || (!failed && o.status.code() != Some(status)) {
            wrong.push(format!("{name}: {:?}\n{got}{}", o.status.code(), text(&o.stderr)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

#[test]
fn a_program_gets_what_its_host_gives() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasi-host");
    if !ready(&dir) {
        return;
    }
    let out = dir.join("host.wasm");
    build(&root().join("tests/web/wasi_host.dovy"), &out, &["--release"]).unwrap();
    let input = dir.join("input.txt");
    std::fs::write(&input, "one\r\ntwo\n").unwrap();
    let o = run(&dir, &out, &["first", "Zoé"], Some(&input));
    let want = std::fs::read_to_string(root().join("tests/web/wasi_host.out")).unwrap();
    assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
    assert_eq!(o.status.code(), Some(3), "{}", text(&o.stderr));
}

/// Two tasks that take turns need what WASI does not have; the wait says so.
#[test]
fn a_wait_wasi_cannot_make_says_so() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasi-turns");
    if !ready(&dir) {
        return;
    }
    let source = dir.join("turns.dovy");
    let program = "fun main() {\n    let c = Channel<Int>()\n    let t = async {\n        for i in 1..3 {\n            c.send(i)\n        }\n    }\n    \
                   print(\"${c.receive()}\")\n    print(\"${c.receive()}\")\n    await t\n}\n";
    std::fs::write(&source, program).unwrap();
    let out = dir.join("turns.wasm");
    build(&source, &out, &[]).unwrap();
    let o = run(&dir, &out, &[], None);
    assert_eq!(o.status.code(), Some(70), "{}", text(&o.stdout));
    assert!(text(&o.stderr).contains("tasks that take turns waiting for each other"), "{}", text(&o.stderr));
}
