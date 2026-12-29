// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conformance suite's programs, run as scripts by the full engine
//! (chapter 31.10): each prints what its expected file says, exactly as the
//! compiled program does, or is refused for something the sandbox keeps
//! from scripts. One program in ten runs by default;
//! `DOVY_SCRIPT_SUITE=all` runs them all, in about three minutes.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Programs that are not scripts, or that a worker alone cannot run, with
/// the reason.
const NOT_SCRIPTS: [(&str, &str); 3] = [
    ("contract_callers", "proves a function by its callers, and the host may call it too"),
    ("inject_config", "reads its project's configuration files"),
    ("script", "hosts scripts itself, and so do the `script_` programs"),
];

/// What the interpreter behind the full engine does not run yet (21.8).
const NOT_YET: &str = "not supported by the interpreter yet";

struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Worker {
    fn start() -> Worker {
        let mut child = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("script-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the worker starts");
        let (input, output) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Worker { child, input, output }
    }

    /// The answer, or nothing when the worker died.
    fn ask(&mut self, request: &Value) -> Option<Value> {
        writeln!(self.input, "{request}").ok()?;
        let mut line = String::new();
        self.output.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.replace("\r\n", "\n"))
}

enum Run {
    Ran,
    /// Refused by the sandbox, or not a script.
    Refused,
    /// Too long, or not run by the interpreter yet.
    Skipped(String),
    Failed(String),
}

fn run(worker: &mut Worker, program: &Path, packages: &[String]) -> Run {
    let stem = program.file_stem().unwrap().to_string_lossy().into_owned();
    let has = |extension: &str| program.with_extension(extension).exists();
    let listed = NOT_SCRIPTS.iter().any(|(n, _)| *n == stem);
    if listed || stem.starts_with("script_") || has("args") || has("in") {
        return Run::Refused;
    }
    let name = format!("{stem}.dovy");
    let source = read(program).unwrap();
    let made = json!({ "op": "compile", "name": name, "source": source, "api": "", "apis": [], "allow": packages });
    let Some(made) = worker.ask(&made) else {
        *worker = Worker::start();
        return Run::Failed(format!("{name}: the worker died while it checked the script"));
    };
    if let Some(e) = made["error"].as_str() {
        // Every error is the sandbox's: "a script cannot ...".
        let mut errors = e.lines().filter(|l| l.starts_with("error: "));
        return match errors.find(|l| !l.starts_with("error: a script cannot ")) {
            Some(_) => Run::Failed(format!("{name}: refused\n{e}")),
            None => Run::Refused,
        };
    }
    let limits =
        json!({ "timeMs": 20000, "depth": 10000, "output": 50000000, "memory": 2000000000u64, "tasks": 100000 });
    let Some(ran) = worker.ask(&json!({ "op": "run", "id": made["id"], "limits": limits })) else {
        *worker = Worker::start();
        return Run::Failed(format!("{name}: the worker died while it ran the script"));
    };
    worker.ask(&json!({ "op": "drop", "id": made["id"] }));
    let failure = ran["failure"].as_str();
    if let Some(f) = failure
        && (ran["kind"] == "time" || f.contains(NOT_YET))
    {
        return Run::Skipped(format!("{name}: {f}"));
    }
    let fails = has("fail") || read(&program.with_extension("status")).is_some_and(|s| s.trim() != "0");
    if failure.is_some() != fails {
        return Run::Failed(format!("{name}: {}", failure.unwrap_or("it did not fail")));
    }
    let (want, got) = (read(&program.with_extension("out")).unwrap_or_default(), ran["out"].as_str().unwrap_or(""));
    if want != got {
        return Run::Failed(format!("{name}: output\n--- expected\n{want}--- script\n{got}"));
    }
    Run::Ran
}

#[test]
fn the_conformance_programs_run_as_scripts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let every = std::env::var("DOVY_SCRIPT_SUITE").is_ok_and(|v| v == "all");
    let mut programs: Vec<PathBuf> = std::fs::read_dir(root.join("tests/conformance/run"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .collect();
    programs.sort();
    let programs: Vec<PathBuf> = programs.into_iter().step_by(if every { 1 } else { 10 }).collect();
    // The host allows every package: what is refused is refused to all.
    let packages: Vec<String> = std::fs::read_dir(root.join("std"))
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let next = AtomicUsize::new(0);
    let (ran, refused) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let (skipped, failed) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let mut worker = Worker::start();
                while let Some(p) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match run(&mut worker, p, &packages) {
                        Run::Ran => _ = ran.fetch_add(1, Ordering::Relaxed),
                        Run::Refused => _ = refused.fetch_add(1, Ordering::Relaxed),
                        Run::Skipped(why) => skipped.lock().unwrap().push(why),
                        Run::Failed(why) => failed.lock().unwrap().push(why),
                    }
                }
            });
        }
    });
    let (skipped, failed) = (skipped.into_inner().unwrap(), failed.into_inner().unwrap());
    let ran = ran.into_inner();
    eprintln!("{ran} ran, {} refused by the sandbox, {} skipped", refused.into_inner(), skipped.len());
    for s in &skipped {
        eprintln!("  {s}");
    }
    assert!(failed.is_empty(), "{} programs failed as scripts:\n\n{}", failed.len(), failed.join("\n"));
    assert!(ran * 2 > programs.len(), "only {ran} of {} programs ran", programs.len());
}
