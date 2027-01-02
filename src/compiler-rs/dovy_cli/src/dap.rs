// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy dap`: the Debug Adapter Protocol for editors (chapter 20.2).
//!
//! Dovy binaries carry DWARF, so LLVM's `lldb-dap` already knows how to
//! run them, stop on lines, step and read variables. `dovy dap` stands in
//! front of it: it builds the program named in the `launch` request,
//! points the request at the executable, teaches lldb to show Dovy values
//! (strings as text), shows parked fibers as threads through an lldb
//! plugin (`dap_fibers.py`), answers the requests that record the program
//! itself (`dap_profile.rs`, chapter 20.9), and passes every other message
//! through unchanged. Logical stacks are added here as the runtime grows them.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::dap_profile::Profiles;

/// lldb commands run before the program starts: readable Dovy values.
const INIT_COMMANDS: &[&str] = &[
    // A string is UTF-8 bytes and a length, not terminated by zero; one of up to 7
    // bytes may lie in the pointer's own word, whose lowest bit is then set.
    "type summary add --category dovy -x \"^String$\" --python-script \"p = valobj.GetChildMemberWithName('ptr').GetValueAsUnsigned(); n = valobj.GetChildMemberWithName('len').GetValueAsUnsigned(); e = lldb.SBError(); b = (p.to_bytes(8, 'little')[1:n + 1] if p & 1 else valobj.GetProcess().ReadMemory(p, n, e)) if n else b''; return chr(34) + (b or b'').decode('utf-8', 'replace') + chr(34)\"",
    "type category enable dovy",
];

/// Both ends of the adapter: the editor's, standard output, and
/// lldb-dap's input. More than one thread writes to each, a message at a
/// time.
pub(crate) struct Link {
    editor: Mutex<()>,
    adapter: Mutex<Option<ChildStdin>>,
    /// The adapter's own requests to lldb-dap: how many there were, and
    /// those whose answer, which is dropped, has not come.
    own: Mutex<(i64, Vec<i64>)>,
}

impl Link {
    /// Write one message to the editor; false when it is gone.
    fn send(&self, body: &[u8]) -> bool {
        let _guard = self.editor.lock().unwrap();
        let mut stdout = std::io::stdout().lock();
        stdout.write_all(&frame(body)).and_then(|()| stdout.flush()).is_ok()
    }

    /// Pass one message on to lldb-dap.
    fn forward(&self, body: &[u8]) -> Result<(), String> {
        match self.adapter.lock().unwrap().as_mut() {
            Some(to) => {
                to.write_all(&frame(body)).and_then(|()| to.flush()).map_err(|e| format!("lldb-dap stopped: {e}"))
            }
            None => Err("lldb-dap stopped".into()),
        }
    }

    /// Ask lldb-dap something of the adapter's own.
    pub(crate) fn ask(&self, command: &str, arguments: Value) {
        let seq = {
            let mut own = self.own.lock().unwrap();
            own.0 += 1;
            let seq = OWN_SEQ + own.0;
            own.1.push(seq);
            seq
        };
        let request = json!({ "seq": seq, "type": "request", "command": command, "arguments": arguments });
        let _ = self.forward(&serde_json::to_vec(&request).unwrap());
    }

    /// Whether `message` answers a request of the adapter's own.
    fn answers_own(&self, message: &Value) -> bool {
        let Some(seq) = message["request_seq"].as_i64().filter(|_| message["type"] == "response") else {
            return false;
        };
        let mut own = self.own.lock().unwrap();
        let before = own.1.len();
        own.1.retain(|s| *s != seq);
        own.1.len() < before
    }

    pub(crate) fn reply(&self, request: &Value, body: Value) {
        self.send(
            &serde_json::to_vec(&json!({
                "seq": 0,
                "type": "response",
                "request_seq": request["seq"],
                "command": request["command"],
                "success": true,
                "body": body,
            }))
            .unwrap(),
        );
    }

    pub(crate) fn reply_error(&self, request: &Value, message: &str) {
        self.send(
            &serde_json::to_vec(&json!({
                "seq": 0,
                "type": "response",
                "request_seq": request["seq"],
                "command": request["command"],
                "success": false,
                "message": message,
                "body": { "error": { "id": 1, "format": message, "showUser": true } },
            }))
            .unwrap(),
        );
    }

    pub(crate) fn event(&self, name: &str, body: Value) {
        self.send(&serde_json::to_vec(&json!({ "seq": 0, "type": "event", "event": name, "body": body })).unwrap());
    }
}

