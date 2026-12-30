// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy script-worker`: the full engine of `std/script` (chapter 31.10,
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
//!   With `"component":true` the answer has the script as the program of a
//!   WebAssembly component too (31.8): `program`, `file` and `lines`.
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

/// Something of a script its sandbox refuses.
pub struct Refusal {
    pub range: dovy_syntax::TextRange,
    pub message: String,
    pub help: Option<&'static str>,
}

impl Refusal {
    pub fn render(&self, source: &crate::diag::Source) -> String {
        crate::diag::render(&crate::diag::Diagnostic {
            source,
            range: self.range,
            message: &self.message,
            help: self.help,
        })
    }
}

/// What the imports of a script ask for.
#[derive(Default)]
pub struct Imports {
    pub refused: Vec<Refusal>,
    /// The imports of the host's API: the compiler finds no such package.
    pub blank: Vec<dovy_syntax::TextRange>,
    pub json: bool,
}

/// `text` as blanks, its lines kept.
pub fn blanked(text: &str) -> String {
    text.chars().map(|c| if c == '\n' { "\n".into() } else { " ".repeat(c.len_utf8()) }).collect()
}

/// Checks a script's imports against what the host serves and allows, and
/// that it holds no `unsafe` (31.5).
pub fn imports(file: &ast::SourceFile, apis: &[&str], allow: &[&str]) -> Imports {
    const LISTS: &str = "the host lists what scripts may import in `Allow(packages = [...])`";
    let mut out = Imports::default();
    for decl in file.decls().filter(|d| d.kind() == SyntaxKind::IMPORT) {
        let range = decl.text_range();
        let mut refuse = |message: String, help: Option<&'static str>| {
            out.refused.push(Refusal { range, message, help });
        };
        if ast::ForeignImport::of(&decl).is_some() {
            refuse("a script cannot import code of another language".into(), None);
            continue;
        }
        let path = decl.children().find(|n| n.kind() == SyntaxKind::PATH).map(|p| p.text().to_string());
        // A file of the site is read before the check (31.11): one left
        // here has a path computed when the page runs.
        if path.as_deref().is_none_or(|p| p.trim().is_empty()) {
            refuse(
                "an import names a package, or a file of the site written out in quotes".into(),
                Some(
                    "write the file's path whole, `import \"lib/menu.dovy\"`: it cannot be computed when the page runs",
                ),
            );
            continue;
        }
        let first = path.as_deref().unwrap_or("").split('.').next().unwrap_or("").trim().to_string();
        if apis.contains(&first.as_str()) {
            out.blank.push(range);
        } else if first == "json" && path.as_deref() == Some("json") {
            if allow.contains(&"json") {
                // `import json.{JsonValue}` or `import json as j` does not
                // name the package itself.
                let written = decl.text().to_string();
                out.json |= written.trim_start_matches("import").trim() == "json";
            } else {
                refuse("the host does not allow `json`".into(), Some(LISTS));
            }
        } else if NEVER.contains(&first.as_str()) {
            refuse(format!("a script cannot import `{first}`"), None);
        } else if !allow.contains(&first.as_str()) {
            refuse(format!("the host does not allow `{first}`"), Some(LISTS));
        }
    }
    for t in file.syntax().descendants_with_tokens().filter_map(|e| e.into_token()) {
        if t.kind() == SyntaxKind::UNSAFE_KW {
            let range = t.parent().map_or(t.text_range(), |p| p.text_range());
            out.refused.push(Refusal { range, message: "a script cannot use `unsafe`".into(), help: None });
        }
    }
    out
}

struct Compiled {
    program: dovy_mir::Program,
    marker: Vec<u8>,
    /// The path the script was checked at, and its name for the host.
    path: String,
    name: String,
    /// Lines past this one are the host's, not the script's.
    lines: usize,
    /// The request, for a script without the function that takes a call's
    /// arguments as JSON: a call loads it again with it.
    plain: Option<Value>,
    /// The script with the code of a component around it, when asked for.
    component: Option<String>,
}

