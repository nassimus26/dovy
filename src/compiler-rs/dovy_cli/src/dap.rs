// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy dap`: the Debug Adapter Protocol for editors (chapter 20.2).
//!
//! Dovy binaries carry DWARF, so LLVM's `lldb-dap` already knows how to
//! run them, stop on lines, step and read variables. `dovy dap` stands in
//! front of it: it builds the program named in the `launch` request,
//! points the request at the executable, teaches lldb to show Dovy values
//! and to evaluate Dovy expressions (`dap_values.py`), which the watches,
//! the hovers and the conditions of breakpoints then use ([`Desk`]), and
//! shows parked fibers as threads through an lldb plugin (`dap_fibers.py`).
//! Every other message passes through unchanged. Logical stacks are added
//! here as the runtime grows them.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// What teaches lldb to show Dovy's values and to evaluate its expressions.
const VALUES: &str = include_str!("dap_values.py");

/// Run the adapter on standard input and output.
pub fn run() -> Result<(), String> {
    let adapter = find_lldb_dap()
        .ok_or("lldb-dap was not found; install LLVM's lldb (it ships lldb-dap), or set DOVY_LLDB_DAP to its path")?;
    let mut child = Command::new(&adapter)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", adapter.display()))?;
    let to_adapter = child.stdin.take().unwrap();
    let from_adapter = child.stdout.take().unwrap();

    // Messages pass through the desk, which changes a few. Both directions
    // write to the editor, so they share a lock on standard output; both
    // write to lldb-dap, so it is shared too.
    let out = std::sync::Arc::new(std::sync::Mutex::new(()));
    let out2 = out.clone();
    let to_adapter = std::sync::Arc::new(std::sync::Mutex::new(Some(to_adapter)));
    let to_adapter2 = to_adapter.clone();
    let desk = std::sync::Arc::new(std::sync::Mutex::new(Desk::default()));
    let desk2 = desk.clone();
    let pump = std::thread::spawn(move || {
        let mut from_adapter = BufReader::new(from_adapter);
        while let Ok(Some(body)) = read_message(&mut from_adapter) {
            let mut passed = Some(body);
            if let Ok(m) = serde_json::from_slice::<Value>(passed.as_ref().unwrap()) {
                let (own, answer) = desk2.lock().unwrap().from_adapter(m);
                if let Some(a) = to_adapter2.lock().unwrap().as_mut() {
                    for request in own {
                        let _ = forward(a, &serde_json::to_vec(&request).unwrap());
                    }
                }
                match answer {
                    Answer::Same => {}
                    Answer::Nothing => passed = None,
                    Answer::Other(m) => passed = Some(serde_json::to_vec(&m).unwrap()),
                }
            }
            let Some(body) = passed else { continue };
            let _guard = out2.lock().unwrap();
            let mut stdout = std::io::stdout().lock();
            if stdout.write_all(&frame(&body)).and_then(|()| stdout.flush()).is_err() {
                break;
            }
        }
    });

    let mut input = BufReader::new(std::io::stdin().lock());
    while let Some(body) = read_message(&mut input)? {
        let mut message: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                forward(to_adapter.lock().unwrap().as_mut().unwrap(), &body)?;
                continue;
            }
        };
        if message["type"] == "request" && message["command"] == "launch" {
            if let Err(e) = prepare_launch(&mut message) {
                let _guard = out.lock().unwrap();
                reply_error(&message, &e)?;
                continue;
            }
            forward(to_adapter.lock().unwrap().as_mut().unwrap(), &serde_json::to_vec(&message).unwrap())?;
        } else {
            let sent = desk.lock().unwrap().from_editor(&message);
            let body = sent.map_or(body, |m| serde_json::to_vec(&m).unwrap());
            forward(to_adapter.lock().unwrap().as_mut().unwrap(), &body)?;
        }
    }
    // Closing lldb-dap's input ends it. Some versions (LLVM 18) now and
    // then never leave after a `disconnect`, waiting for a thread of their
    // own: past a few seconds it is ended, so that the editor's session
    // closes and no debugger stays behind.
    to_adapter.lock().unwrap().take();
    let since = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(None) if since.elapsed() < ADAPTER_EXIT => std::thread::sleep(std::time::Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            _ => break,
        }
    }
    let _ = pump.join();
    Ok(())
}

