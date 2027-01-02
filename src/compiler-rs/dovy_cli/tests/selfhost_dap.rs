// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The profilers in the debugger (chapter 20.9), by `dovy dap` and by
//! `dovyc dap`, which must answer the same: a recording of the program that
//! is debugged, started and stopped over the Debug Adapter Protocol, finds
//! the function that computes and leaves out the time the program was
//! stopped; what cannot be done is said at once. Skipped, with a note, on
//! machines without `lldb-dap`.

// The sessions are driven through lldb-dap, which reads DWARF.
#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Computes in `hot` only, in one fiber; line 11 is reached each round.
const HOT: &str = r#"fun hot(n: Int): Int {
    var x = n
    for i in 0..<300000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun tell(round: Int) {
    if round % 1000000 == 0 {
        print(round)
    }
}

fun main() {
    var s = 1
    var round = 0
    while s >= 0 {
        s = hot(s % 7)
        round += 1
        tell(round)
    }
}
"#;

/// Two fibers that wait for one lock, held 5 ms at a time.
const LOCKS: &str = r#"shared class Box() {
    var total = 0
    @ParksLocked
    pub fun rest() {
        sleep(5ms)
        total += 1
    }
}

fun compete(box: Box) {
    while true {
        box.rest()
    }
}

fun main() {
    let box = Box()
    async { compete(box) }
    async { compete(box) }
    sleep(300s)
}
"#;

