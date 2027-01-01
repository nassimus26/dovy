// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live reload of changed functions into the running program (chapter
//! 30.8), for `dovy run --watch`.
//!
//! - While a watch runs a Dovy-UI program, its dev builds are hot (`dovy_codegen::Hot::Exports`):
//!   the program exports every function and shared item by name, and is
//!   linked so that a library it loads can bind to them.
//! - Each build is summed up: the shape of the program (its layouts, method
//!   tables, type descriptors and globals) and, per function symbol, its
//!   signature and body. The next build is compared with the program that
//!   runs. When the shape and the signatures of the functions both have are
//!   the same, the functions whose bodies changed, and the new ones, are
//!   built alone into a patch (`Hot::Patch`), a shared library beside the
//!   build; anything else restarts the program as before.
//! - The running program, told by the file in `DOVY_UI_HOT`, loads the
//!   patch and puts the new code of each old function in the slot it is
//!   called through (`products/ui/core/src/hotpatch.dovy`), then answers in the file
//!   beside it. A Dovy-UI window then runs every component again, its
//!   state kept in memory. Without an answer the program is restarted,
//!   with its state saved as before.
//! - On Linux, macOS and Windows ([`supported`]); elsewhere a change
//!   restarts the program.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dovy_mir::{FuncId, Program, TableEntry};

/// What a program is made of, for comparing two builds.
#[derive(Clone, Default)]
pub(crate) struct Summary {
    /// Everything whose change no patch can carry.
    shape: u64,
    /// The parts of `shape`, to say which changed.
    parts: [u64; 4],
    /// Per function, by its identity (`identities`): its signature, its
    /// body and its symbol.
    funcs: HashMap<String, (u64, u64, String)>,
}

/// What a build means for the program that runs.
pub(crate) enum Outcome {
    /// Nothing that runs changed (comments, say): the program goes on.
    Nothing,
    /// The patch to load: the library, then each function it replaces,
    /// by the name it is found under now and its new name.
    Patch { lib: PathBuf, n: u32, pairs: Vec<(String, String)> },
    /// The program is restarted, for this reason.
    Restart(String),
}

struct Session {
    /// The patches built, which numbers them.
    built: u32,
    /// The program that runs, as patched.
    running: Option<Summary>,
    /// The functions only patches define: identity, then the name they
    /// are found under.
    names: HashMap<String, String>,
    /// The functions the started build itself defines: identity, then
    /// symbol.
    base: HashMap<String, String>,
    /// The last build's summary, outcome and the names it would leave.
    pending: Option<(Summary, Outcome, HashMap<String, String>)>,
    /// The file the running program was started from: on Windows the
    /// patch is bound to it by name.
    exe: Option<PathBuf>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// Start hot builds, for a watch.
pub(crate) fn begin() {
    dovy_codegen::set_patched_build(true);
    *SESSION.lock().unwrap() = Some(Session {
        built: 0,
        running: None,
        names: HashMap::new(),
        base: Default::default(),
        pending: None,
        exe: None,
    });
}

/// Whether `dovy run --watch` runs.
pub(crate) fn watching() -> bool {
    SESSION.lock().unwrap().is_some()
}

/// The watch started the program from `live`.
pub(crate) fn started(live: &Path) {
    if let Some(s) = SESSION.lock().unwrap().as_mut() {
        s.exe = Some(live.to_path_buf());
    }
}

/// Whether builds are hot: during a watch, on a machine where patches are
/// loaded (`DOVY_HOT=0` turns them off).
pub(crate) fn active() -> bool {
    supported() && SESSION.lock().unwrap().is_some() && std::env::var_os("DOVY_HOT").is_none_or(|v| v != "0")
}

/// Whether `unit`'s builds are hot: active, and a Dovy-UI program, the
/// programs that load patches. Any other program is restarted after a
/// change, as before.
pub(crate) fn applies(unit: &crate::project::Unit) -> bool {
    active() && unit.files.iter().any(|f| f.package == "ui")
}

/// Linux and macOS, on any processor: a patch writes the slots the
/// functions are called through, never code (`products/ui/core/src/hotpatch.dovy`).
/// And Windows programs, run under Wine elsewhere: the program exports its
/// symbols and the patch, a DLL, imports them from it by name. Not those
/// Microsoft's own linker links, on Windows: it does not read every name
/// of a program from a definition file (LNK1118), so the program is
/// started again after a change.
fn supported() -> bool {
    if windows() {
        return crate::targets::cross() || !crate::targets::msvc(crate::targets::current());
    }
    cfg!(any(target_os = "linux", target_os = "macos")) && !crate::targets::cross()
}

/// Whether hot programs are built for Windows.
pub(crate) fn windows() -> bool {
    crate::targets::current().contains("windows")
}

/// What the linker is told so that a hot program gives the patches it
/// loads its symbols. MSVC's has no word for all of them: it reads their
/// names from a definition file, written here beside `object`.
pub(crate) fn exporting(object: &Path, runtime: &Path) -> Result<String, String> {
    if !crate::targets::msvc(crate::targets::current()) {
        return Ok(if windows() { "-Wl,--export-all-symbols" } else { "-rdynamic" }.into());
    }
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()));
    let mut names = std::collections::BTreeMap::new();
    defined(&read(object)?, "", &mut names);
    // Of the runtime, what compiled code may name.
    let archive = read(runtime)?;
    let members = object::read::archive::ArchiveFile::parse(&*archive)
        .map_err(|e| format!("cannot read {}: {e}", runtime.display()))?;
    for bytes in members.members().filter_map(Result::ok).filter_map(|m| m.data(&*archive).ok()) {
        defined(bytes, "dovy_rt_", &mut names);
    }
    let flag = definition(&names, &object.with_extension("def"))?;
    Ok(if crate::targets::cross() { format!("-Wl,{flag}") } else { flag })
}