/// How long lldb-dap has to leave once its input is closed.
const ADAPTER_EXIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The sequence numbers of the adapter's own requests to lldb-dap, far
/// above an editor's.
const OWN_SEQ: i64 = 1 << 40;

/// What becomes of a message of lldb-dap's on its way to the editor.
#[derive(Debug, PartialEq)]
enum Answer {
    Same,
    Other(Value),
    Nothing,
}

/// What an own request to lldb-dap was for.
enum Asked {
    /// Nothing that its answer changes.
    Aside,
    /// An editor's `evaluate`, by `dovy_eval`.
    Eval(Value),
    /// The value that `dovy_eval` found, by lldb's name for it: an answer
    /// to the editor's request, whose children can be asked for.
    Kept(Value, Value),
    /// The editor's `evaluate` as it was, after `dovy_eval` could not tell:
    /// a command of lldb's, a register. With what `dovy_eval` said.
    Plain(Value, Option<String>),
    /// The conditions of the breakpoints that this request set.
    Conditions(Value),
    /// The stops at failures that this `setExceptionBreakpoints` asked for.
    Failures(Value),
    /// What failed, for the event that says the program stopped there.
    Failed(Value),
    /// Nothing: the editor's request has this answer.
    Said(Value, Value),
}

/// The messages that are more than passed on, in the two directions.
///
/// - lldb-dap answers the first `threads` request after
///   `configurationDone` with the threads it saw at launch, so that an
///   editor can pause a running program; an editor that asks only once the
///   program stops would see that stale list, without its carriers and
///   parked fibers. When the program stops before the editor asked, the
///   adapter asks first, and its answer is dropped.
/// - An `evaluate` is a Dovy expression, read by `dovy_eval`
///   (`dap_values.py`); what that cannot tell goes to lldb as it is.
/// - The condition of a breakpoint is a Dovy expression too: lldb would
///   read it as C, so the breakpoint is set without it, and `dovy_condition`
///   gives it to the breakpoint before the editor hears of it.
/// - A variable's `evaluateName`, which an editor watches it by, is the
///   Dovy expression for it: `lines[0].name`.
/// - The exceptions an editor can stop at are those of C++, Objective-C and
///   Swift for lldb-dap. A Dovy program has failures: `dovy_failures` stops
///   where one is raised, and the stop shows the failure's message and the
///   function that failed, not the runtime's under it.
#[derive(Default)]
struct Desk {
    launched: bool,
    sent: i64,
    asked: HashMap<i64, Asked>,
    /// Whether a breakpoint had a condition, and the requests that set
    /// breakpoints since then that are not answered yet.
    conditional: bool,
    conditions: HashMap<i64, Value>,
    /// The expression of the value whose children a reference gives, and
    /// the `scopes` and `variables` requests not answered yet.
    paths: HashMap<i64, String>,
    open: HashMap<i64, Option<String>>,
    /// The breakpoints at the runtime's failures, and for each thread that
    /// stopped at one the message and how many frames on top are not the
    /// program's.
    failures: Vec<i64>,
    failed: HashMap<i64, (String, i64)>,
}

/// The one kind of exception of a Dovy program.
const FAILURES: &str = "failures";

impl Desk {
    fn ask(&mut self, what: Asked, command: &str, arguments: Value) -> Value {
        let seq = OWN_SEQ + self.sent;
        self.sent += 1;
        self.asked.insert(seq, what);
        json!({ "seq": seq, "type": "request", "command": command, "arguments": arguments })
    }