/// Ends by itself.
const SHORT: &str = "fun main() {\n    sleep(3s)\n    print(1)\n}\n";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn built(args: &[&std::ffi::OsStr], dir: &Path) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .args(args)
        .current_dir(dir)
        .env("DOVY_VERIFY_MIR", "0")
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// One adapter, its messages and the program it debugs.
struct Session {
    child: Child,
    input: Option<ChildStdin>,
    messages: mpsc::Receiver<Value>,
    seq: i64,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Session {
    fn send(&mut self, command: &str, arguments: Value) -> i64 {
        self.seq += 1;
        let request = json!({ "seq": self.seq, "type": "request", "command": command, "arguments": arguments });
        let body = serde_json::to_vec(&request).unwrap();
        let input = self.input.as_mut().unwrap();
        write!(input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        input.write_all(&body).unwrap();
        input.flush().unwrap();
        self.seq
    }

    fn wait(&self, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
        loop {
            let m = self
                .messages
                .recv_timeout(Duration::from_secs(120))
                .unwrap_or_else(|_| panic!("no {what} from the adapter"));
            if matches(&m) {
                return m;
            }
        }
    }

    fn answer(&mut self, command: &str, arguments: Value) -> Value {
        let seq = self.send(command, arguments);
        self.wait(command, |m| m["type"] == "response" && m["request_seq"] == seq)
    }

    fn request(&mut self, command: &str, arguments: Value) -> Value {
        let r = self.answer(command, arguments);
        assert_eq!(r["success"], true, "{command}: {r}");
        r["body"].clone()
    }

    /// Why `command` is refused, which is said without waiting.
    fn refusal(&mut self, command: &str, arguments: Value) -> String {
        let from = Instant::now();
        let r = self.answer(command, arguments);
        assert_eq!(r["success"], false, "{command}: {r}");
        assert!(from.elapsed() < Duration::from_secs(10), "{command} was answered after {:?}: {r}", from.elapsed());
        assert_eq!(r["body"]["error"]["format"], r["message"], "{r}");
        r["message"].as_str().unwrap().to_string()
    }

    fn launch(&mut self, program: &Path, breakpoint: Option<u32>) {
        let cwd = program.parent().unwrap().display().to_string();
        self.send("launch", json!({ "program": program.display().to_string(), "cwd": cwd }));
        self.wait("initialized", |m| m["event"] == "initialized");
        if let Some(line) = breakpoint {
            self.breakpoints(program, &[line]);
        }
        self.request("configurationDone", json!({}));
    }

    fn breakpoints(&mut self, program: &Path, lines: &[u32]) {
        let lines: Vec<Value> = lines.iter().map(|l| json!({ "line": l })).collect();
        self.request(
            "setBreakpoints",
            json!({ "source": { "path": program.display().to_string() }, "breakpoints": lines }),
        );
    }

    /// Wait until the program stops: the thread that did.
    fn stopped(&self) -> Value {
        self.wait("stopped", |m| m["event"] == "stopped")["body"]["threadId"].clone()
    }

    fn end(mut self, terminate: bool) {
        self.send("disconnect", json!({ "terminateDebuggee": terminate }));
        self.input.take();
        let _ = self.child.wait();
    }
}

/// How each compiler's adapter is started.
struct Adapters {
    base: PathBuf,
    monitor: PathBuf,
    dovyc: PathBuf,
}

impl Adapters {
    /// The compilers and the recorder, each beside none of the others.
    fn new(base: &Path) -> Adapters {
        let base = std::fs::canonicalize(base).unwrap();
        let (monitor, dovyc) = (base.join("tool").join("dovy-monitor"), base.join("compiler").join("dovyc"));
        for (source, out) in [("tools/monitor", &monitor), ("src/compiler", &dovyc)] {
            std::fs::create_dir_all(out.parent().unwrap()).unwrap();
            built(&[root().join(source).as_os_str(), "-o".as_ref(), out.as_os_str()], &base);
        }
        // `dovy` in a directory of its own too.
        std::fs::copy(env!("CARGO_BIN_EXE_dovy"), base.join("compiler").join("dovy")).unwrap();
        // What `dovyc` links its programs with.
        let runtime = base.join("runtime");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::write(runtime.join("plain.dovy"), "fun main() {\n    print(1)\n}\n").unwrap();
        built(&["plain.dovy".as_ref()], &runtime);
        Adapters { base, monitor, dovyc }
    }

    /// The adapter of `who`, initialized; None without `lldb-dap`.
    fn start(&self, who: &str, monitor: Option<&Path>) -> Option<Session> {
        let mut command = Command::new(self.dovyc.with_file_name(who));
        if who == "dovyc" {
            command
                .env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", self.base.join("runtime").join(".dovy-build"));
        }
        match monitor {
            Some(m) => command.env("DOVY_MONITOR", m),
            None => command.env_remove("DOVY_MONITOR"),
        };
        let mut child = command
            .arg("dap")
            .current_dir(&self.base)
            .env_remove("DOVY_DIAGNOSTICS")
            .env("DOVY_VERIFY_MIR", "0")
            .env("DOVY_HOME", self.base.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdout, mut stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = line.strip_prefix("Content-Length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                if reader.read_exact(&mut body).is_err() || tx.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        let errors = std::thread::spawn(move || {
            let mut said = String::new();
            let _ = stderr.read_to_string(&mut said);
            said
        });
        let input = child.stdin.take();
        let mut s = Session { child, input, messages, seq: 0 };
        s.send("initialize", json!({ "clientID": "dovy-test", "adapterID": "dovy", "pathFormat": "path", "linesStartAt1": true, "columnsStartAt1": true }));
        let Ok(first) = s.messages.recv_timeout(Duration::from_secs(60)) else {
            drop(s);
            let said = errors.join().unwrap();
            assert!(said.contains("lldb-dap was not found"), "{who} dap stopped: {said}");
            return None;
        };
        // An editor knows by this that it can ask for a recording.
        assert_eq!(first["body"]["dovyProfileKinds"], json!(["cpu", "wall", "memory", "locks"]), "{who}: {first}");
        Some(s)
    }
}

/// What a `dovy/stopProfile` answered: the functions and the lines of its
/// first graph, and how long was recorded, in seconds.
fn read(body: &Value) -> (Vec<String>, Vec<String>, f64) {
    let names = |view: &str| -> Vec<String> {
        let rows = body["recording"]["graphs"][0]["own"][view].as_array().unwrap_or_else(|| panic!("{body}"));
        rows.iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    };
    assert!(std::fs::read_to_string(body["path"].as_str().unwrap()).is_ok_and(|t| !t.is_empty()), "{body}");
    (names("functions"), names("lines"), body["recording"]["nanos"].as_f64().unwrap() / 1e9)
}

#[test]
fn a_debugged_program_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let adapters = Adapters::new(dir.path());
    let mut said: Vec<Vec<String>> = Vec::new();
    for who in ["dovy", "dovyc"] {
        let at = adapters.base.join(who);
        std::fs::create_dir_all(at.join("bare").join("src")).unwrap();
        for (name, text) in [("hot", HOT), ("locks", LOCKS), ("short", SHORT)] {
            std::fs::write(at.join(format!("{name}.dovy")), text).unwrap();
        }
        let monitor = Some(adapters.monitor.as_path());
        let Some(s) = adapters.start(who, monitor) else {
            eprintln!("skipped: lldb-dap is not installed");
            return;
        };
        said.push(
            [
                computes(s, &at.join("hot.dovy")),
                waits(adapters.start(who, monitor).unwrap(), &at.join("locks.dovy")),
                ends(adapters.start(who, monitor).unwrap(), &at.join("short.dovy")),
                vec![
                    without_recorder(adapters.start(who, None).unwrap(), &at.join("hot.dovy")).replace("dovyc", "dovy"),
                ],
                vec![without_monitor(adapters.start(who, monitor).unwrap(), &at.join("bare"))],
            ]
            .concat(),
        );
        attached(adapters.start(who, monitor).unwrap(), &at);
    }
    assert_eq!(said[0], said[1], "the two compilers answer differently");
}

/// The processor's time of a program that only computes, asked at each
/// moment of a session.
fn computes(mut s: Session, source: &Path) -> Vec<String> {
    let mut said = vec![s.refusal("dovy/startProfile", json!({ "kind": "cpu" }))];
    assert!(said[0].contains("does not run yet"), "{said:?}");
    s.launch(source, Some(10));

    // Stopped at the breakpoint: said at once, with nothing started.
    let thread = s.stopped();
    said.push(s.refusal("dovy/startProfile", json!({ "kind": "cpu" })));
    assert!(said[1].contains("is stopped"), "{said:?}");
    said.push(s.refusal("dovy/startProfile", json!({ "kind": "time" })));
    said.push(s.refusal("dovy/stopProfile", json!({})));
    s.breakpoints(source, &[]);
    s.request("continue", json!({ "threadId": thread }));

    let file = source.with_file_name("given").join("hot.dovyrec");
    let started =
        s.request("dovy/startProfile", json!({ "kind": "cpu", "hz": 500, "path": file.display().to_string() }));
    assert_eq!(started["path"], file.display().to_string(), "{started}");
    said.push(s.refusal("dovy/startProfile", json!({ "kind": "cpu" })));
    std::thread::sleep(Duration::from_millis(700));

    // Neither signal of the recorder stopped the program: the next stop is
    // that of the breakpoint. Its 4 seconds do not count.
    s.breakpoints(source, &[10]);
    let stop = s.wait("stopped", |m| m["event"] == "stopped");
    assert_eq!(stop["body"]["reason"], "breakpoint", "{stop}");
    let from = Instant::now();
    said.push(s.refusal("dovy/stopProfile", json!({})));
    std::thread::sleep(Duration::from_secs(4));
    s.breakpoints(source, &[]);
    let paused = from.elapsed().as_secs_f64();
    s.request("continue", json!({ "threadId": stop["body"]["threadId"] }));
    std::thread::sleep(Duration::from_millis(300));
    let ended = s.request("dovy/stopProfile", json!({}));
    let passed = from.elapsed().as_secs_f64();
    let (functions, lines, seconds) = read(&ended);
    assert_eq!(functions[0], "hot", "{ended}");
    assert!(lines[0].ends_with("hot.dovy:3") || lines[0].ends_with("hot.dovy:4"), "{lines:?}");
    assert!(paused > 4.0 && seconds > 0.5, "{seconds} s were recorded, {paused} s stopped");
    // All that passed but the stop, and what came before it.
    assert!(seconds < passed - paused + 3.5, "{seconds} s were recorded of {passed} s with {paused} s stopped");
    assert!(ended["built"].as_u64().is_some_and(|t| t > 1_600_000_000_000), "{ended}");
    said.push(s.refusal("dovy/stopProfile", json!({})));
    s.end(true);
    said
}

/// A wait that a stop falls into counts without it.
fn waits(mut s: Session, source: &Path) -> Vec<String> {
    s.launch(source, None);
    let started = s.request("dovy/startProfile", json!({ "kind": "locks" }));
    // Without a path: among the temporary files, for a file of no project.
    assert!(started["path"].as_str().unwrap().contains("dovy-profile"), "{started}");
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(300));
        s.request("pause", json!({ "threadId": 1 }));
        let thread = s.stopped();
        std::thread::sleep(Duration::from_secs(3));
        s.request("continue", json!({ "threadId": thread }));
    }
    std::thread::sleep(Duration::from_millis(300));
    let ended = s.request("dovy/stopProfile", json!({}));
    let (functions, _, seconds) = read(&ended);
    let rest = ended["recording"]["graphs"][0]["own"]["functions"][0]["own"].as_f64().unwrap() / 1e9;
    assert_eq!(functions[0], "Box.rest", "{ended}");
    assert!(seconds < 4.0, "{seconds} s were recorded with 6 s stopped");
    assert!(rest < 4.0, "{rest} s of waits, with 6 s stopped in them");

    // The other kinds, one after the other.
    for kind in ["wall", "memory"] {
        s.request("dovy/startProfile", json!({ "kind": kind }));
        std::thread::sleep(Duration::from_millis(400));
        let ended = s.request("dovy/stopProfile", json!({}));
        assert_eq!(ended["recording"]["kind"], kind, "{ended}");
        if kind == "wall" {
            assert!(read(&ended).0.contains(&"Box.rest".to_string()), "{ended}");
        }
    }
    s.end(true);
    Vec::new()
}