/// Adds the names an object defines for others that start with `prefix`,
/// and whether each is data.
fn defined(bytes: &[u8], prefix: &str, names: &mut std::collections::BTreeMap<String, bool>) {
    use object::{Object, ObjectSymbol, SymbolKind};
    let Ok(file) = object::File::parse(bytes) else { return };
    for sym in file.symbols().filter(|s| s.is_global() && s.is_definition()) {
        if let Some(name) = sym.name().ok().filter(|n| n.starts_with(prefix)) {
            names.insert(name.to_string(), sym.kind() != SymbolKind::Text);
        }
    }
}

/// Writes the definition file `path`, which exports `names`: what MSVC's
/// linker is told to read it.
fn definition(names: &std::collections::BTreeMap<String, bool>, path: &Path) -> Result<String, String> {
    let mut def = String::from("EXPORTS\n");
    for (name, data) in names {
        def.push_str(&format!("  \"{name}\"{}\n", if *data { " DATA" } else { "" }));
    }
    std::fs::write(path, def).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(format!("/DEF:{}", path.display()))
}

/// The last build's outcome, once.
pub(crate) fn outcome() -> Option<Outcome> {
    let mut s = SESSION.lock().unwrap();
    let session = s.as_mut()?;
    let (summary, outcome, names) = session.pending.take()?;
    let kept = match &outcome {
        Outcome::Nothing | Outcome::Patch { .. } => Outcome::Nothing,
        Outcome::Restart(r) => Outcome::Restart(r.clone()),
    };
    session.pending = Some((summary, kept, names));
    Some(outcome)
}

/// The program now runs the last build: patched (`patched`) or started
/// again from it.
pub(crate) fn settled(patched: bool) {
    let mut s = SESSION.lock().unwrap();
    let Some(session) = s.as_mut() else { return };
    let Some((summary, _, names)) = session.pending.take() else { return };
    if !patched {
        session.base = summary.funcs.iter().map(|(k, (_, _, sym))| (k.clone(), sym.clone())).collect();
    }
    session.running = Some(summary);
    session.names = if patched { names } else { HashMap::new() };
}