    /// What goes to lldb-dap instead of the editor's `m`; None for `m`.
    fn from_editor(&mut self, m: &Value) -> Option<Value> {
        if m["type"] != "request" {
            return None;
        }
        let seq = m["seq"].as_i64()?;
        let arguments = &m["arguments"];
        match m["command"].as_str()? {
            "configurationDone" => self.launched = true,
            "threads" => self.launched = false,
            "scopes" => {
                self.open.insert(seq, None);
            }
            "variables" => {
                let path = self.paths.get(&arguments["variablesReference"].as_i64()?)?.clone();
                self.open.insert(seq, Some(path));
            }
            "evaluate" => {
                let expression = arguments["expression"].as_str()?.trim();
                // lldb's own: a command behind its mark, a register.
                if expression.is_empty() || expression.contains('\n') || expression.starts_with(['`', '$']) {
                    return None;
                }
                let asked = json!({
                    "expression": format!("`dovy_eval {expression}"), "context": "repl", "frameId": arguments["frameId"],
                });
                return Some(self.ask(Asked::Eval(m.clone()), "evaluate", asked));
            }
            "setBreakpoints" | "setFunctionBreakpoints" => {
                let mut bare = m.clone();
                let mut any = false;
                for b in bare["arguments"]["breakpoints"].as_array_mut()? {
                    any |= b.as_object_mut()?.remove("condition").is_some_and(|c| c.as_str().is_some_and(|c| c != ""));
                }
                // A breakpoint that had a condition loses it where it has
                // none now, so every answer counts once one had one.
                self.conditional |= any;
                if self.conditional {
                    self.conditions.insert(seq, m.clone());
                    return Some(bare);
                }
            }
            "setExceptionBreakpoints" => {
                let named = |v: &Value| v.as_str().or(v["filterId"].as_str()) == Some(FAILURES);
                let on = ["filters", "filterOptions"]
                    .iter()
                    .any(|k| arguments[k].as_array().is_some_and(|f| f.iter().any(named)));
                let command = if on { "`dovy_failures on" } else { "`dovy_failures off" };
                let asked = json!({ "expression": command, "context": "repl" });
                return Some(self.ask(Asked::Failures(m.clone()), "evaluate", asked));
            }
            "exceptionInfo" => {
                let (text, _) = self.failed.get(&arguments["threadId"].as_i64()?)?.clone();
                let body = json!({ "exceptionId": "failure", "description": text, "breakMode": "always" });
                return Some(self.ask(Asked::Said(m.clone(), body), "threads", json!({})));
            }
            "stackTrace" => {
                let (_, skip) = self.failed.get(&arguments["threadId"].as_i64()?)?;
                let mut lower = m.clone();
                lower["arguments"]["startFrame"] = json!(arguments["startFrame"].as_i64().unwrap_or(0) + skip);
                return Some(lower);
            }
            _ => {}
        }
        None
    }

    /// What lldb-dap is asked for after its message `m`, and what the
    /// editor gets.
    fn from_adapter(&mut self, mut m: Value) -> (Vec<Value>, Answer) {
        if m["type"] == "event" && m["event"] == "stopped" {
            let mut own = Vec::new();
            if std::mem::take(&mut self.launched) {
                own.push(self.ask(Asked::Aside, "threads", json!({})));
            }
            self.failed.clear();
            let hit = m["body"]["hitBreakpointIds"].as_array();
            if hit.is_some_and(|h| h.iter().any(|id| id.as_i64().is_some_and(|id| self.failures.contains(&id)))) {
                let command = format!("`dovy_failure {}", m["body"]["threadId"]);
                let asked = json!({ "expression": command, "context": "repl" });
                own.push(self.ask(Asked::Failed(m), "evaluate", asked));
                return (own, Answer::Nothing);
            }
            return (own, Answer::Same);
        }
        let Some(seq) = m["request_seq"].as_i64().filter(|_| m["type"] == "response") else {
            return (Vec::new(), Answer::Same);
        };
        if let Some(asked) = self.asked.remove(&seq) {
            return self.answered(asked, m);
        }
        if m["command"] == "initialize" && m["body"].is_object() {
            m["body"]["exceptionBreakpointFilters"] = json!([{
                "filter": FAILURES,
                "label": "Failures",
                "description": "Stops where the program fails: fail, require and assert, an index out of range, an \
                                overflow. A failure that the program catches stops too.",
                "default": true,
            }]);
            return (Vec::new(), Answer::Other(m));
        }
        if let Some(request) = self.conditions.remove(&seq) {
            let of = |v: &Value| v["breakpoints"].as_array().cloned().unwrap_or_default();
            let conditions: serde_json::Map<String, Value> = of(&m["body"])
                .iter()
                .zip(of(&request["arguments"]))
                .filter_map(|(made, asked)| {
                    let condition = asked["condition"].as_str().filter(|c| !c.trim().is_empty());
                    Some((made["id"].as_i64()?.to_string(), json!(condition)))
                })
                .collect();
            let command = format!("`dovy_condition {}", Value::Object(conditions));
            let asked = json!({ "expression": command, "context": "repl" });
            return (vec![self.ask(Asked::Conditions(request), "evaluate", asked)], Answer::Same);
        }
        match self.open.remove(&seq) {
            Some(None) => {
                for scope in m["body"]["scopes"].as_array().into_iter().flatten() {
                    if let (Some("Locals"), Some(r)) = (scope["name"].as_str(), scope["variablesReference"].as_i64()) {
                        self.paths.insert(r, String::new());
                    }
                }
                (Vec::new(), Answer::Same)
            }
            Some(Some(path)) => {
                for v in m["body"]["variables"].as_array_mut().into_iter().flatten() {
                    let Some(name) = v["name"].as_str() else { continue };
                    let here = child_path(&path, name);
                    if let Some(r) = v["variablesReference"].as_i64().filter(|r| *r > 0) {
                        self.paths.insert(r, here.clone());
                    }
                    // A key that is an object or a range is no expression.
                    if name.contains('(') || name.contains("..") {
                        v.as_object_mut().unwrap().remove("evaluateName");
                    } else {
                        v["evaluateName"] = json!(here);
                    }
                    tidy(v);
                }
                (Vec::new(), Answer::Other(m))
            }
            None => (Vec::new(), Answer::Same),
        }
    }

