// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy script-worker`: the full engine of `src/std/script` (chapter 31.10,
//! stage 2). A host that imports `script` starts one of these and sends
//! it requests, one JSON object a line, on its standard input; each answer
//! is one JSON line on its standard output.
//!
//! A script is checked by the compiler's own front end, so it has the
//! whole language and the messages of `dovy check`, then lowered to MIR,
//! which the reference interpreter of chapter 21.8 runs: no machine code is
//! made at run time (31.1). The worker keeps each checked program and runs
//! a call on it from its declarations, so a call keeps no state of the
//! last one (31.4).
//!
//! The host's API is a part the host writes (its types, and a class per
//! API whose static functions forward each call to the host), added at the
//! end of the script with the code that dispatches calls; the script's
//! own `import API` lines are blanked, so every line keeps its number in
//! diagnostics and traces. A call into the host is a printed line that
//! starts with a marker only this program knows: the worker sends it to
//! the host, and the answer is the next line the script's `readLine()`
//! reads.
//!
//! Requests:
//! - `{"op":"compile","name":N,"source":S,"api":A,"apis":[names],"allow":[packages]}`
//!   gives `{"id":I,"functions":[{"name","params":[types],"result"}]}`, or
//!   `{"error":TEXT}` with the diagnostics as `dovy check` prints them.
//! - `{"op":"call","id":I,"fn":F,"args":[JSON],"limits":L}` and
//!   `{"op":"run","id":I,"limits":L}` (the top-level statements) give
//!   `{"result":JSON?,"out":TEXT}` or `{"failure":TEXT,"kind":K,"out":TEXT}`,
//!   with `{"host":[api,fn,args...]}` sent while the call runs, each
//!   answered by `{"ok":JSON}` or `{"err":TEXT}`. `L` is
//!   `{"timeMs","depth","output","memory","tasks"}`; `K` is `failure`,
//!   `time`, `depth`, `output`, `memory`, `tasks` or `unsupported`.
//! - `{"op":"drop","id":I}` forgets a program.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dovy_syntax::ast::{self, AstNode};
use dovy_syntax::{SyntaxKind, SyntaxNode};
use serde_json::{Value, json};

/// A package's own name for its name under the root `dovy` (17.2): `text`
/// for `dovy.text`, `json` for `dovy.format.json`, `cache` for
/// `dovy.caching`. `Allow(packages = [...])` and [`NEVER`] list the own
/// names. The compact engine reads them the same way (`withoutRoot` in
/// `src/std/script/syntax.dovy`).
fn own_name(path: &str) -> &str {
    let Some(mut rest) = path.strip_prefix("dovy.") else { return path };
    for group in ["format.", "observe.", "ai.", "media."] {
        rest = rest.strip_prefix(group).unwrap_or(rest);
    }
    if rest == "caching" { "cache" } else { rest }
}

/// The packages a script may never import, whatever the host allows: they
/// reach the machine, which the sandbox cannot bound here (31.5).
const NEVER: &[&str] = &[
    "os",
    "fs",
    "net",
    "http",
    "sql",
    "python",
    "golang",
    "cluster",
    "grpc",
    "mail",
    "objectstore",
    "jupyter",
    "gpu",
    "memory",
    "term",
    "cli",
    "otel",
    "trace",
    "metrics",
    "log",
];

struct Compiled {
    program: dovy_mir::Program,
    marker: Vec<u8>,
    /// The path the script was checked at, and its name for the host.
    path: String,
    name: String,
    /// Lines past this one are the host's, not the script's.
    lines: usize,
}

