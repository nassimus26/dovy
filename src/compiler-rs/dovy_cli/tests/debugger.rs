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

/// Lists, objects and a variable that has no value yet where it stops, on
/// line 8.
const SHAPES: &str = r#"class Line(name: String, price: f64, count: Int)

fun main() {
    let lines = [Line("tea", 4.5, 2), Line("bread", 3.25, 1)]
    let none: List<Int> = []
    var sum = 0.0
    for line in lines {
        sum += line.price * f64(line.count)
    }
    let after = sum + 1.0
    print("$after ${none.count}")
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

/// A list shows its length, an object its fields, and a variable nothing
/// before the line that declares it has run.
#[test]
#[cfg_attr(windows, ignore = "the session is driven through lldb-dap, which reads DWARF; Windows builds write PDB")]
fn shows_lists_and_objects_and_no_variable_too_early() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("prog.dovy");
    std::fs::write(&source, SHAPES).unwrap();
    let Some((mut s, child)) = start(dir.path()) else { return };

    s.send("launch", json!({ "program": source.display().to_string(), "cwd": dir.path().display().to_string() }));
    s.wait("initialized", |m| m["event"] == "initialized");
    let at = |lines: &[u32]| {
        let breakpoints: Vec<Value> = lines.iter().map(|l| json!({ "line": l })).collect();
        json!({ "source": { "path": source.display().to_string() }, "breakpoints": breakpoints })
    };
    s.request("setBreakpoints", at(&[8, 11]));
    s.request("configurationDone", json!({}));
    let mut stop = |s: &mut Session| -> Vec<(String, String)> {
        let stopped = s.wait("stopped", |m| m["event"] == "stopped");
        let stack = s.request("stackTrace", json!({ "threadId": stopped["body"]["threadId"] }));
        let scopes = s.request("scopes", json!({ "frameId": stack["stackFrames"][0]["id"] }));
        let vars = s.request("variables", json!({ "variablesReference": scopes["scopes"][0]["variablesReference"] }));
        let text = |v: &Value| v.as_str().unwrap().to_string();
        vars["variables"].as_array().unwrap().iter().map(|v| (text(&v["name"]), text(&v["value"]))).collect()
    };
    let value = |vars: &[(String, String)], name: &str| vars.iter().find(|v| v.0 == name).map(|v| v.1.clone());

    let first = stop(&mut s);
    assert_eq!(value(&first, "lines").as_deref(), Some("2 elements"), "{first:?}");
    assert_eq!(value(&first, "none").as_deref(), Some("0 elements"), "{first:?}");
    assert_eq!(value(&first, "sum").as_deref(), Some("0"), "{first:?}");
    let line = value(&first, "line").unwrap_or_default();
    assert!(line.ends_with("Line(name = \"tea\", price = 4.5, count = 2)"), "{first:?}");
    assert_eq!(value(&first, "after"), None, "{first:?}");

    s.request("setBreakpoints", at(&[11]));
    s.request("continue", json!({ "threadId": 1 }));
    let last = stop(&mut s);
    assert_eq!(value(&last, "after").as_deref(), Some("13.25"), "{last:?}");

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

/// A class with the members the compiler writes for `@Data` and
/// `@Builder` (4.8): no line of them is in this file.
const BUILT: &str = r#"@Data
@Builder
class Customer(pub var id: Int, pub var name: String)

fun main() {
    let made = Customer.builder().id(1).name("Grace").build()
    let a = made.ok() ?? Customer(0, "none")
    print(a)
}
"#;

/// A breakpoint on the line of `@Builder` stops in the code the compiler
/// wrote for it, shown in the generated file beside the build's output
/// (20.2): each statement of `build()` in turn, with its variables, then
/// back in the caller, in the program's own file.
#[test]
#[cfg_attr(windows, ignore = "the session is driven through lldb-dap, which reads DWARF; Windows builds write PDB")]
fn steps_through_the_code_of_a_builder() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("prog.dovy");
    std::fs::write(&source, BUILT).unwrap();

    let Some((mut s, child)) = start(dir.path()) else { return };

    s.send("launch", json!({ "program": source.display().to_string(), "cwd": dir.path().display().to_string() }));
    s.wait("initialized", |m| m["event"] == "initialized");
    let bps = s.request(
        "setBreakpoints",
        json!({ "source": { "path": source.display().to_string() }, "breakpoints": [{ "line": 2 }] }),
    );
    assert_eq!(bps["breakpoints"][0]["verified"], true, "{bps}\n{}", diagnose());
    s.request("configurationDone", json!({}));
    let stopped = s.wait("stopped", |m| m["event"] == "stopped");
    let thread = stopped["body"]["threadId"].clone();

    // The function on top, the file its line is in, and the line.
    let top = |s: &mut Session| -> (String, String, i64) {
        let stack = s.request("stackTrace", json!({ "threadId": thread }));
        let frame = &stack["stackFrames"][0];
        let file = frame["source"]["path"].as_str().unwrap_or("").rsplit(['/', '\\']).next().unwrap().to_string();
        (frame["name"].as_str().unwrap().to_string(), file, frame["line"].as_i64().unwrap())
    };
    // First `Customer.builder()`, called from line 6 of the program.
    let (name, file, _) = top(&mut s);
    assert_eq!((name.as_str(), file.as_str()), ("Customer.builder", "prog.generated.dovy"), "{}", diagnose());
    let stack = s.request("stackTrace", json!({ "threadId": thread }));
    assert_eq!(stack["stackFrames"][1]["name"], "main", "{stack}");
    assert_eq!(stack["stackFrames"][1]["line"], 6, "{stack}");

    // Each member of the builder stops in turn; `build()` is the last.
    let mut at = top(&mut s);
    for _ in 0..12 {
        if at.0 == "CustomerBuilder.build" {
            break;
        }
        s.send("continue", json!({ "threadId": thread }));
        s.wait("stopped", |m| m["event"] == "stopped");
        at = top(&mut s);
    }
    assert_eq!((at.0.as_str(), at.1.as_str()), ("CustomerBuilder.build", "prog.generated.dovy"));
    // Its statements, one line after the other, in the generated file.
    let first = at.2;
    s.send("next", json!({ "threadId": thread }));
    s.wait("stopped", |m| m["event"] == "stopped");
    let second = top(&mut s);
    assert_eq!((second.0.as_str(), second.1.as_str()), ("CustomerBuilder.build", "prog.generated.dovy"));
    assert_eq!(second.2, first + 1, "the next statement is on the next line");
    // The field read by the statement before.
    let stack = s.request("stackTrace", json!({ "threadId": thread }));
    let scopes = s.request("scopes", json!({ "frameId": stack["stackFrames"][0]["id"] }));
    let reference = scopes["scopes"][0]["variablesReference"].clone();
    let vars = s.request("variables", json!({ "variablesReference": reference }));
    assert!(vars["variables"].as_array().unwrap().iter().any(|v| v["name"] == "__v_id"), "{vars}");

    // Out of it: the caller, in the program's file.
    s.send("stepOut", json!({ "threadId": thread }));
    s.wait("stopped", |m| m["event"] == "stopped");
    let back = top(&mut s);
    assert_eq!((back.0.as_str(), back.1.as_str(), back.2), ("main", "prog.dovy", 6));

    s.send("disconnect", json!({ "terminateDebuggee": true }));
    drop(s);
    drop(child);
}

