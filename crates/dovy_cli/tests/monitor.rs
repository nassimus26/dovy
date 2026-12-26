// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy monitor` and `dovy profile` (chapters 20.6 and 20.9) on a program
//! that runs: its figures, its fibers' stacks, and the three profilers,
//! which must find where the program spends its time, waits and allocates.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const PROGRAM: &str = r#"class Item(let name: String, let n: Int)

shared class Box() {
    var total = 0
    pub fun slow(n: Int) {
        var x = 0
        for i in 0..<100000 {
            x = (x * 31 + i + n) % 1000003
        }
        total += x
    }
    @ParksLocked
    pub fun rest() {
        sleep(2ms)
        total += 1
    }
}

fun hot(n: Int): Int {
    var x = n
    for i in 0..<3000000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun build(kept: List<Item>): List<Item> {
    var items = kept
    for i in 0..<2000 {
        items.add(Item("item number $i of the list", i))
    }
    return if items.count > 100000 { [] } else { items }
}

fun compete(box: Box, n: Int) {
    while true {
        box.slow(n)
        box.rest()
    }
}

fun main() {
    let box = Box()
    async { sleep(300s) }
    async { compete(box, 1) }
    async { compete(box, 2) }
    var s = 0
    var kept: List<Item> = []
    while s >= 0 {
        s = hot(s % 7)
        kept = build(kept)
    }
}
"#;

fn dovy() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.current_dir(env!("CARGO_TARGET_TMPDIR"));
    c
}

fn build(source: &Path, name: &str) -> PathBuf {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let built = dovy().arg("build").arg(source).arg("-o").arg(&out).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    out
}

/// A program of the test, ended with it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(program: &Path, diagnostics: &str) -> Running {
    let child = Command::new(program)
        .env("DOVY_THREADS", "3")
        .env("DOVY_DIAGNOSTICS", diagnostics)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    Running(child)
}

#[test]
fn a_running_program_is_watched_and_profiled() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let source = tmp.join("watched.dovy");
    std::fs::write(&source, PROGRAM).unwrap();
    let program = build(&source, "watched");
    let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/monitor"), "dovy-monitor");
    let run = |args: &[&str]| {
        let out = dovy().args(args).env("DOVY_MONITOR", &tool).output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr))
    };
    let ok = |args: &[&str], wanted: &[&str]| {
        let (done, text) = run(args);
        assert!(done, "{args:?}: {text}");
        for w in wanted {
            assert!(text.contains(w), "{args:?} does not say `{w}`: {text}");
        }
        text
    };

    let watched = start(&program, "on");
    let pid = watched.0.id().to_string();
    ok(&["monitor"], &[&pid, "watched"]);
    ok(&["monitor", &pid, "--once"], &["Processor", "3 live", "3 carriers"]);
    ok(&["monitor", &pid, "--stacks"], &["main (", "(sleeping)", "watched.dovy:"]);
    let recording = tmp.join("watched.dovyrec");
    let recording = recording.to_str().unwrap();
    let text = ok(&["profile", "cpu", &pid, "--for", "1s", "-o", recording], &["hot", "Box.slow", "samples"]);
    let first: Vec<&str> = text.lines().filter(|l| l.contains('%')).take(2).collect();
    assert!(first.iter().any(|l| l.ends_with(" hot")), "`hot` is not among the first two: {text}");
    assert!(first.iter().any(|l| l.ends_with(" Box.slow")), "`Box.slow` is not among the first two: {text}");
    ok(&["profile", "show", recording], &["hot"]);
    let folded = tmp.join("watched.folded");
    ok(&["profile", "export", recording, "--format", "folded", "-o", folded.to_str().unwrap()], &[]);
    assert!(std::fs::read_to_string(folded).unwrap().contains("main;hot "));
    let page = tmp.join("watched.html");
    let page = page.to_str().unwrap();
    ok(&["profile", "locks", &pid, "--for", "1s", "-o", page], &["lock: Box.", "lock held by", "Box.rest ("]);
    let wall = tmp.join("wall.dovyrec");
    let wall = wall.to_str().unwrap();
    ok(&["profile", "wall", &pid, "--for", "1s", "-o", wall], &["(sleeping)", "hot"]);
    ok(&["profile", "show", wall], &["(sleeping)"]);
    // Every allocation: on a busy machine the few samples of a second may
    // all fall on the texts.
    ok(&["profile", "memory", &pid, "--for", "1s", "--all", "-o", page], &["build (", "Item"]);
    assert!(std::fs::read_to_string(page).unwrap().contains("build"));
    let memory = tmp.join("watched.dovyrec");
    let memory = memory.to_str().unwrap();
    ok(&["profile", "show", memory], &["still live, by type", "Item"]);
    ok(&["profile", "diff", memory, memory], &["change", "Item"]);
    assert!(!run(&["profile", "diff", memory, wall]).0, "a memory recording was compared with another kind");
    ok(&["monitor", &pid, "--once"], &["Processor"]);
    // What the flight recorder kept since the start.
    let flight = tmp.join("flight.dovyrec");
    let flight = flight.to_str().unwrap();
    ok(&["profile", "dump", &pid, "-o", flight], &["live memory", "hot", "lock: Box."]);
    ok(&["profile", "show", flight], &["samples", "hot"]);
    drop(watched);

    // One that refuses goes on, and a process that is none is told apart.
    let mut closed = start(&program, "off");
    let pid = closed.0.id().to_string();
    let (done, text) = run(&["monitor", &pid, "--once"]);
    assert!(!done && text.contains("does not answer"), "{text}");
    assert!(closed.0.try_wait().unwrap().is_none(), "attaching ended the program");
}