pub fn run(cache: Option<&Path>) -> Result<(), String> {
    // Every call changes fibers only at polls, as in `dovy interpret`.
    dovy_mir::opt::poll_every_turn();
    let dir = std::env::temp_dir().join(format!("dovy-script-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    capture_into(&dir);
    let cache = cache.and_then(|c| std::fs::create_dir_all(c).ok().and_then(|()| c.canonicalize().ok()));
    let build = build_identity();
    // Nothing the worker does from here needs more than its folder and
    // the cache's.
    let mut writable = vec![dir.clone()];
    writable.extend(cache.clone());
    let confined = if std::env::var_os("DOVY_SCRIPT_UNCONFINED").is_some() {
        crate::confine::Confined::default()
    } else {
        crate::confine::confine(&writable)
    };
    let mut programs: HashMap<u64, Compiled> = HashMap::new();
    let mut next = 1u64;
    let stdin = std::io::stdin();
    loop {
        let mut line = String::new();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let Ok(req) = serde_json::from_str::<Value>(line.trim()) else {
            reply(&json!({"error": "the request is not JSON"}));
            continue;
        };
        let op = req["op"].as_str().unwrap_or("");
        let answer = match op {
            "compile" => match cached_compile(&req, &dir, next, cache.as_deref(), &build) {
                Ok((c, functions)) => {
                    let fast = fast_entries(&c, &functions);
                    programs.insert(next, c);
                    next += 1;
                    json!({"id": next - 1, "functions": functions, "fast": fast})
                }
                Err(text) => json!({"error": text}),
            },
            "call" | "run" => match programs.get(&req["id"].as_u64().unwrap_or(0)) {
                Some(c) => call(c, &req, op == "run"),
                None => json!({"failure": "the script is not loaded", "kind": "failure", "out": ""}),
            },
            "drop" => {
                programs.remove(&req["id"].as_u64().unwrap_or(0));
                json!({})
            }
            // What the operating system confines, and whether a socket, a
            // program or a file outside the folder is refused (for tests).
            "confinement" => json!({
                "seccomp": confined.seccomp,
                "landlock": confined.landlock,
                "sandbox": confined.sandbox,
                "socket": std::net::TcpListener::bind("127.0.0.1:0").is_err(),
                "exec": std::process::Command::new("/bin/sh").arg("-c").arg("true").output().is_err(),
                "write": req["outside"].as_str().is_some_and(|p| std::fs::write(p, "x").is_err()),
                "read": std::fs::read_to_string("/etc/hostname").is_ok() || !Path::new("/etc/hostname").exists(),
            }),
            _ => json!({"error": format!("unknown request `{op}`")}),
        };
        reply(&answer);
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// The in-process code of the script's functions the host may call whose
/// parameters and result are `Int`, `Bool` or `f64` (31.10).
fn fast_entries(c: &Compiled, functions: &Value) -> Value {
    let file = safe_name(&c.name);
    let scalar = |t: &str| t == "Int" || t == "Bool" || t == "f64";
    let mut entries: Vec<(String, u32)> = Vec::new();
    for f in functions.as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or("");
        let params = f["params"].as_array().cloned().unwrap_or_default();
        if !scalar(f["result"].as_str().unwrap_or("")) || !params.iter().all(|p| scalar(p.as_str().unwrap_or(""))) {
            continue;
        }
        let found = c.program.functions.iter().position(|m| {
            m.name == name
                && c.program
                    .files
                    .get(m.loc.file as usize)
                    .is_some_and(|s| Path::new(&s.display).file_name().is_some_and(|n| n.to_string_lossy() == file))
        });
        if let Some(i) = found {
            entries.push((name.to_string(), i as u32));
        }
    }
    crate::script_fast::fast_code(&c.program, &entries)
}

/// What tells this build of `dovy` from another: a program kept on disk
/// is read back only by the build that wrote it.
fn build_identity() -> String {
    let exe = std::env::current_exe().ok().and_then(|p| std::fs::metadata(p).ok());
    let stamp = exe.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!("{} {} {}", env!("CARGO_PKG_VERSION"), exe.map_or(0, |m| m.len()), stamp.map_or(0, |d| d.as_nanos()))
}

/// FNV-1a, 64 bits, over every part, each ended by a zero byte.
fn fnv(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.iter().chain(std::iter::once(&0u8)) {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

const CACHE_MAGIC: &[u8] = b"dovy-script-cache 2\n";

/// `compile`, reading the checked program from the cache folder when the
/// same script, API and grants were checked by this build before, and
/// writing it there when not. A script with errors is never kept. The file
/// holds what it was made from: two scripts can have the same hash.
fn cached_compile(
    req: &Value,
    dir: &Path,
    id: u64,
    cache: Option<&Path>,
    build: &str,
) -> Result<(Compiled, Value), String> {
    let Some(cache) = cache else { return compile(req, dir, id) };
    let text = |k: &str| req[k].to_string();
    let asked = [build.to_string(), text("name"), text("source"), text("api"), text("apis"), text("allow")].join("\n");
    let key = fnv(&[asked.as_bytes()]);
    let file = cache.join(format!("{key:016x}.mir"));
    if let Some(hit) = std::fs::read(&file).ok().and_then(|b| read_entry(&b, &asked)) {
        return Ok(hit);
    }
    let (c, functions) = compile(req, dir, id)?;
    let bytes = write_entry(&c, &functions, &asked);
    let tmp = cache.join(format!("{key:016x}.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok((c, functions))
}

fn write_entry(c: &Compiled, functions: &Value, asked: &str) -> Vec<u8> {
    let mut out = CACHE_MAGIC.to_vec();
    let lines = c.lines.to_string();
    let functions = functions.to_string();
    let program = c.program.to_bytes();
    for part in [
        &c.marker[..],
        c.path.as_bytes(),
        c.name.as_bytes(),
        lines.as_bytes(),
        functions.as_bytes(),
        &program,
        asked.as_bytes(),
    ] {
        out.extend_from_slice(&(part.len() as u64).to_le_bytes());
        out.extend_from_slice(part);
    }
    out
}

fn read_entry(bytes: &[u8], asked: &str) -> Option<(Compiled, Value)> {
    let mut rest = bytes.strip_prefix(CACHE_MAGIC)?;
    let mut parts: Vec<&[u8]> = Vec::new();
    for _ in 0..7 {
        let n = u64::from_le_bytes(rest.get(..8)?.try_into().ok()?) as usize;
        parts.push(rest.get(8..8 + n)?);
        rest = &rest[8 + n..];
    }
    if parts[6] != asked.as_bytes() {
        return None;
    }
    let s = |b: &[u8]| String::from_utf8(b.to_vec()).ok();
    let c = Compiled {
        program: dovy_mir::Program::from_bytes(parts[5])?,
        marker: parts[0].to_vec(),
        path: s(parts[1])?,
        name: s(parts[2])?,
        lines: s(parts[3])?.parse().ok()?,
    };
    let functions = serde_json::from_slice(parts[4]).ok()?;
    Some((c, functions))
}

fn reply(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// A top-level function the host may call: its name, the types of its
/// parameters and its result, as written.
struct Signature {
    name: String,
    params: Vec<String>,
    result: String,
    /// The line it is declared on, from 1.
    line: usize,
}

fn compile(req: &Value, dir: &Path, id: u64) -> Result<(Compiled, Value), String> {
    let name = req["name"].as_str().unwrap_or("script.dovy").to_string();
    let source = req["source"].as_str().unwrap_or("").replace("\r\n", "\n");
    let api_text = req["api"].as_str().unwrap_or("");
    let apis: Vec<&str> =
        req["apis"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let allow: Vec<&str> =
        req["allow"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();

    let parse = dovy_syntax::parse_snippet(&source);
    let file = parse.tree();
    let mut problems = String::new();
    let mut text = source.clone();
    let mut imported_json = false;
    let mut used_apis: Vec<&str> = Vec::new();
    let mut has_main = false;
    let mut has_statements = false;
    let mut sigs: Vec<Signature> = Vec::new();
    let src = crate::diag::Source { path: &name, text: &source };
    let mut refuse = |node: &SyntaxNode, message: String, help: Option<&str>| {
        problems.push_str(&crate::diag::render(&crate::diag::Diagnostic {
            source: &src,
            range: node.text_range(),
            message: &message,
            help,
        }));
    };
    for decl in file.decls() {
        let kind = decl.kind();
        if kind == SyntaxKind::IMPORT {
            if ast::ForeignImport::of(&decl).is_some() {
                refuse(&decl, "a script cannot import code of another language".into(), None);
                continue;
            }
            let path = decl.children().find(|n| n.kind() == SyntaxKind::PATH).map(|p| p.text().to_string());
            // A file of the site is read before the check (31.11): one left
            // here has a path computed when the page runs.
            if path.as_deref().is_none_or(|p| p.trim().is_empty()) {
                refuse(
                    &decl,
                    "an import names a package, or a file of the site written out in quotes".into(),
                    Some(
                        "write the file's path whole, `import \"lib/menu.dovy\"`: it cannot be computed when the page runs",
                    ),
                );
                continue;
            }
            let path = own_name(path.as_deref().unwrap_or("").trim());
            let first = path.split('.').next().unwrap_or("").trim().to_string();
            if apis.contains(&first.as_str()) {
                used_apis.extend(apis.iter().filter(|a| **a == first));
                // Blank the line, keeping its length and the lines after.
                let r = decl.text_range();
                let (s, e) = (usize::from(r.start()), usize::from(r.end()));
                let blank: String = source[s..e].chars().map(|c| if c == '\n' { '\n' } else { ' ' }).collect();
                text.replace_range(s..e, &blank);
            } else if path == "json" {
                imported_json = allow.contains(&"json");
                if !imported_json {
                    refuse(
                        &decl,
                        "the host does not allow `json`".into(),
                        Some("the host lists what scripts may import in `Allow(packages = [...])`"),
                    );
                }
            } else if NEVER.contains(&first.as_str()) {
                refuse(&decl, format!("a script cannot import `{first}`"), None);
            } else if !allow.contains(&first.as_str()) {
                refuse(
                    &decl,
                    format!("the host does not allow `{first}`"),
                    Some("the host lists what scripts may import in `Allow(packages = [...])`"),
                );
            }
            continue;
        }
        if kind == SyntaxKind::FUN_DECL {
            let Some(f) = ast::FunDecl::cast(decl.clone()) else { continue };
            let fname = f.name().map(|n| n.text()).unwrap_or_default();
            if fname == "main" {
                has_main = true;
            }
            if f.has_receiver() || f.has_type_params() || fname.starts_with("__dovy") {
                continue;
            }
            let mut params = Vec::new();
            let mut ok = true;
            for p in f.param_list().iter().flat_map(|l| l.params().collect::<Vec<_>>()) {
                let ty = p.syntax().children().find(|n| format!("{:?}", n.kind()).ends_with("_TYPE"));
                match ty {
                    Some(t) => params.push(t.text().to_string()),
                    None => ok = false,
                }
            }
            let result = f
                .ret_type()
                .and_then(|r| r.syntax().children().find(|n| format!("{:?}", n.kind()).ends_with("_TYPE")))
                .map(|t| t.text().to_string())
                .unwrap_or_else(|| "Unit".into());
            // A function whose result is inferred from its expression body
            // is called, but its result is not given back.
            let inferred = f.ret_type().is_none() && f.body().and_then(|b| b.expr()).is_some();
            if ok {
                let at = usize::from(decl.text_range().start()).min(source.len());
                let line = source[..at].matches('\n').count() + 1;
                sigs.push(Signature { name: fname, params, result: if inferred { "?".into() } else { result }, line });
            }
            continue;
        }
        let item = format!("{kind:?}").ends_with("_DECL") && kind != SyntaxKind::LET_DECL;
        let lazy = kind == SyntaxKind::LET_DECL && decl.text().to_string().trim_start().starts_with("lazy");
        if !item && !lazy {
            has_statements = true;
        }
    }
    for t in parse.syntax().descendants_with_tokens().filter_map(|e| e.into_token()) {
        if t.kind() == SyntaxKind::UNSAFE_KW {
            let node = t.parent().unwrap_or_else(|| parse.syntax());
            refuse(&node, "a script cannot use `unsafe`".into(), None);
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }

    let nonce = format!(
        "{:x}{:x}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64
            ^ id
    );
    let marker = format!("\u{1}{nonce}");
    let original_lines = source.lines().count().max(1);

    // The functions whose wrapper did not check (a parameter or result
    // that does not cross as JSON) are left out, and the check runs again.
    let mut left_out: Vec<String> = Vec::new();
    // Functions with an inferred result whose value does not cross as
    // JSON: called for what they do, giving null.
    let mut as_unit: Vec<String> = Vec::new();
    loop {
        let callable: Vec<&Signature> = sigs.iter().filter(|s| !left_out.contains(&s.name)).collect();
        let mut full = text.clone();
        if !full.ends_with('\n') {
            full.push('\n');
        }
        // Generated lines start here; a diagnostic past it names one of them.
        let generated_from = full.lines().count() + 1;
        let mut arms: Vec<(usize, String)> = Vec::new();
        let mut g = String::new();
        g.push_str("// Added by the script host (chapter 31.10).\n");
        if !has_main && !has_statements {
            g.push_str("fun main() {\n}\n");
        }
        g.push_str(api_text);
        if !api_text.ends_with('\n') {
            g.push('\n');
        }
        // A part of the API the script did not import is not reachable.
        let _ = &used_apis;
        g.push_str(&format!(
            "fun __dovyHost(api: String, name: String, args: List<String>): String {{\n    var all: List<String> = [api, name]\n    for x in args {{\n        all.add(x)\n    }}\n    print(\"\\u{{1}}{nonce}H\" + json.encode(all))\n    let r = readLine() ?? fail(\"the host did not answer\")\n    if r.startsWith(\"!\") {{\n        fail(r.drop(1))\n    }}\n    return r.drop(1)\n}}\n"
        ));
        g.push_str(&format!("fun __dovyResult(text: String) {{\n    print(\"\\u{{1}}{nonce}R\" + text)\n}}\n"));
        g.push_str("fun __dovyCall() {\n    let a = json.decode<List<String>>(readLine() ?? \"\").ok() ?? fail(\"the call was not understood\")\n    match a[0] {\n");
        for s in &callable {
            let args: Vec<String> = s
                .params
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    format!(
                        "json.decode<{t}>(a[{}]).ok() ?? fail(\"argument {} of `{}` is not a `{}`\")",
                        i + 1,
                        i + 1,
                        s.name,
                        t.replace('"', "")
                    )
                })
                .collect();
            let call = format!("{}({})", s.name, args.join(", "));
            let line = generated_from + g.lines().count();
            let arm = if s.result == "Unit" || (s.result == "?" && as_unit.contains(&s.name)) {
                format!(
                    "        \"{}\" -> {{\n            {call}\n            __dovyResult(\"null\")\n        }}\n",
                    s.name
                )
            } else if s.result.starts_with("Result<") {
                format!(
                    "        \"{}\" -> match {call} {{\n            Ok(v) -> __dovyResult(\"[\\\"Ok\\\",\" + json.encode(v) + \"]\")\n            Err(e) -> __dovyResult(\"[\\\"Err\\\",\" + json.encode(\"$e\") + \"]\")\n        }}\n",
                    s.name
                )
            } else {
                format!("        \"{}\" -> __dovyResult(json.encode({call}))\n", s.name)
            };
            let lines = arm.lines().count();
            g.push_str(&arm);
            arms.push((line, s.name.clone()));
            arms.push((line + lines - 1, s.name.clone()));
        }
        g.push_str("        else -> fail(\"the script has no function `${a[0]}` the host can call\")\n    }\n}\n");
        if !imported_json {
            g.push_str("import json\n");
        }
        full.push_str(&g);

        let path = dir.join(safe_name(&name));
        std::fs::write(&path, &full).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        capture_reset();
        match crate::frontend(Some(&path), dir) {
            Ok((_, program)) => {
                let functions: Vec<Value> = callable
                    .iter()
                    .map(|s| {
                        let result = if as_unit.contains(&s.name) { "Unit" } else { s.result.as_str() };
                        json!({"name": s.name, "params": s.params, "result": result, "line": s.line})
                    })
                    .collect();
                let c = Compiled {
                    program,
                    marker: marker.into_bytes(),
                    path: path.display().to_string(),
                    name,
                    lines: original_lines,
                };
                return Ok((c, Value::Array(functions)));
            }
            Err(_) => {
                let text = diagnostics(&path, dir);
                // Which generated arms the errors are in.
                let mut bad: Vec<String> = Vec::new();
                let mut user_errors = false;
                for l in text.lines() {
                    let Some(rest) = l.trim_start().strip_prefix("--> ") else { continue };
                    // An error inside the standard library is what a
                    // generated arm's `json.decode<T>` or `json.encode`
                    // expands to for a type that does not cross as JSON
                    // (a trait object, a function): the arm's own error,
                    // reported with it, says which function to leave out.
                    // One a script causes has an error at the script's
                    // line too.
                    if rest.starts_with("<std>") {
                        continue;
                    }
                    let n: usize = rest.rsplit(':').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                    if n == 0 || n < generated_from || !rest.starts_with(&safe_name(&name)) {
                        user_errors = true;
                        continue;
                    }
                    let near = arms.iter().rev().find(|(at, _)| *at <= n).map(|(_, f)| f.clone());
                    match near {
                        Some(f) if n < arms.last().map_or(0, |a| a.0 + 1) => bad.push(f),
                        _ => user_errors = true,
                    }
                }
                if user_errors || bad.is_empty() {
                    let shown = keep_user_lines(&text, generated_from);
                    return Err(shown.replace(&format!("--> {}:", safe_name(&name)), &format!("--> {name}:")));
                }
                for f in bad {
                    let inferred = sigs.iter().any(|s| s.name == f && s.result == "?");
                    if inferred && !as_unit.contains(&f) {
                        as_unit.push(f);
                    } else if !left_out.contains(&f) {
                        left_out.push(f);
                    }
                }
            }
        }
    }
}

/// Where the front end's diagnostics go: the worker points its standard
/// error at a file of its folder, so that it reads them back without
/// starting `dovy check`, which the confinement would refuse and
/// `dovy-script-worker` does not have.
#[cfg(any(unix, windows))]
static CAPTURE: std::sync::OnceLock<(std::fs::File, PathBuf)> = std::sync::OnceLock::new();

#[cfg(any(unix, windows))]
fn capture_into(dir: &Path) {
    let path = dir.join("diagnostics.txt");
    let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(true).read(true).write(true).open(&path) else {
        return;
    };
    if !becomes_stderr(&file) {
        return;
    }
    // SAFETY: set before any thread starts.
    unsafe { std::env::set_var("NO_COLOR", "1") };
    let _ = CAPTURE.set((file, path));
}

#[cfg(unix)]
fn becomes_stderr(file: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: standard error becomes a copy of a descriptor that stays
    // open as long as the worker.
    unsafe { libc::dup2(file.as_raw_fd(), 2) >= 0 }
}

#[cfg(windows)]
fn becomes_stderr(file: &std::fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    // SAFETY: the handle stays open as long as the worker. `eprint!` asks
    // for the standard error's handle at each write.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, file.as_raw_handle().cast()) != 0 }
}

#[cfg(not(any(unix, windows)))]
fn capture_into(_dir: &Path) {}

#[cfg(any(unix, windows))]
fn capture_reset() {
    use std::io::Seek;
    if let Some((file, _)) = CAPTURE.get() {
        let _ = file.set_len(0);
        let _ = (&*file).seek(std::io::SeekFrom::Start(0));
    }
}

#[cfg(not(any(unix, windows)))]
fn capture_reset() {}

/// The diagnostics of the file, as `dovy check` prints them.
fn diagnostics(path: &Path, dir: &Path) -> String {
    #[cfg(any(unix, windows))]
    if let Some((_, at)) = CAPTURE.get() {
        let text = std::fs::read_to_string(at).unwrap_or_default();
        let folder = format!("{}{}", dir.display(), std::path::MAIN_SEPARATOR);
        return text.replace(&folder, "").replace(&folder.replace('\\', "/"), "");
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("dovy"));
    let out = std::process::Command::new(exe)
        .arg("check")
        .arg(path.file_name().unwrap_or_default())
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stderr).into_owned(),
        Err(e) => format!("error: cannot check the script: {e}\n"),
    }
}

/// The errors of a check, without the closing count, without the
/// warnings, which a script's host has no use for, and without the errors
/// in the code the host added when the script has its own.
fn keep_user_lines(text: &str, generated_from: usize) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let mut keep = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with("error: could not compile") {
            keep = false;
            continue;
        }
        if line.starts_with("error") {
            keep = true;
            blocks.push(String::new());
        } else if line.starts_with("warning") {
            keep = false;
        }
        if keep && let Some(b) = blocks.last_mut() {
            b.push_str(line);
        }
    }
    let line_of = |b: &str| -> usize {
        b.lines()
            .find_map(|l| l.trim_start().strip_prefix("--> "))
            .and_then(|r| r.rsplit(':').nth(1))
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    let own: Vec<&String> = blocks.iter().filter(|b| line_of(b) < generated_from).collect();
    if own.is_empty() { blocks.concat() } else { own.into_iter().map(String::as_str).collect() }
}

fn safe_name(name: &str) -> String {
    let base = Path::new(name).file_name().and_then(|n| n.to_str()).unwrap_or("script.dovy");
    let mut s: String =
        base.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    if !s.ends_with(".dovy") {
        s.push_str(".dovy");
    }
    s
}

fn call(c: &Compiled, req: &Value, top: bool) -> Value {
    let limits = &req["limits"];
    let time_ms = limits["timeMs"].as_u64().unwrap_or(1000);
    let depth = limits["depth"].as_u64().unwrap_or(200) as usize;
    let output = limits["output"].as_u64().unwrap_or(8 << 20) as usize;
    let memory = limits["memory"].as_u64().unwrap_or(64 << 20) as usize;
    let tasks = limits["tasks"].as_u64().unwrap_or(8) as usize;
    let result: Arc<std::sync::Mutex<Option<String>>> = Arc::new(std::sync::Mutex::new(None));
    let keep = result.clone();
    let host = move |payload: &[u8]| -> Vec<u8> {
        let text = String::from_utf8_lossy(payload);
        match text.as_bytes().first() {
            Some(b'R') => {
                *keep.lock().unwrap() = Some(text[1..].to_string());
                Vec::new()
            }
            Some(b'H') => {
                let call: Value = serde_json::from_str(&text[1..]).unwrap_or(Value::Null);
                reply(&json!({ "host": call }));
                let mut line = String::new();
                if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
                    return b"!the host closed the channel".to_vec();
                }
                let answer: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                if let Some(ok) = answer["ok"].as_str() {
                    format!("={ok}").into_bytes()
                } else {
                    format!("!{}", answer["err"].as_str().unwrap_or("the host function failed")).into_bytes()
                }
            }
            _ => Vec::new(),
        }
    };
    let input = if top {
        Vec::new()
    } else {
        let mut v = vec![Value::String(req["fn"].as_str().unwrap_or("").to_string())];
        for a in req["args"].as_array().into_iter().flatten() {
            v.push(Value::String(a.as_str().unwrap_or("null").to_string()));
        }
        let mut s = Value::Array(v).to_string();
        s.push('\n');
        s.into_bytes()
    };
    let start = std::time::Instant::now();
    let options = dovy_interp::Options {
        args: &["script".to_string()],
        stdin: dovy_interp::Input::Bytes(&input),
        steps: u64::MAX,
        check_leaks: false,
        schedule_seed: None,
        script: Some(dovy_interp::ScriptRun {
            marker: c.marker.clone(),
            host: Arc::new(host),
            deadline: Some(start + std::time::Duration::from_millis(time_ms)),
            // The wrapper and the prelude's own calls are not the script's.
            depth: depth + 24,
            output,
            // The arguments and the result, as JSON, are the wrapper's.
            memory: memory + (4 << 20),
            tasks,
            entry: if top { None } else { Some("__dovyCall".into()) },
        }),
    };
    match dovy_interp::run(&c.program, &options) {
        Ok(outcome) => {
            let out = String::from_utf8_lossy(&outcome.stdout).into_owned();
            if outcome.status != 0 {
                let text = String::from_utf8_lossy(&outcome.stderr).replace(&c.path, &c.name);
                // The frames of the code the host added are not the script's.
                let theirs = |l: &&str| -> bool {
                    let Some(at) = l.trim_start().strip_prefix("at ") else { return true };
                    let line = at.rsplit(':').next().and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
                    !at.contains("__dovy") && (line <= c.lines || !at.contains(&c.name))
                };
                let text: Vec<&str> = text.lines().filter(theirs).collect();
                return json!({"failure": text.join("\n"), "kind": "failure", "out": out});
            }
            let r = result.lock().unwrap().clone();
            json!({"result": r, "out": out})
        }
        Err(dovy_interp::Error::Limit(what)) => {
            json!({"failure": format!("the script reached its {what} limit"), "kind": what, "out": ""})
        }
        Err(dovy_interp::Error::TooLong) => {
            json!({"failure": "the script reached its time limit", "kind": "time", "out": ""})
        }
        Err(e) => json!({"failure": e.to_string(), "kind": "unsupported", "out": ""}),
    }
}

/// `dovy check DIR` for a folder of scripts (31.7): its `script.toml`
/// names the API file (`[script] api = "crm-v2.dovyi"`) and the packages
/// it allows (`allow = [...]`); every `.dovy` file of the folder but
/// `stubs.dovy` is checked against them as the full engine checks a
/// script. Prints the problems; false when there are any.
pub fn check_folder(dir: &Path) -> Result<bool, String> {
    let manifest = dir.join("script.toml");
    let text = std::fs::read_to_string(&manifest).map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let table: toml::Table = text.parse().map_err(|e| format!("{}: {e}", manifest.display()))?;
    let script = table.get("script").and_then(|v| v.as_table()).cloned().unwrap_or_default();
    let allow: Vec<String> = script
        .get("allow")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let (api, apis) = match script.get("api").and_then(|v| v.as_str()) {
        Some(file) => {
            let path = dir.join(file);
            let decls = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            api_from_declarations(&decls)
        }
        None => (String::new(), Vec::new()),
    };
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "dovy") && p.file_name().is_some_and(|n| n != "stubs.dovy"))
        .collect();
    files.sort();
    // The worker checks each one, so that only its answer is printed.
    let exe = std::env::current_exe().map_err(|e| format!("the `dovy` command: {e}"))?;
    let mut child = std::process::Command::new(exe)
        .arg("script-worker")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start the script worker: {e}"))?;
    let mut to = child.stdin.take().ok_or("the script worker's input")?;
    let mut from = std::io::BufReader::new(child.stdout.take().ok_or("the script worker's output")?);
    let mut clean = true;
    for file in &files {
        let source = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let req = json!({"op": "compile", "name": name, "source": source, "api": api, "apis": apis, "allow": allow});
        writeln!(to, "{req}").map_err(|e| format!("the script worker: {e}"))?;
        let mut line = String::new();
        std::io::BufRead::read_line(&mut from, &mut line).map_err(|e| format!("the script worker: {e}"))?;
        let answer: Value =
            serde_json::from_str(line.trim()).map_err(|_| format!("the script worker answered `{line}`"))?;
        if let Some(problems) = answer["error"].as_str() {
            clean = false;
            eprint!("{problems}");
            if !problems.ends_with('\n') {
                eprintln!();
            }
        } else if let Some(id) = answer["id"].as_u64() {
            let _ = writeln!(to, "{}", json!({"op": "drop", "id": id}));
            let mut ack = String::new();
            let _ = std::io::BufRead::read_line(&mut from, &mut ack);
        }
    }
    drop(to);
    let _ = child.wait();
    if clean {
        println!("{} script{} checked against {}", files.len(), if files.len() == 1 { "" } else { "s" }, {
            script.get("api").and_then(|v| v.as_str()).unwrap_or("no API")
        });
    }
    Ok(clean)
}

/// The API of a `.dovyi` file as the host sends it to the worker: its
/// values and enums as written, and each trait (an API, by the name scripts
/// import) as a class of static functions that only check, since nothing
/// answers them.
fn api_from_declarations(decls: &str) -> (String, Vec<String>) {
    let parse = dovy_syntax::parse(decls);
    let mut out = String::new();
    let mut apis = Vec::new();
    for decl in parse.tree().decls() {
        if decl.kind() != dovy_syntax::SyntaxKind::TRAIT_DECL {
            out.push_str(&decl.text().to_string());
            out.push('\n');
            continue;
        }
        let Some(name) = decl.children().find(|n| n.kind() == dovy_syntax::SyntaxKind::NAME) else { continue };
        let name = name.text().to_string().trim().to_string();
        out.push_str(&format!("class {name} {{\n"));
        let body = decl.children().find(|n| n.kind() == dovy_syntax::SyntaxKind::BODY);
        for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == dovy_syntax::SyntaxKind::FUN_DECL) {
            // The signature without its documentation.
            let sig: String = fun
                .children_with_tokens()
                .filter(|e| {
                    e.kind() != dovy_syntax::SyntaxKind::COMMENT && e.kind() != dovy_syntax::SyntaxKind::DOC_COMMENT
                })
                .map(|e| e.to_string())
                .collect::<String>()
                .trim()
                .to_string();
            out.push_str(&format!(
                "    pub static {sig} {{\n        fail(\"`{name}` is answered by the host\")\n    }}\n"
            ));
        }
        out.push_str("}\n");
        apis.push(name);
    }
    (out, apis)
}
