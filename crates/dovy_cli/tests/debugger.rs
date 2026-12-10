// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy dap` drives a real debugger over the Debug Adapter Protocol: it
//! stops on a line, shows the call stack with Dovy names, and shows
//! variables as Dovy values (chapter 20). Skipped, with a note, on machines
//! without `lldb-dap`.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

const PROGRAM: &str = r#"value Point(x: Int, y: Int)

fun add(a: Int, b: Int): Int {
    let sum = a + b
    return sum
}

fun main() {
    let name = "Dovy"
    var total = 0
    let p = Point(3, 4)
    for i in 1..3 {
        total = add(total, i)
    }
    print("$name $total ${p.x}")
}
"#;

struct Session {
    input: std::process::ChildStdin,
    messages: mpsc::Receiver<Value>,
    seq: i64,
}

impl Session {
    fn send(&mut self, command: &str, arguments: Value) -> i64 {
        self.seq += 1;
        let body = serde_json::to_vec(&json!({
            "seq": self.seq, "type": "request", "command": command, "arguments": arguments,
        }))
        .unwrap();
        write!(self.input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        self.input.write_all(&body).unwrap();
        self.input.flush().unwrap();
        self.seq
    }

    /// The next message that `matches`, skipping others.
    fn wait(&self, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
        loop {
            let m = self
                .messages
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("no {what} within 60 seconds"));
            if matches(&m) {
                return m;
            }
        }
    }

    fn request(&mut self, command: &str, arguments: Value) -> Value {
        let seq = self.send(command, arguments);
        let r = self.wait(command, |m| m["type"] == "response" && m["request_seq"] == seq);
        assert_eq!(r["success"], true, "{command} failed: {r}");
        r["body"].clone()
    }
}

/// What the debugger saw, for a failure on a machine at hand only in CI.
fn diagnose() -> String {
    // The adapter builds in a directory of its own process: the newest one.
    let runs = std::env::temp_dir().join("dovy-run");
    let run = std::fs::read_dir(&runs)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("prog").exists())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map_or(runs, |e| e.path());
    let exe = run.join("prog");
    let obj = run.join(".dovy-build").join("prog.o");
    let mut out = String::new();
    let commands: &[(&str, Vec<String>)] = &[
        ("nm", vec!["-pa".into(), exe.display().to_string()]),
        ("dsymutil", vec!["--dump-debug-map".into(), exe.display().to_string()]),
        ("dwarfdump", vec!["--debug-info".into(), obj.display().to_string()]),
        ("dwarfdump", vec!["--debug-line".into(), obj.display().to_string()]),
        ("otool", vec!["-l".into(), obj.display().to_string()]),
    ];
    for (cmd, args) in commands {
        if let Ok(o) = Command::new(cmd).args(args).output() {
            out += &format!(
                "$ {cmd} {}\n{}{}\n",
                args.join(" "),
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
        }
    }
    out
}

/// Ends the adapter and the debugged program however the test ends.
struct Kill(std::process::Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `dovy dap` started in `dir` and initialized, or None when this
/// machine has no `lldb-dap`.
fn start(dir: &std::path::Path) -> Option<(Session, Kill)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("dap")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let child = Kill(child);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let line = line.trim();
                if line.is_empty() {
                    break;
                }
                if let Some(v) = line.strip_prefix("Content-Length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
            if tx.send(serde_json::from_slice(&body).unwrap()).is_err() {
                return;
            }
        }
    });
    let mut s = Session { input: stdin, messages: rx, seq: 0 };

    s.send(
        "initialize",
        json!({
            "clientID": "dovy-test",
            "adapterID": "dovy",
            "pathFormat": "path",
            "linesStartAt1": true,
            "columnsStartAt1": true,
        }),
    );
    let first = s.messages.recv_timeout(Duration::from_secs(60));
    let Ok(first) = first else {
        drop(child);
        let mut err = String::new();
        BufReader::new(stderr).read_to_string(&mut err).unwrap();
        assert!(err.contains("lldb-dap was not found"), "dovy dap stopped: {err}");
        eprintln!("skipped: lldb-dap is not installed");
        return None;
    };
    assert_eq!(first["success"], true, "{first}");
    Some((s, child))
}