    /// The answer `m` to an own request.
    fn answered(&mut self, asked: Asked, mut m: Value) -> (Vec<Value>, Answer) {
        let to = |request: &Value, m: &mut Value| {
            m["request_seq"] = request["seq"].clone();
            m["command"] = request["command"].clone();
        };
        match asked {
            Asked::Aside => (Vec::new(), Answer::Nothing),
            Asked::Conditions(request) => {
                // An lldb without Python reads the conditions itself.
                if told(&m).is_none() {
                    let again =
                        self.ask(Asked::Aside, request["command"].as_str().unwrap(), request["arguments"].clone());
                    return (vec![again], Answer::Nothing);
                }
                (Vec::new(), Answer::Nothing)
            }
            Asked::Failures(request) => {
                let made = told(&m).and_then(|f| f["ids"].as_array().cloned()).unwrap_or_default();
                self.failures = made.iter().filter_map(Value::as_i64).collect();
                to(&request, &mut m);
                m["success"] = json!(true);
                m["body"] = json!({ "breakpoints": [] });
                (Vec::new(), Answer::Other(m))
            }
            Asked::Failed(mut event) => {
                if let Some(found) = told(&m).filter(|f| f["text"].is_string()) {
                    let text = found["text"].as_str().unwrap().to_string();
                    event["body"]["reason"] = json!("exception");
                    event["body"]["description"] = json!("Failure");
                    event["body"]["text"] = json!(text);
                    if let Some(thread) = event["body"]["threadId"].as_i64() {
                        self.failed.insert(thread, (text, found["skip"].as_i64().unwrap_or(0)));
                    }
                }
                (Vec::new(), Answer::Other(event))
            }
            Asked::Said(request, body) => {
                to(&request, &mut m);
                m["success"] = json!(true);
                m["body"] = body;
                (Vec::new(), Answer::Other(m))
            }
            Asked::Eval(request) => {
                let found = told(&m);
                let problem = found.as_ref().and_then(|f| f["error"].as_str()).map(str::to_string);
                let Some(found) = found.filter(|_| problem.is_none()) else {
                    let plain =
                        self.ask(Asked::Plain(request.clone(), problem), "evaluate", request["arguments"].clone());
                    return (vec![plain], Answer::Nothing);
                };
                if let Some(name) = found["name"].as_str() {
                    let asked = json!({
                        "expression": name, "context": "watch", "frameId": request["arguments"]["frameId"],
                    });
                    return (vec![self.ask(Asked::Kept(request, found), "evaluate", asked)], Answer::Nothing);
                }
                to(&request, &mut m);
                m["body"] = json!({ "result": found["result"], "type": found["type"], "variablesReference": 0 });
                (Vec::new(), Answer::Other(m))
            }
            Asked::Kept(request, found) => {
                to(&request, &mut m);
                if m["success"] != true {
                    m["success"] = json!(true);
                    m["body"] = json!({ "variablesReference": 0 });
                }
                m["body"]["result"] = found["result"].clone();
                m["body"]["type"] = found["type"].clone();
                if let (Some(r), Some(e)) =
                    (m["body"]["variablesReference"].as_i64(), request["arguments"]["expression"].as_str())
                {
                    let e = e.trim();
                    let simple = e.chars().all(|c| c.is_alphanumeric() || "_.[]\"".contains(c));
                    self.paths.insert(r, if simple { e.to_string() } else { format!("({e})") });
                }
                (Vec::new(), Answer::Other(m))
            }
            Asked::Plain(request, problem) => {
                to(&request, &mut m);
                if let Some(problem) = problem.filter(|_| m["success"] != true) {
                    m["message"] = json!(problem);
                    m["body"] = json!({ "error": { "id": 1, "format": problem, "showUser": false } });
                }
                (Vec::new(), Answer::Other(m))
            }
        }
    }
}