/// A build writes the generated file beside its output, with the code of
/// the builder. The MIR printed to be compared with the compiler written in
/// Dovy keeps that code at what asked for it, in the program's file: the
/// path of the generated file is the machine's.
#[test]
fn a_build_writes_the_generated_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("prog.dovy"), BUILT).unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_dovy")).current_dir(dir.path()).args(["build", "prog.dovy"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let written = walk(dir.path()).into_iter().find(|p| p.ends_with("prog.generated.dovy"));
    let written = written.unwrap_or_else(|| panic!("the generated file is written beside the output"));
    let code = std::fs::read_to_string(written).unwrap();
    assert!(code.contains("value CustomerBuilder(") && code.contains("let __v_id = __id"), "{code}");
    assert!(code.contains("pub fun show(): String = \"Customer(id=${self.id}, name=${self.name})\""), "{code}");

    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .current_dir(dir.path())
        .env("DOVY_MIR_RAW", "1")
        .args(["mir-text", "prog.dovy"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    let name: String = "CustomerBuilder.build".bytes().map(|b| format!("{b:02x}")).collect();
    let mut inside = false;
    for line in text.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "fn" => inside = words[1] == format!("x{name}"),
            "s" if inside => assert_eq!(words[2], "0", "a statement of `build()` is in another file: {line}"),
            _ => {}
        }
    }
}

/// Every file under `dir`.
fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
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