/// Sum `program` up and, when it runs already in an earlier form, build
/// the patch that brings it to this one. Called by a hot dev build after
/// the program's own object.
pub(crate) fn after_build(unit: &crate::project::Unit, program: &Program) -> Result<(), String> {
    let summary = summarize(program);
    let mut s = SESSION.lock().unwrap();
    let Some(session) = s.as_mut() else { return Ok(()) };
    let names = session.names.clone();
    let (outcome, names) = match &session.running {
        None => (Outcome::Restart("the first build".into()), HashMap::new()),
        Some(old) => match changes(old, &summary, program) {
            Err(why) => (Outcome::Restart(why), HashMap::new()),
            Ok(held) if !held.iter().any(|h| *h) => (Outcome::Nothing, names),
            Ok(held) => {
                session.built += 1;
                let n = session.built;
                let exe = session.exe.clone();
                match build_patch(unit, program, &held, n, &names, &session.base, exe.as_deref()) {
                    Ok((lib, pairs, next)) => (Outcome::Patch { lib, n, pairs }, next),
                    Err(why) => (Outcome::Restart(why), HashMap::new()),
                }
            }
        },
    };
    session.pending = Some((summary, outcome, names));
    Ok(())
}

/// A hash of a value's serialized form.
macro_rules! hash_of {
    ($value:expr) => {{
        let mut h = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string($value).unwrap_or_default().hash(&mut h);
        h.finish()
    }};
}

/// Each function's identity, which another build of the program gives the
/// same function: its mangled name without the numbers that tell
/// generated functions apart (`drop$$2361$$List_String_`), which every
/// function added before it moves, then `#k` for the k-th of one name.
pub(crate) fn identities(program: &Program) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    program
        .functions
        .iter()
        .map(|f| {
            let base = stable_name(&f.symbol);
            let k = seen.entry(base.clone()).or_insert(0);
            *k += 1;
            if *k == 1 { base } else { format!("{base}#{}", *k - 1) }
        })
        .collect()
}

/// `symbol` without its length prefixes and its `$$<number>` parts:
/// `_DV7hotdemo15drop$$env$$2337` is `hotdemo.drop$$env`.
fn stable_name(symbol: &str) -> String {
    let mut out = String::new();
    let mut rest = symbol.strip_prefix("_DV").unwrap_or(symbol);
    if rest.len() == symbol.len() {
        return symbol.to_string();
    }
    while let Some(digits) = Some(rest.bytes().take_while(u8::is_ascii_digit).count()).filter(|d| *d > 0) {
        let Ok(n) = rest[..digits].parse::<usize>() else { break };
        let Some(part) = rest.get(digits..digits + n) else { break };
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(part);
        rest = &rest[digits + n..];
    }
    out.push_str(rest);
    let mut clean = String::new();
    for (i, piece) in out.split("$$").enumerate() {
        if i > 0 && !piece.is_empty() && piece.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if i > 0 {
            clean.push_str("$$");
        }
        clean.push_str(piece);
    }
    clean
}

/// The summary of `program`.
pub(crate) fn summarize(program: &Program) -> Summary {
    let ids = identities(program);
    let id = |f: FuncId| ids[f.0 as usize].as_str();
    let vtables: Vec<_> = program
        .vtables
        .iter()
        .map(|v| (v.type_id, v.obj_offset, v.dyn_key, v.funcs.iter().map(|f| id(*f)).collect::<Vec<_>>()))
        .collect();
    let infos: Vec<_> = program
        .type_infos
        .iter()
        .map(|t| {
            let entries: Vec<String> = t
                .methods
                .iter()
                .map(|m| match m {
                    TableEntry::Func(f) => id(*f).to_string(),
                    TableEntry::VTable(v) => format!("vt{}", v.0),
                })
                .collect();
            (
                &t.name,
                t.drop.map(id),
                t.trace.map(id),
                t.close.map(id),
                t.cyclic,
                t.shallow,
                entries,
                t.parent.map(|p| p.0),
            )
        })
        .collect();
    let parts = [
        hash_of!(&program.layouts),
        hash_of!(&vtables),
        hash_of!(&infos),
        hash_of!(&(program.globals, program.ptr_bytes)),
    ];
    let shape = hash_of!(&parts);
    let funcs = program
        .functions
        .iter()
        .zip(&ids)
        .map(|(f, k)| {
            let params: Vec<_> = f.params.iter().map(|p| f.locals[p.0 as usize]).collect();
            (k.clone(), (hash_of!(&(params, f.ret, f.abi)), body_hash(program, &ids, f), f.symbol.clone()))
        })
        .collect();
    Summary { shape, parts, funcs }
}