/// The program ends while it is recorded: the editor is told.
fn ends(mut s: Session, source: &Path) -> Vec<String> {
    s.launch(source, None);
    s.request("dovy/startProfile", json!({ "kind": "wall" }));
    let lost = s.wait("dovy/profile", |m| m["event"] == "dovy/profile" && m["body"]["state"] == "lost");
    let mut said = vec![lost["body"]["message"].as_str().unwrap().to_string()];
    assert!(said[0].contains("the program ended"), "{lost}");
    said.push(s.refusal("dovy/stopProfile", json!({})));
    said.push(s.refusal("dovy/startProfile", json!({ "kind": "wall" })));
    assert!(said[2].contains("has ended"), "{said:?}");
    s.end(true);
    said
}

/// `dovy-monitor` is nowhere.
fn without_recorder(mut s: Session, source: &Path) -> String {
    s.launch(source, None);
    let why = s.refusal("dovy/startProfile", json!({ "kind": "cpu" }));
    assert!(why.contains("dovy-monitor") && why.contains("nor on PATH"), "{why}");
    s.end(true);
    why
}

/// A program built with `[profile] monitor = false` does not answer.
fn without_monitor(mut s: Session, project: &Path) -> String {
    std::fs::write(
        project.join("dovy.toml"),
        "[package]\nname = \"bare\"\nversion = \"0.1.0\"\n\n[profile]\nmonitor = false\n",
    )
    .unwrap();
    std::fs::write(project.join("src").join("main.dovy"), HOT).unwrap();
    s.send("launch", json!({ "program": project.display().to_string(), "cwd": project.display().to_string() }));
    s.wait("initialized", |m| m["event"] == "initialized");
    s.request("configurationDone", json!({}));
    let why = s.refusal("dovy/startProfile", json!({ "kind": "cpu" }));
    assert!(why.contains("monitor = false"), "{why}");
    s.end(true);
    "does not answer".into()
}

/// A program that ran before the debugger came.
fn attached(mut s: Session, at: &Path) {
    let program = at.join("locks");
    built(&["locks.dovy".as_ref(), "-o".as_ref(), program.as_os_str()], at);
    let mut running = Command::new(&program).stdout(Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let seq = s.send("attach", json!({ "pid": running.id(), "program": program.display().to_string() }));
    let first = s.wait("an answer to attach", |m| {
        m["event"] == "initialized" || m["type"] == "response" && m["request_seq"] == seq
    });
    if first["success"] == false {
        // Linux lets a debugger attach to its own children only, unless told otherwise.
        eprintln!("skipped: this system does not let lldb attach: {first}");
    } else {
        if first["event"] != "initialized" {
            s.wait("initialized", |m| m["event"] == "initialized");
        }
        s.request("configurationDone", json!({}));
        s.request("dovy/startProfile", json!({ "kind": "locks" }));
        std::thread::sleep(Duration::from_millis(500));
        let ended = s.request("dovy/stopProfile", json!({}));
        assert_eq!(read(&ended).0[0], "Box.rest", "{ended}");
        s.end(false);
    }
    let _ = running.kill();
    let _ = running.wait();
}
