// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy dap`: the Debug Adapter Protocol for editors (chapter 20.2).
//!
//! Dovy binaries carry DWARF, so LLVM's `lldb-dap` already knows how to
//! run them, stop on lines, step and read variables. `dovy dap` stands in
//! front of it: it builds the program named in the `launch` request,
//! points the request at the executable, teaches lldb to show Dovy values
//! (strings as text), shows parked fibers as threads through an lldb
//! plugin (`dap_fibers.py`), and passes every other message through
//! unchanged. Logical stacks are added here as the runtime grows them.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// lldb commands run before the program starts: readable Dovy values.
const INIT_COMMANDS: &[&str] = &[
    // A string is UTF-8 bytes and a length, not terminated by zero.
    "type summary add --category dovy -x \"^String$\" --python-script \"p = valobj.GetChildMemberWithName('ptr').GetValueAsUnsigned(); n = valobj.GetChildMemberWithName('len').GetValueAsUnsigned(); e = lldb.SBError(); b = valobj.GetProcess().ReadMemory(p, n, e) if n else b''; return chr(34) + (b or b'').decode('utf-8', 'replace') + chr(34)\"",
    "type category enable dovy",
];

/// Run the adapter on standard input and output.
pub fn run() -> Result<(), String> {
    let adapter = find_lldb_dap()
        .ok_or("lldb-dap was not found; install LLVM's lldb (it ships lldb-dap), or set DOVY_LLDB_DAP to its path")?;
    let mut child = Command::new(&adapter)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", adapter.display()))?;
    let mut to_adapter = child.stdin.take().unwrap();
    let mut from_adapter = child.stdout.take().unwrap();

    // Messages from lldb-dap go to the editor unchanged. Both directions
    // write to the editor, so they share a lock on standard output.
    let out = std::sync::Arc::new(std::sync::Mutex::new(()));
    let out2 = out.clone();
    let pump = std::thread::spawn(move || {
        let mut buf = [0u8; 64 * 1024];
        loop {
            match from_adapter.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let _guard = out2.lock().unwrap();
                    let mut stdout = std::io::stdout().lock();
                    if stdout.write_all(&buf[..n]).and_then(|()| stdout.flush()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut input = BufReader::new(std::io::stdin().lock());
    while let Some(body) = read_message(&mut input)? {
        let mut message: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                forward(&mut to_adapter, &body)?;
                continue;
            }
        };
        if message["type"] == "request" && message["command"] == "launch" {
            if let Err(e) = prepare_launch(&mut message) {
                let _guard = out.lock().unwrap();
                reply_error(&message, &e)?;
                continue;
            }
            forward(&mut to_adapter, &serde_json::to_vec(&message).unwrap())?;
        } else {
            forward(&mut to_adapter, &body)?;
        }
    }
    drop(to_adapter);
    let _ = child.wait();
    let _ = pump.join();
    Ok(())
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
    if !is_executable {
        let path = match (&program, &cwd) {
            (Some(p), Some(c)) if p.is_relative() => Some(c.join(p)),
            (Some(p), _) => Some(p.clone()),
            (None, c) => c.clone(),
        };
        let exe = build_for_debugging(path.as_deref())?;
        args["program"] = json!(exe.display().to_string());
    }
    let mut commands: Vec<Value> = INIT_COMMANDS.iter().map(|c| json!(c)).collect();
    commands.extend(fiber_commands().into_iter().map(Value::String));
    if let Some(existing) = args["initCommands"].as_array() {
        commands.extend(existing.iter().cloned());
    }
    args["initCommands"] = Value::Array(commands);
    Ok(())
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
        output: None,
        cpu: None,
        explain: false,
        pgo: None,
        size_report: false,
        timings: false,
        sbom: None,
        provenance: false,
        cluster_manifest: false,
        group: None,
        package: None,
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
