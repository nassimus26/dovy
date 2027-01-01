// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conformance suite's programs, run by the reference MIR interpreter
//! (chapter 21.8): each must print what its expected files say, exactly as
//! the compiled program does. A program using what the interpreter does
//! not model yet is skipped, and the skips are listed; the number it runs
//! may only grow. Programs with fibers run again under random schedules,
//! which must not change what they print.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many of the suite's programs the interpreter must run at least.
const AT_LEAST: usize = 78;
/// The random schedules each program with fibers runs under.
const SEEDS: u64 = 4;
/// Programs too long for the interpreter, with the reason; compiled, they
/// run in the conformance suite.
const TOO_LONG: [(&str, &str); 2] = [
    ("compress_limit.dovy", "unpacks 3 MB some fifteen times: over 30 minutes"),
    ("compress_long.dovy", "packs 150 kB at ten levels, five times over; compress_levels.dovy is the short one"),
];

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.replace("\r\n", "\n"))
}

enum Run {
    Ran,
    Skipped(String),
    Failed(String),
}

fn run(dir: &Path, program: &Path, seed: Option<u64>) -> Run {
    let name = program.file_name().unwrap().to_str().unwrap();
    if let Some((_, why)) = TOO_LONG.iter().find(|(n, _)| *n == name) {
        return Run::Skipped(format!("{name}: {why}"));
    }
    let input = std::fs::read(program.with_extension("in")).ok();
    let extra = std::fs::read_to_string(program.with_extension("args")).unwrap_or_default();
    let mut args = vec!["interpret", name];
    if !extra.is_empty() {
        args.push("--");
        args.extend(extra.lines());
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_dovy"));
    if let Some(s) = seed {
        command.env("DOVY_SCHEDULE_SEED", s.to_string());
    }
    let mut child = command
        .args(&args)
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
    let out = child.wait_with_output().expect("dovy runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    if let Some(what) =
        stderr.lines().find_map(|l| l.strip_prefix("error: interpreter: not supported by the interpreter yet: "))
    {
        return Run::Skipped(format!("{name}: {what}"));
    }
    let name = match seed {
        Some(s) => format!("{name} (schedule seed {s})"),
        None => name.to_string(),
    };
    let status = out.status.code();
    let (want, want_err) = if let Some(s) = read(&program.with_extension("status")) {
        (s.trim().parse().expect("a `.status` file holds a number"), read(&program.with_extension("stderr")))
    } else if let Some(fail) = read(&program.with_extension("fail")) {
        (70, Some(fail))
    } else {
        (0, None)
    };
    if status != Some(want) {
        return Run::Failed(format!("{name}: expected status {want}, got {status:?}\n{stderr}"));
    }
    if let Some(e) = want_err
        && e != stderr
    {
        return Run::Failed(format!("{name}: standard error\n--- expected\n{e}--- interpreter\n{stderr}"));
    }
    let expected = read(&program.with_extension("out")).unwrap_or_default();
    if expected != stdout {
        return Run::Failed(format!("{name}: output\n--- expected\n{expected}--- interpreter\n{stdout}"));
    }
    Run::Ran
}

#[test]
fn the_interpreter_runs_the_conformance_suite() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    let mut programs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .collect();
    programs.sort();
    // One program after another took close to two hours on the Windows
    // runners: there, several run at once. A developer's machine runs one.
    let at_once = if std::env::var_os("CI").is_some() { 3 } else { 1 };
    let next = AtomicUsize::new(0);
    let work = || {
        let (mut ran, mut skipped, mut failures) = (0, Vec::new(), Vec::new());
        while let Some(program) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
            match run(&dir, program, None) {
                Run::Ran => ran += 1,
                Run::Skipped(s) => {
                    skipped.push(s);
                    continue;
                }
                Run::Failed(f) => {
                    failures.push(f);
                    continue;
                }
            }
            let source = std::fs::read_to_string(program).unwrap_or_default();
            if !source.contains("async") {
                continue;
            }
            for seed in 1..=SEEDS {
                if let Run::Failed(f) = run(&dir, program, Some(seed)) {
                    failures.push(f);
                }
            }
        }
        (ran, skipped, failures)
    };
    let (mut ran, mut skipped, mut failures) = (0, Vec::new(), Vec::new());
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..at_once).map(|_| scope.spawn(work)).collect();
        for worker in workers {
            let (r, s, f) = worker.join().expect("a worker runs its programs");
            ran += r;
            skipped.extend(s);
            failures.extend(f);
        }
    });
    skipped.sort();
    failures.sort();
    eprintln!("ran {ran} of {}; not yet supported:\n  {}", programs.len(), skipped.join("\n  "));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(ran >= AT_LEAST, "the interpreter ran only {ran} programs, fewer than {AT_LEAST}");
}