/// What a command of `dap_values.py` wrote, in the answer to the `evaluate`
/// that ran it: a line of JSON. None when lldb does not know the command.
fn told(m: &Value) -> Option<Value> {
    let text = m["body"]["result"].as_str()?;
    text.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok().filter(Value::is_object))
}

/// A variable as Dovy has it: lldb writes an object as its address and a
/// number as C would before what `dap_values.py` says of it.
fn tidy(v: &mut Value) {
    let kind = v["type"].as_str().unwrap_or_default().to_string();
    let object = kind.strip_suffix(" *");
    if let Some(name) = object {
        v["type"] = json!(name);
    }
    if object.is_none() && !["Float", "f64", "f32", "Char"].contains(&kind.as_str()) {
        return;
    }
    if let Some((_, said)) = v["value"].as_str().and_then(|t| t.split_once(' ')) {
        let said = said.to_string();
        if object.is_some() && said == "null" {
            v["variablesReference"] = json!(0);
        }
        v["value"] = json!(said);
    }
}

/// The expression of the child `name` of the value that `path` gives.
fn child_path(path: &str, name: &str) -> String {
    // lldb-dap tells two variables of one name apart by their lines.
    let name = name.split(" @ ").next().unwrap();
    match path {
        "" => name.to_string(),
        _ if name.starts_with('[') => format!("{path}{name}"),
        _ => format!("{path}.{name}"),
    }
}

/// Read one message: `Content-Length` headers, a blank line, the body.
pub(crate) fn read_message(input: &mut impl BufRead) -> Result<Option<Vec<u8>>, String> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length.unwrap()];
    input.read_exact(&mut body).map_err(|e| e.to_string())?;
    Ok(Some(body))
}

pub(crate) fn frame(body: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    out
}

fn forward(to: &mut impl Write, body: &[u8]) -> Result<(), String> {
    to.write_all(&frame(body)).and_then(|()| to.flush()).map_err(|e| format!("lldb-dap stopped: {e}"))
}

fn reply_error(request: &Value, message: &str) -> Result<(), String> {
    let response = json!({
        "seq": 0,
        "type": "response",
        "request_seq": request["seq"],
        "command": request["command"],
        "success": false,
        "message": message,
        "body": { "error": { "id": 1, "format": message, "showUser": true } },
    });
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&frame(&serde_json::to_vec(&response).unwrap()))
        .and_then(|()| stdout.flush())
        .map_err(|e| e.to_string())
}

/// Build the program a `launch` request names (a `.dovy` file, a project
/// directory, or the working directory) and point the request at the
/// executable.
fn prepare_launch(message: &mut Value) -> Result<(), String> {
    let args = &mut message["arguments"];
    if !args.is_object() {
        *args = json!({});
    }
    let cwd = args["cwd"].as_str().map(PathBuf::from);
    let program = args["program"].as_str().map(PathBuf::from);
    let is_executable = program.as_deref().is_some_and(|p| p.is_file() && p.extension().is_none_or(|e| e != "dovy"));
    // `test`: the name of a test of the project that `program` or `cwd` is
    // in, or "" for all of them.
    if let Some(test) = args["test"].as_str().map(str::to_string) {
        let path = match (&program, &cwd) {
            (Some(p), Some(c)) => c.join(p),
            (Some(p), None) => p.clone(),
            (None, c) => c.clone().unwrap_or_else(|| PathBuf::from(".")),
        };
        let dir = if path.is_dir() { path.as_path() } else { path.parent().unwrap_or(&path) };
        let name = Some(test).filter(|t| !t.is_empty());
        let (exe, root) = crate::test::for_debugger(dir, name).map_err(reason)?;
        args["program"] = json!(exe.display().to_string());
        args["cwd"] = json!(root.display().to_string());
    } else if !is_executable {
        let path = match (&program, &cwd) {
            (Some(p), Some(c)) if p.is_relative() => Some(c.join(p)),
            (Some(p), _) => Some(p.clone()),
            (None, c) => c.clone(),
        };
        let exe = build_for_debugging(path.as_deref())?;
        args["program"] = json!(exe.display().to_string());
    }
    let mut commands: Vec<Value> = value_commands().into_iter().map(Value::String).collect();
    commands.extend(fiber_commands().into_iter().map(Value::String));
    if let Some(existing) = args["initCommands"].as_array() {
        commands.extend(existing.iter().cloned());
    }
    args["initCommands"] = Value::Array(commands);
    Ok(())
}