/// A hash of what `f` does, the same in another build when it does the
/// same: the functions it names by their identity, the constants by their
/// bytes (`Const::Data`, `DataAt`, a check's site), without its symbol and
/// where its parts are in the source. Moving a function down a file does
/// not patch it; its stack traces then show the lines it was built from.
fn body_hash(program: &Program, ids: &[String], f: &dovy_mir::Function) -> u64 {
    let mut value = serde_json::to_value(f).unwrap_or_default();
    canonical(&mut value, program, ids);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.to_string().hash(&mut h);
    h.finish()
}

fn canonical(v: &mut serde_json::Value, program: &Program, ids: &[String]) {
    use serde_json::Value;
    let data = |n: &Value| -> Value {
        match n.as_u64().and_then(|n| program.data.get(n as usize)) {
            Some(bytes) => Value::String(format!("data:{}", hash_of!(bytes))),
            None => n.clone(),
        }
    };
    let func = |n: &Value| -> Value {
        match n.as_u64().and_then(|n| ids.get(n as usize)) {
            Some(k) => Value::String(format!("fn:{k}")),
            None => n.clone(),
        }
    };
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| canonical(x, program, ids)),
        Value::Object(o) => {
            o.remove("symbol");
            o.remove("loc");
            o.remove("term_loc");
            for (k, x) in o.iter_mut() {
                match (k.as_str(), &mut *x) {
                    ("Data" | "site", Value::Number(_)) => *x = data(x),
                    ("Func" | "FuncAddr", Value::Number(_)) => *x = func(x),
                    ("DataAt", Value::Array(a)) if !a.is_empty() => a[0] = data(&a[0]),
                    ("Bin" | "Un", Value::Array(a)) if !a.is_empty() => {
                        let last = a.len() - 1;
                        a[last] = data(&a[last]);
                        a[..last].iter_mut().for_each(|y| canonical(y, program, ids));
                        continue;
                    }
                    _ => {}
                }
                canonical(x, program, ids);
            }
        }
        _ => {}
    }
}

/// Per function of `program`, whether a patch from `old` holds it; or why
/// no patch can.
fn changes(old: &Summary, new: &Summary, program: &Program) -> Result<Vec<bool>, String> {
    if old.shape != new.shape {
        let what = ["layouts", "method tables", "type descriptors", "globals"]
            .iter()
            .zip(old.parts.iter().zip(&new.parts))
            .filter(|(_, (a, b))| a != b)
            .map(|(w, _)| *w)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("the program's {what} changed"));
    }
    let ids = identities(program);
    let mut held = Vec::with_capacity(program.functions.len());
    for (f, k) in program.functions.iter().zip(&ids) {
        let (sig, body, _) = &new.funcs[k];
        held.push(match old.funcs.get(k) {
            None => true,
            Some((old_sig, _, _)) if old_sig != sig => {
                return Err(format!("the signature of `{}` changed", f.name));
            }
            Some((_, old_body, _)) => old_body != body,
        });
    }
    Ok(held)
}