/// Run the adapter on standard input and output.
pub fn run() -> Result<(), String> {
    let adapter = find_lldb_dap()
        .ok_or("lldb-dap was not found; install LLVM's lldb (it ships lldb-dap), or set DOVY_LLDB_DAP to its path")?;
    let mut child = Command::new(&adapter)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", adapter.display()))?;
    let link = Arc::new(Link {
        editor: Mutex::new(()),
        adapter: Mutex::new(child.stdin.take()),
        own: Mutex::new((0, Vec::new())),
    });
    let from_adapter = child.stdout.take().unwrap();
    let profiles = Profiles::new(link.clone());

    // Messages from lldb-dap go to the editor unchanged, but for the
    // profilers' ability in its capabilities, and one more thing. lldb-dap
    // answers the first `threads` request after `configurationDone` with the
    // threads it saw at launch, so that an editor can pause a running
    // program; an editor that asks only once the program stops (as `dovy
    // dap`'s tests do, and as some editors do) would see that stale list,
    // without its carriers and parked fibers. When the program stops before
    // the editor asked, the adapter asks first, and its answer is dropped.
    let launch_threads = Arc::new(AtomicBool::new(false));
    let pump = std::thread::spawn({
        let (link, profiles, launch_threads) = (link.clone(), profiles.clone(), launch_threads.clone());
        move || {
            let mut from_adapter = BufReader::new(from_adapter);
            while let Ok(Some(mut body)) = read_message(&mut from_adapter) {
                if let Ok(mut m) = serde_json::from_slice::<Value>(&body) {
                    if link.answers_own(&m) {
                        continue;
                    }
                    if m["type"] == "event" && m["event"] == "stopped" && launch_threads.swap(false, Ordering::SeqCst) {
                        link.ask("threads", json!({}));
                    }
                    if profiles.heard(&mut m) {
                        body = serde_json::to_vec(&m).unwrap();
                    }
                }
                if !link.send(&body) {
                    break;
                }
            }
        }
    });

    let mut input = BufReader::new(std::io::stdin().lock());
    while let Some(body) = read_message(&mut input)? {
        let Ok(mut message) = serde_json::from_slice::<Value>(&body) else {
            link.forward(&body)?;
            continue;
        };
        if message["type"] != "request" {
            link.forward(&body)?;
            continue;
        }
        if profiles.asked(&message) {
            continue;
        }
        match message["command"].as_str() {
            Some("configurationDone") => launch_threads.store(true, Ordering::SeqCst),
            Some("threads") => launch_threads.store(false, Ordering::SeqCst),
            Some("launch") => {
                if let Err(e) = prepare_launch(&mut message) {
                    link.reply_error(&message, &e);
                    continue;
                }
            }
            Some("attach") => prepare_session(&mut message),
            _ => {}
        }
        link.forward(&if matches!(message["command"].as_str(), Some("launch" | "attach")) {
            serde_json::to_vec(&message).unwrap()
        } else {
            body
        })?;
    }
    profiles.close();
    // Closing lldb-dap's input ends it. Some versions (LLVM 18) now and
    // then never leave after a `disconnect`, waiting for a thread of their
    // own: past a few seconds it is ended, so that the editor's session
    // closes and no debugger stays behind.
    link.adapter.lock().unwrap().take();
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
    if !is_executable {
        let path = match (&program, &cwd) {
            (Some(p), Some(c)) if p.is_relative() => Some(c.join(p)),
            (Some(p), _) => Some(p.clone()),
            (None, c) => c.clone(),
        };
        let exe = build_for_debugging(path.as_deref())?;
        args["program"] = json!(exe.display().to_string());
    }
    prepare_session(message);
    listen(&mut message["arguments"]);
    Ok(())
}

/// Have the program start with the thread that answers the recorder (20.9):
/// one that only computes may never come to start it. Nothing for a program
/// whose `DOVY_DIAGNOSTICS` is given.
fn listen(args: &mut Value) {
    const NAME: &str = "DOVY_DIAGNOSTICS";
    if std::env::var_os(NAME).is_some() {
        return;
    }
    match &mut args["env"] {
        Value::Object(env) => _ = env.entry(NAME).or_insert_with(|| json!("start")),
        Value::Array(env) => {
            if !env.iter().any(|v| v.as_str().is_some_and(|v| v.starts_with(NAME))) {
                env.push(json!(format!("{NAME}=start")));
            }
        }
        none => *none = json!({ NAME: "start" }),
    }
}

/// What lldb is told before a program is launched or attached to.
fn prepare_session(message: &mut Value) {
    let args = &mut message["arguments"];
    if !args.is_object() {
        *args = json!({});
    }
    let mut add = |name: &str, commands: Vec<String>| {
        let mut all: Vec<Value> = commands.into_iter().map(Value::String).collect();
        all.extend(args[name].as_array().into_iter().flatten().cloned());
        args[name] = Value::Array(all);
    };
    add("initCommands", INIT_COMMANDS.iter().map(|c| c.to_string()).chain(fiber_commands()).collect());
    if cfg!(unix) {
        add("preRunCommands", vec![crate::dap_profile::PASS_SIGNALS.into()]);
    }
}

/// The lldb plugin that lists parked fibers as threads (chapter 20.3).
const FIBERS_PLUGIN: &str = include_str!("dap_fibers.py");

/// The commands that load the fibers plugin: written to a file of
/// `dovy`'s own, since lldb loads such plugins from a path. Threads the
/// plugin does not list are lldb's own, so the carriers stay.
pub fn fiber_commands() -> Vec<String> {
    let dir = dovy_pkg::resolve::dovy_home().join("debug");
    let file = dir.join(format!("dovy_fibers_{}.py", env!("CARGO_PKG_VERSION").replace('.', "_")));
    let fresh = std::fs::read_to_string(&file).is_ok_and(|t| t == FIBERS_PLUGIN);
    if !fresh && (std::fs::create_dir_all(&dir).is_err() || std::fs::write(&file, FIBERS_PLUGIN).is_err()) {
        return Vec::new();
    }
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
        pgo: Vec::new(),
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
    crate::build(&args, true).map(|outputs| outputs[0].clone()).map_err(|f| match f {
        crate::Failure::Reported => "the program does not compile; see the errors in the output".to_string(),
        crate::Failure::Message(m) => m,
    })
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