/// The lldb plugin that lists parked fibers as threads (chapter 20.3).
const FIBERS_PLUGIN: &str = include_str!("dap_fibers.py");

/// The path of the lldb script `name`, holding `text`: a file of `dovy`'s
/// own, since lldb loads scripts from a path.
fn script(name: &str, text: &str) -> Option<PathBuf> {
    let dir = dovy_pkg::resolve::dovy_home().join("debug");
    let file = dir.join(format!("{name}_{}.py", env!("CARGO_PKG_VERSION").replace('.', "_")));
    let fresh = std::fs::read_to_string(&file).is_ok_and(|t| t == text);
    if !fresh && (std::fs::create_dir_all(&dir).is_err() || std::fs::write(&file, text).is_err()) {
        return None;
    }
    Some(file)
}

/// The commands that load what shows Dovy's values.
fn value_commands() -> Vec<String> {
    let file = script("dovy_values", VALUES);
    file.map(|f| format!("command script import \"{}\"", f.display())).into_iter().collect()
}

/// The commands that load the fibers plugin. Threads the plugin does not
/// list are lldb's own, so the carriers stay.
pub fn fiber_commands() -> Vec<String> {
    let Some(file) = script("dovy_fibers", FIBERS_PLUGIN) else { return Vec::new() };
    vec![
        "settings set target.experimental.os-plugin-reports-all-threads false".into(),
        format!("settings set target.process.python-os-plugin-path \"{}\"", file.display()),
    ]
}

fn build_for_debugging(path: Option<&Path>) -> Result<PathBuf, String> {
    let args = crate::BuildArgs {
        path: path.map(Path::to_path_buf),
        release: false,
        target: None,
        chip: None,
        output: None,
        cpu: None,
        explain: false,
        pgo: None,
        prerender: None,
        size_report: false,
        timings: false,
        sbom: None,
        provenance: false,
        cluster_manifest: false,
        group: None,
        package: None,
        jobs: None,
        member: None,
    };
    crate::build(&args, true).map(|outputs| outputs[0].clone()).map_err(reason)
}

/// Why a program to debug was not built.
fn reason(f: crate::Failure) -> String {
    match f {
        crate::Failure::Reported => "the program does not compile; see the errors in the output".to_string(),
        crate::Failure::Message(m) => m,
    }
}

/// `DOVY_LLDB_DAP`, then `lldb-dap` (or its older name `lldb-vscode`) on
/// the `PATH`, then a versioned `lldb-dap-N`, then the one Xcode ships.
fn find_lldb_dap() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DOVY_LLDB_DAP") {
        return Some(PathBuf::from(p));
    }
    let exe = |name: &str| format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    for name in ["lldb-dap", "lldb-vscode"] {
        if let Some(p) = dirs.iter().map(|d| d.join(exe(name))).find(|p| p.is_file()) {
            return Some(p);
        }
    }
    let mut versioned: Vec<(u32, PathBuf)> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(|e| {
            let e = e.ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(std::env::consts::EXE_SUFFIX).unwrap_or(&name);
            let v = stem.strip_prefix("lldb-dap-")?.parse().ok()?;
            Some((v, e.path()))
        })
        .collect();
    versioned.sort();
    if let Some((_, p)) = versioned.pop() {
        return Some(p);
    }
    if cfg!(target_os = "macos") {
        let out = Command::new("xcrun").args(["-f", "lldb-dap"]).output().ok()?;
        let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if out.status.success() && p.is_file() {
            return Some(p);
        }
    }
    None
}