/// Build patch `n` of `program`, holding the functions `held` marks; the
/// library, the pairs of names to jump from and to, and the names
/// functions only patches define are found under once it is loaded.
#[allow(clippy::type_complexity)]
fn build_patch(
    unit: &crate::project::Unit,
    program: &Program,
    held: &[bool],
    n: u32,
    names: &HashMap<String, String>,
    base: &HashMap<String, String>,
    exe: Option<&Path>,
) -> Result<(PathBuf, Vec<(String, String)>, HashMap<String, String>), String> {
    use dovy_codegen::Backend;
    let ids = identities(program);
    // Where each function the patch only calls is found in the program
    // as it runs.
    let mut imports = HashMap::new();
    for ((f, k), h) in program.functions.iter().zip(&ids).zip(held) {
        if !*h && let Some(now) = names.get(k).or_else(|| base.get(k)) {
            imports.insert(f.symbol.clone(), now.clone());
        }
    }
    let mut options = dovy_codegen::Options::new(&unit.name);
    options.target = crate::targets::cross().then(crate::targets::current_parsed);
    options.part = Some(dovy_codegen::Part { index: 1, count: 2, functions: held.to_vec(), all_release: false });
    options.hot = dovy_codegen::Hot::Patch { n, imports };
    let object = dovy_codegen_cranelift::Cranelift.compile(program, &options).map_err(|e| e.to_string())?;
    let obj = unit.out_dir.join(format!("{}.hot{n}.o", unit.name));
    let lib = unit.out_dir.join(format!("{}.hot{n}.{}", unit.name, if windows() { "dll" } else { "so" }));
    std::fs::write(&obj, object).map_err(|e| format!("cannot write {}: {e}", obj.display()))?;
    if windows() {
        link_windows_patch(&obj, &lib, exe)?;
    } else {
        link_patch(&obj, &lib)?;
    }
    let _ = std::fs::remove_file(&obj);
    let mut pairs = Vec::new();
    let mut next = names.clone();
    for ((f, k), _) in program.functions.iter().zip(&ids).zip(held).filter(|(_, h)| **h) {
        let new = dovy_codegen::hot_symbol(&f.symbol, n);
        // A function that runs already is replaced where it is found, and
        // later patches keep finding it there, through the jump; a new one
        // is only added.
        match names.get(k).or_else(|| base.get(k)) {
            Some(now) => pairs.push((now.clone(), new)),
            None => {
                next.insert(k.clone(), new);
            }
        }
    }
    Ok((lib, pairs, next))
}