pub fn run(cache: Option<&Path>) -> Result<(), String> {
    // Every call changes fibers only at polls, as in `dovy interpret`.
    dovy_mir::opt::poll_every_turn();
    let temp = std::env::temp_dir();
    remove_left(&temp);
    let dir = temp.join(format!("dovy-script-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let held = hold(&dir);
    // By its real name, as the system gives the current folder: with one
    // that goes through a link (macOS), paths would be shown whole.
    let dir = if cfg!(unix) { dir.canonicalize().unwrap_or(dir) } else { dir };
    capture_into(&dir);
    let cache = cache.and_then(|c| std::fs::create_dir_all(c).ok().and_then(|()| c.canonicalize().ok()));
    // From inside the folder, a script's path is its name alone: what its
    // diagnostics and traces show.
    std::env::set_current_dir(&dir).map_err(|e| format!("cannot enter {}: {e}", dir.display()))?;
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
                    programs.insert(next, c);
                    next += 1;
                    let mut answer = json!({"id": next - 1});
                    if for_host(&req) {
                        answer["machine"] = machine(&programs[&(next - 1)], &functions, &req["plain"], &dir);
                        if req["built"] == true {
                            answer["machine"]["built"] = true.into();
                        }
                    }
                    if let Some(text) = &programs[&(next - 1)].component {
                        answer["program"] = text.as_str().into();
                        answer["file"] = programs[&(next - 1)].path.as_str().into();
                        answer["lines"] = programs[&(next - 1)].lines.into();
                    }
                    answer["functions"] = functions;
                    answer
                }
                Err(text) => json!({"error": text}),
            },
            "call" | "run" => match with_json(&mut programs, &req, op == "run", &dir) {
                Some(Ok(c)) => call(c, &req, op == "run"),
                Some(Err(text)) => json!({"failure": text, "kind": "failure", "out": ""}),
                None => json!({"failure": "the script is not loaded", "kind": "failure", "out": ""}),
            },
            "drop" => {
                programs.remove(&req["id"].as_u64().unwrap_or(0));
                json!({})
            }
            // What the operating system confines, and whether a socket, a
            // program or a file outside the folder is refused, and how many
            // scripts were checked again whole (for tests).
            "confinement" => json!({
                "wholeChecks": WHOLE_CHECKS.load(std::sync::atomic::Ordering::Relaxed),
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
    // A confined worker may not remove its folder: the next one does.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    if !confined.landlock && !confined.sandbox {
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(())
}

/// Marks a worker's folder as in use while the file is open. It gets its
/// name once it is locked, so nobody finds it unlocked before.
fn hold(dir: &Path) -> Option<std::fs::File> {
    let new = dir.join("lock.new");
    let file = std::fs::File::create(&new).ok()?;
    file.try_lock().ok()?;
    std::fs::rename(&new, dir.join("lock")).ok()?;
    Some(file)
}

/// Removes the folders of workers that have ended: one that is stopped by
/// its host, or that the system confines, leaves its own.
fn remove_left(temp: &Path) {
    for e in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = e.file_name();
        let number = name.to_str().and_then(|n| n.strip_prefix("dovy-script-"));
        if !number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let Ok(file) = std::fs::File::open(e.path().join("lock")) else { continue };
        if file.try_lock().is_ok() {
            drop(file);
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The loaded script that `req` calls, loaded again with the function that
/// takes a call's arguments when it was left out.
fn with_json<'a>(
    programs: &'a mut HashMap<u64, Compiled>,
    req: &Value,
    top: bool,
    dir: &Path,
) -> Option<Result<&'a Compiled, String>> {
    let id = req["id"].as_u64().unwrap_or(0);
    let c = programs.get_mut(&id)?;
    if !top && let Some(mut again) = c.plain.take() {
        again["keep"] = true.into();
        match compile(&again, dir, id) {
            Ok((with, _)) => *c = with,
            Err(text) => return Some(Err(text)),
        }
    }
    Some(Ok(c))
}

/// The whole program for the host's process, with what a call needs to
/// read its answer (`machine.dovy`).
fn machine(c: &Compiled, functions: &Value, plain: &Value, dir: &Path) -> Value {
    // The host's functions of plain values, called without their JSON.
    let mut hosts = Vec::new();
    let mut hosted = Vec::new();
    for name in plain.as_array().into_iter().flatten().filter_map(Value::as_str) {
        if let Some(i) = c.program.functions.iter().position(|f| f.name == name && f.loc.line as usize > c.lines) {
            hosts.push(i);
            hosted.push(name);
        }
    }
    let entries = entries(c, functions);
    let from: Vec<usize> =
        entries.as_object().into_iter().flatten().filter_map(|(_, i)| Some(i.as_u64()? as usize)).collect();
    // `__dovyCall` reads arguments as JSON: only the functions the host
    // cannot enter directly need it.
    let json = functions.as_array().is_some_and(|all| all.len() > from.len());
    let mut v = crate::script_machine::machine_code(&c.program, &hosts, &from, json);
    v["hosted"] = hosted.into();
    v["files"] =
        v["files"].as_str().unwrap_or("").replace(&c.path, &c.name).replace(&*dir.to_string_lossy(), "").into();
    v["marker"] = String::from_utf8_lossy(&c.marker).into();
    v["lines"] = c.lines.into();
    v["entries"] = entries;
    v
}

/// The types of the values the host's process hands over as they are.
const PLAIN: [&str; 4] = ["Int", "Bool", "f64", "String"];

/// The script's functions the host may call whose parameters and result are
/// of `PLAIN`, by their number: the host's process
/// calls them with the values themselves (31.10).
fn entries(c: &Compiled, functions: &Value) -> Value {
    use dovy_mir::{MTy, STRING};
    let file = safe_name(&c.name);
    let kind = |t: &Value| {
        Some(match t.as_str()? {
            "Int" => MTy::I64,
            "Bool" => MTy::I8,
            "f64" => MTy::F64,
            "String" => MTy::Agg(STRING),
            _ => return None,
        })
    };
    let mut out = serde_json::Map::new();
    for f in functions.as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or("");
        let params: Option<Vec<MTy>> = f["params"].as_array().into_iter().flatten().map(kind).collect();
        let (Some(params), Some(result)) = (params, kind(&f["result"])) else { continue };
        let found = c.program.functions.iter().position(|m| {
            m.name == name
                && m.ret == Some(result)
                && m.params.iter().map(|l| m.locals[l.0 as usize]).eq(params.iter().copied())
                && c.program
                    .files
                    .get(m.loc.file as usize)
                    .is_some_and(|s| Path::new(&s.display).file_name().is_some_and(|n| n.to_string_lossy() == file))
        });
        if let Some(i) = found {
            out.insert(name.to_string(), i.into());
        }
    }
    out.into()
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

/// The marker of a built script: the same for the same source, and no text
/// that the source can hold, since each change of the source changes it. The
/// host replaces it wherever it stands in the program, so a script that held
/// it would be given the host's own.
fn built_nonce(source: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let part = |n: u8| {
        let mut h = DefaultHasher::new();
        (n, source).hash(&mut h);
        h.finish()
    };
    format!("{:07x}{:016x}", part(0) & 0x0fff_ffff, part(1))
}

const CACHE_MAGIC: &[u8] = b"dovy-script-cache 2\n";

/// Whether the host's process runs the script: a request that says `keep`
/// only loads it here, for a call that process cannot run.
fn for_host(req: &Value) -> bool {
    req["machine"].as_i64() == Some(crate::script_machine::VERSION) && req["keep"] != true
}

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
    let Some(cache) = cache.filter(|_| req["built"] != true && req["component"] != true) else {
        return compile(req, dir, id);
    };
    let text = |k: &str| req[k].to_string();
    let asked = [build.to_string(), text("name"), text("source"), text("api"), text("apis"), text("allow")].join("\n");
    let key = fnv(&[asked.as_bytes()]);
    let file = cache.join(format!("{key:016x}.mir"));
    if let Some(hit) = std::fs::read(&file).ok().and_then(|b| read_entry(&b, &asked)) {
        return Ok(hit);
    }
    let (c, functions) = compile(req, dir, id)?;
    // The host's process keeps what it runs itself; the worker's part is
    // kept once a call has needed the worker.
    if for_host(req) {
        return Ok((c, functions));
    }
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
        plain: None,
        component: None,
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

/// How the generated code asks the host, and gives it a call's result: by
/// lines that begin with a marker, or, in a component, by its import and the
/// result of its export.
fn host_call(nonce: &str) -> String {
    format!(
        "fun __dovyHost(api: String, name: String, args: List<String>): String {{\n    var all: List<String> = [api, name]\n    for x in args {{\n        all.add(x)\n    }}\n    print(\"\\u{{1}}{nonce}H\" + json.encode(all))\n    let r = readLine() ?? fail(\"the host did not answer\")\n    if r.startsWith(\"!\") {{\n        fail(r.drop(1))\n    }}\n    return r.drop(1)\n}}\n"
    )
}

fn result_call(nonce: &str) -> String {
    format!("fun __dovyResult(text: String) {{\n    print(\"\\u{{1}}{nonce}R\" + text)\n}}\n")
}

const CALL_HEAD: &str = "fun __dovyCall() {\n    let a = json.decode<List<String>>(readLine() ?? \"\").ok() ?? fail(\"the call was not understood\")\n    match a[0] {\n";
const COMPONENT_HEAD: &str = "@Export(\"#call\")\npub fun __dovyCall(request: String): String {\n    let a = json.decode<List<String>>(request).ok() ?? fail(\"the call was not understood\")\n    return match a[0] {\n";
const COMPONENT_HOST: &str = "fun __dovyHost(api: String, name: String, args: List<String>): String {\n    var all: List<String> = [api, name]\n    for x in args {\n        all.add(x)\n    }\n    let r = __dovyApi.call(json.encode(all))\n    if r.startsWith(\"!\") {\n        fail(r.drop(1))\n    }\n    return r.drop(1)\n}\n";

fn compile(req: &Value, dir: &Path, id: u64) -> Result<(Compiled, Value), String> {
    let name = req["name"].as_str().unwrap_or("script.dovy").to_string();
    let source = req["source"].as_str().unwrap_or("").replace("\r\n", "\n");
    let api_text = req["api"].as_str().unwrap_or("");
    let apis: Vec<&str> =
        req["apis"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let allow: Vec<&str> =
        req["allow"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();

    // The lines of the script itself: after them come the files it imports.
    let alone = req["alone"].as_u64().unwrap_or(0) as usize;
    let parse = dovy_syntax::parse_snippet(&source);
    let file = parse.tree();
    let mut problems = String::new();
    let mut text = source.clone();
    let mut has_main = false;
    let mut has_statements = false;
    let mut sigs: Vec<Signature> = Vec::new();
    let src = crate::diag::Source { path: &name, text: &source };
    let imports = imports(&file, &apis, &allow);
    // Blank the lines, keeping their length and the lines after.
    for r in &imports.blank {
        text.replace_range(usize::from(r.start())..usize::from(r.end()), &blanked(&source[*r]));
    }
    let imported_json = imports.json;
    for r in &imports.refused {
        problems.push_str(&r.render(&src));
    }
    let mut refuse = |node: &SyntaxNode, message: String, help: Option<&'static str>| {
        problems.push_str(&Refusal { range: node.text_range(), message, help }.render(&src));
    };
    for decl in file.decls() {
        let kind = decl.kind();
        if kind == SyntaxKind::IMPORT {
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
        // `let` and `var` at the top are statements: a script may have no other.
        let item =
            format!("{kind:?}").ends_with("_DECL") && !matches!(kind, SyntaxKind::LET_DECL | SyntaxKind::LOCAL_DECL);
        let lazy = kind == SyntaxKind::LET_DECL && decl.text().to_string().trim_start().starts_with("lazy");
        if !item && !lazy {
            let at = usize::from(decl.text_range().start()).min(source.len());
            if alone > 0 && source[..at].matches('\n').count() >= alone {
                refuse(
                    &decl,
                    "an imported file holds only declarations (functions, constants, types): put this statement in a function".into(),
                    None,
                );
                continue;
            }
            has_statements = true;
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }

    // Of 23 characters, so that the marker fills three words of the image:
    // the host puts one of its own in the place of a built script's.
    let nonce = format!(
        "{:07x}{:016x}",
        std::process::id() & 0x0fff_ffff,
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64
            ^ id
    );
    let nonce = if req["built"] == true { built_nonce(&source) } else { nonce };
    let marker = format!("\u{1}{nonce}");
    let original_lines = source.lines().count().max(1);

    // The functions whose wrapper did not check (a parameter or result
    // that does not cross as JSON) are left out, and the check runs again.
    let mut left_out: Vec<String> = Vec::new();
    // Functions with an inferred result whose value does not cross as
    // JSON: called for what they do, giving null.
    let mut as_unit: Vec<String> = Vec::new();
    // The whole check follows when the quick one finds an error, so that
    // the script is told the same as ever, or asks for more.
    let mut whole = req["whole"] == true;
    // The host's process enters functions of plain values directly. A
    // script of no others, which uses nothing of the host's, goes without
    // `json`, a third of what is read and checked.
    let mut plain = for_host(req)
        && !imported_json
        && api_text.trim().is_empty()
        && sigs.iter().all(|s| s.params.iter().chain([&s.result]).all(|t| PLAIN.contains(&t.as_str())));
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
        if !plain {
            g.push_str(&host_call(&nonce));
            g.push_str(&result_call(&nonce));
            g.push_str(CALL_HEAD);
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
        }
        full.push_str(&g);

        let path = dir.join(safe_name(&name));
        std::fs::write(&path, &full).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        match checked(&path, dir, whole) {
            Ok(None) => {
                WHOLE_CHECKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                whole = true;
            }
            Ok(Some(program)) => {
                let functions: Vec<Value> = callable
                    .iter()
                    .map(|s| {
                        let result = if as_unit.contains(&s.name) { "Unit" } else { s.result.as_str() };
                        json!({"name": s.name, "params": s.params, "result": result, "line": s.line})
                    })
                    .collect();
                let component = (req["component"] == true).then(|| {
                    let own = |text: &str| text.replace(CALL_HEAD, COMPONENT_HEAD);
                    let bridged = g
                        .replace(&host_call(&nonce), COMPONENT_HOST)
                        .replace(&result_call(&nonce), "fun __dovyResult(text: String): String = text\n");
                    let body = full.len() - g.len();
                    format!("{}{}import wit \"dovy:script/host\" as __dovyApi\n", &full[..body], own(&bridged))
                });
                let c = Compiled {
                    program,
                    component,
                    marker: marker.clone().into_bytes(),
                    path: safe_name(&name),
                    name: name.clone(),
                    lines: original_lines,
                    plain: plain.then(|| req.clone()),
                };
                let functions = Value::Array(functions);
                // A script's own type may have the name of a plain one.
                if plain && entries(&c, &functions).as_object().is_none_or(|e| e.len() < sigs.len()) {
                    plain = false;
                    continue;
                }
                return Ok((c, functions));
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
                if (user_errors || bad.is_empty()) && !whole {
                    whole = true;
                    continue;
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

/// The script at `path`, checked and lowered. Not `whole`, the standard
/// library is checked only where the script reaches it, which takes a part
/// of the time; `Ok(None)` when lowering asked for more.
fn checked(path: &Path, dir: &Path, whole: bool) -> Result<Option<dovy_mir::Program>, ()> {
    use std::sync::atomic::Ordering::Relaxed;
    capture_reset();
    if whole {
        return crate::frontend(Some(path), dir).map(|(_, program)| Some(program)).map_err(|_| ());
    }
    dovy_hir::REACHED_ONLY.store(true, Relaxed);
    // Lowering stops at a function that has no body.
    let quick = std::panic::catch_unwind(|| crate::frontend(Some(path), dir));
    dovy_hir::REACHED_ONLY.store(false, Relaxed);
    match quick {
        Ok(Ok((_, program))) if !dovy_hir::left_out_asked() => Ok(Some(program)),
        Ok(Err(_)) => Err(()),
        _ => Ok(None),
    }
}

/// How often the check of the reached functions was not enough.
static WHOLE_CHECKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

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