#[test]
#[cfg_attr(windows, ignore = "the session is driven through lldb-dap, which reads DWARF; Windows builds write PDB")]
fn stops_on_a_line_and_shows_dovy_values() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("prog.dovy");
    std::fs::write(&source, PROGRAM).unwrap();

    let Some((mut s, child)) = start(dir.path()) else { return };

    s.send("launch", json!({ "program": source.display().to_string(), "cwd": dir.path().display().to_string() }));
    s.wait("initialized", |m| m["event"] == "initialized");
    let bps = s.request(
        "setBreakpoints",
        json!({ "source": { "path": source.display().to_string() }, "breakpoints": [{ "line": 5 }] }),
    );
    assert_eq!(bps["breakpoints"][0]["verified"], true, "{bps}\n{}", diagnose());
    s.request("configurationDone", json!({}));
    let stopped = s.wait("stopped", |m| m["event"] == "stopped");
    let thread = stopped["body"]["threadId"].clone();

    let stack = s.request("stackTrace", json!({ "threadId": thread }));
    let frames = stack["stackFrames"].as_array().unwrap();
    assert_eq!(frames[0]["name"], "add", "{stack}");
    assert_eq!(frames[0]["line"], 5, "{stack}");
    assert_eq!(frames[1]["name"], "main", "{stack}");
    assert_eq!(frames[1]["line"], 13, "{stack}");

    let locals = |s: &mut Session, frame: &Value| -> Vec<(String, String)> {
        let scopes = s.request("scopes", json!({ "frameId": frame["id"] }));
        let reference = scopes["scopes"][0]["variablesReference"].clone();
        let vars = s.request("variables", json!({ "variablesReference": reference }));
        vars["variables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| (v["name"].as_str().unwrap().to_string(), v["value"].as_str().unwrap().to_string()))
            .collect()
    };
    let add = locals(&mut s, &frames[0]);
    assert!(add.contains(&("sum".into(), "1".into())), "{add:?}");
    assert!(add.contains(&("b".into(), "1".into())), "{add:?}");
    let main = locals(&mut s, &frames[1]);
    assert!(main.contains(&("name".into(), "\"Dovy\"".into())), "{main:?}");
    assert!(main.contains(&("total".into(), "0".into())), "{main:?}");

    s.send("disconnect", json!({ "terminateDebuggee": true }));
    drop(s);
    drop(child);
}

/// Fibers parked in a channel show as threads, each with its Dovy stack
/// (chapter 20.3), beside the carriers lldb lists.
#[test]
#[cfg_attr(windows, ignore = "the session is driven through lldb-dap, which reads DWARF; Windows builds write PDB")]
fn parked_fibers_show_as_threads() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("fibers.dovy");
    std::fs::write(
        &source,
        "fun waitFor(jobs: Channel<Int>): Int {\n    let job = jobs.receive() ?? 0\n    return job\n}\n\nfun stopHere(n: Int): Int = n + 1\n\nfun main() {\n    let jobs = Channel<Int>(capacity = 2)\n    let a = async { waitFor(jobs) }\n    let b = async { waitFor(jobs) }\n    sleep(50ms)\n    print(stopHere(1))\n    jobs.send(1)\n    jobs.send(2)\n    print(await a + await b)\n}\n",
    )
    .unwrap();
    let Some((mut s, child)) = start(dir.path()) else { return };
    s.send("launch", json!({ "program": source.display().to_string(), "cwd": dir.path().display().to_string() }));
    s.wait("initialized", |m| m["event"] == "initialized");
    let bps = s.request(
        "setBreakpoints",
        json!({ "source": { "path": source.display().to_string() }, "breakpoints": [{ "line": 6 }] }),
    );
    assert_eq!(bps["breakpoints"][0]["verified"], true, "{bps}\n{}", diagnose());
    s.request("configurationDone", json!({}));
    s.wait("stopped", |m| m["event"] == "stopped");
    let threads = s.request("threads", json!({}));
    let fibers: Vec<&Value> = threads["threads"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"].as_str().is_some_and(|n| n.starts_with("fiber ")))
        .collect();
    assert_eq!(fibers.len(), 2, "{threads}");
    for fiber in fibers {
        let stack = s.request("stackTrace", json!({ "threadId": fiber["id"] }));
        let names: Vec<&str> =
            stack["stackFrames"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
        assert!(names.contains(&"waitFor"), "{stack}");
        let wait = stack["stackFrames"].as_array().unwrap().iter().find(|f| f["name"] == "waitFor").unwrap();
        assert_eq!(wait["line"], 2, "{stack}");
    }
    s.send("disconnect", json!({ "terminateDebuggee": true }));
    drop(s);
    drop(child);
}