fn link_patch(obj: &Path, lib: &Path) -> Result<(), String> {
    let cc = std::env::var_os("DOVY_LINKER").unwrap_or_else(|| "cc".into());
    let mut cmd = std::process::Command::new(cc);
    cmd.arg("-shared");
    // The program's names are bound when the patch loads into it.
    if cfg!(target_os = "macos") {
        cmd.arg("-undefined").arg("dynamic_lookup");
    }
    let out = cmd.arg("-o").arg(lib).arg(obj).output().map_err(|e| format!("cannot link the patch: {e}"))?;
    if !out.status.success() {
        return Err(format!("linking the patch failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

/// Links the patch `obj` into the DLL `lib` for the Windows program that
/// runs from `exe`. The program exports every symbol of its own; the
/// patch imports from it, by the file name it runs under, each of its
/// undefined names the program exports, through an import library made
/// for the occasion, and the rest (the C library, the system) as any DLL
/// does. References to the program's data are bound when the patch
/// loads: by MinGW's runtime pseudo-relocations, or, linked by MSVC's
/// conventions, through the `__imp_` pointers its code reads.
fn link_windows_patch(obj: &Path, lib: &Path, exe: Option<&Path>) -> Result<(), String> {
    use object::{Object, ObjectSymbol};
    let exe = exe.ok_or("the program that runs is not known")?;
    let module = exe.file_name().and_then(|n| n.to_str()).ok_or("the program's file name is not text")?;
    let exe_bytes = std::fs::read(exe).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let exe_file = object::File::parse(&*exe_bytes).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let exported: std::collections::HashSet<Vec<u8>> = exe_file
        .exports()
        .map_err(|e| format!("cannot read the exports of {}: {e}", exe.display()))?
        .filter_map(Result::ok)
        .filter_map(|e| match e.name() {
            object::read::NameOrOrdinal::Name(n) => Some(n.to_vec()),
            object::read::NameOrOrdinal::Ordinal(_) => None,
        })
        .collect();
    let obj_bytes = std::fs::read(obj).map_err(|e| format!("cannot read {}: {e}", obj.display()))?;
    let obj_file = object::File::parse(&*obj_bytes).map_err(|e| format!("cannot read {}: {e}", obj.display()))?;
    let mut def = format!("LIBRARY \"{module}\"\nEXPORTS\n");
    let mut seen = std::collections::HashSet::new();
    for sym in obj_file.symbols().filter(|s| s.is_undefined()) {
        let name = sym.name_bytes().unwrap_or_default();
        let data = name.strip_prefix(b"__imp_");
        let name = data.unwrap_or(name);
        if exported.contains(name) && seen.insert(name.to_vec()) {
            // Quoted: a name may hold what a definition file reads otherwise.
            let data = if data.is_some() { " DATA" } else { "" };
            def.push_str(&format!("  \"{}\"{data}\n", String::from_utf8_lossy(name)));
        }
    }
    let def_path = obj.with_extension("def");
    let implib = obj.with_extension("imp.a");
    std::fs::write(&def_path, def).map_err(|e| format!("cannot write {}: {e}", def_path.display()))?;
    let msvc = crate::targets::msvc(crate::targets::current());
    // On Windows, MSVC's own tools; elsewhere, and for MinGW, LLVM's.
    let own = |exe: &str, var: &str| match std::env::var_os(var) {
        Some(tool) => Ok(std::process::Command::new(tool)),
        None => crate::clib::find_msvc_tool(crate::targets::current(), exe),
    };
    let arm = crate::targets::current().starts_with("aarch64");
    let mut making = if msvc && !crate::targets::cross() {
        let mut lib = own("lib.exe", "DOVY_AR")?;
        lib.args(["/NOLOGO", if arm { "/MACHINE:ARM64" } else { "/MACHINE:X64" }])
            .arg(format!("/DEF:{}", def_path.display()))
            .arg(format!("/OUT:{}", implib.display()));
        lib
    } else {
        let dlltool =
            crate::toolchain::tool("llvm-dlltool").ok_or("making the patch's import library needs `llvm-dlltool`")?;
        let mut tool = std::process::Command::new(dlltool);
        tool.args(["-m", if arm { "arm64" } else { "i386:x86-64" }, "-d"]).arg(&def_path).arg("-l").arg(&implib);
        tool
    };
    let out = making.output().map_err(|e| format!("cannot make the patch's import library: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "making the patch's import library failed: {}{}",
            String::from_utf8_lossy(&out.stderr).trim(),
            String::from_utf8_lossy(&out.stdout).trim()
        ));
    }
    // MSVC's linker exports what it is told: the patch's new functions,
    // their slots and its trace table, which the program looks for.
    let own_def = obj.with_extension("own.def");
    let exports = if msvc {
        let mut names = std::collections::BTreeMap::new();
        defined(&obj_bytes, "", &mut names);
        Some(definition(&names, &own_def)?)
    } else {
        None
    };
    let mut cmd = if msvc && !crate::targets::cross() {
        let mut link = own("link.exe", "DOVY_LINKER")?;
        link.args(["/NOLOGO", "/DLL", "/INCREMENTAL:NO"]).arg(format!("/OUT:{}", lib.display())).args(exports);
        link.arg(obj).arg(&implib).args(crate::clib::MSVC_SYSTEM_LIBS);
        link
    } else {
        let tc = crate::toolchain::current()?;
        let mut cmd = tc.linker();
        cmd.arg("-shared").arg("-o").arg(lib).arg(obj).arg(&implib).args(tc.system_libs());
        cmd.args(exports.map(|e| format!("-Wl,{e}")));
        cmd
    };
    let out = cmd.output().map_err(|e| format!("cannot link the patch: {e}"))?;
    let _ = std::fs::remove_file(&def_path);
    let _ = std::fs::remove_file(&implib);
    let _ = std::fs::remove_file(&own_def);
    if !out.status.success() {
        // MSVC's linker says why on its standard output.
        return Err(format!(
            "linking the patch failed: {}{}",
            String::from_utf8_lossy(&out.stderr).trim(),
            String::from_utf8_lossy(&out.stdout).trim()
        ));
    }
    Ok(())
}
