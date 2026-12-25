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

/// A class with a method that an annotation generates with `quote`: the
/// quote's method is on lines 5 to 9, its statements on 6, 7 and 8, and the
/// annotation's use on line 15.
const QUOTED: &str = r#"annotation Describe(prefix: String = "a") on Type {
    comptime fun apply(target: TypeDecl) {
        let names = target.fields.map { f -> f.name }
        target.addMethod(quote {
            fun describe(): String {
                let head = "$prefix ${target.name}"
                let tail = "${names.join(", ")}"
                return head + " with " + tail
            }
        })
    }
}

@Data
@Describe
class Customer(id: Int, var name: String)

fun main() {
    let a = Customer(1, "Ada")
    print(a.describe())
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

/// A method an annotation generates with `quote` (13.9) is stepped through
/// on the lines of the quote, as code written by hand: a breakpoint on a
/// line of the quote stops in the generated method, its locals show, and
/// stepping takes each statement in turn, then goes back to the caller.
#[test]
#[cfg_attr(windows, ignore = "the session is driven through lldb-dap, which reads DWARF; Windows builds write PDB")]
fn steps_through_the_lines_of_a_quote() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("prog.dovy");
    std::fs::write(&source, QUOTED).unwrap();

    let Some((mut s, child)) = start(dir.path()) else { return };

    s.send("launch", json!({ "program": source.display().to_string(), "cwd": dir.path().display().to_string() }));
    s.wait("initialized", |m| m["event"] == "initialized");
    // `let tail`, the second statement of the quote.
    let bps = s.request(
        "setBreakpoints",
        json!({ "source": { "path": source.display().to_string() }, "breakpoints": [{ "line": 7 }] }),
    );
    assert_eq!(bps["breakpoints"][0]["verified"], true, "{bps}\n{}", diagnose());
    s.request("configurationDone", json!({}));
    let stopped = s.wait("stopped", |m| m["event"] == "stopped");
    let thread = stopped["body"]["threadId"].clone();

    let top = |s: &mut Session| -> (String, i64) {
        let stack = s.request("stackTrace", json!({ "threadId": thread }));
        let frame = &stack["stackFrames"][0];
        (frame["name"].as_str().unwrap().to_string(), frame["line"].as_i64().unwrap())
    };
    let stack = s.request("stackTrace", json!({ "threadId": thread }));
    let frames = stack["stackFrames"].as_array().unwrap();
    assert_eq!(frames[0]["name"], "Customer.describe", "{stack}");
    assert_eq!(frames[0]["line"], 7, "{stack}");
    assert_eq!(frames[1]["name"], "main", "{stack}");
    assert_eq!(frames[1]["line"], 20, "{stack}");

    // `head`, set by the statement before.
    let scopes = s.request("scopes", json!({ "frameId": frames[0]["id"] }));
    let reference = scopes["scopes"][0]["variablesReference"].clone();
    let vars = s.request("variables", json!({ "variablesReference": reference }));
    let head = vars["variables"].as_array().unwrap().iter().find(|v| v["name"] == "head");
    assert_eq!(head.map(|v| v["value"].clone()), Some(json!("\"a Customer\"")), "{vars}");

    // Each statement of the quote in turn, then the caller.
    s.send("next", json!({ "threadId": thread }));
    s.wait("stopped", |m| m["event"] == "stopped");
    assert_eq!(top(&mut s), ("Customer.describe".to_string(), 8));
    s.send("next", json!({ "threadId": thread }));
    s.wait("stopped", |m| m["event"] == "stopped");
    assert_eq!(top(&mut s), ("main".to_string(), 20));

    s.send("disconnect", json!({ "terminateDebuggee": true }));
    drop(s);
    drop(child);
}

/// The line table says the same without a debugger: the code of the
/// generated method is at the lines of the quote, from its `fun` (5) through
/// its three statements to its closing brace (9), and nothing of it is
/// elsewhere but its entry, at the annotation's use (15).
#[test]
fn the_code_of_a_quote_is_at_its_lines() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("prog.dovy"), QUOTED).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .current_dir(dir.path())
        .env("DOVY_MIR_RAW", "1")
        .args(["mir-text", "prog.dovy"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    // `fn xNAME ...`, then `s UNWIND FILE LINE COLUMN ...` for each
    // statement; a name is written in hexadecimal.
    let name: String = "Customer.describe".bytes().map(|b| format!("{b:02x}")).collect();
    let mut lines = std::collections::BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "fn" => inside = words[1] == format!("x{name}"),
            "s" if inside => {
                assert_eq!(words[2], "0", "a statement of the method is in another file: {line}");
                lines.insert(words[3].parse::<u32>().unwrap());
            }
            _ => {}
        }
    }
    assert_eq!(lines.into_iter().collect::<Vec<_>>(), [5, 6, 7, 8, 9, 15], "{text}");
}

/// Fibers parked in a channel show as threads, each with its Dovy stack
/// (chapter 20.3): a `fiber N` thread, or the carrier's own thread when the
/// carrier, with nothing else to run, waits on the parked fiber's stack.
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
    let mut waiting = 0;
    for thread in threads["threads"].as_array().unwrap() {
        let stack = s.request("stackTrace", json!({ "threadId": thread["id"] }));
        let Some(wait) = stack["stackFrames"].as_array().unwrap().iter().find(|f| f["name"] == "waitFor") else {
            continue;
        };
        assert_eq!(wait["line"], 2, "{stack}");
        waiting += 1;
    }
    assert_eq!(waiting, 2, "{threads}");
    s.send("disconnect", json!({ "terminateDebuggee": true }));
    drop(s);
    drop(child);
}
