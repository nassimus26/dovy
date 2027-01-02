// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live reload of changed functions into the running program (chapter
//! 30.8), for `dovy run --watch`.
//!
//! - While a watch runs a Dovy-UI program, its dev builds are hot (`dovy_codegen::Hot::Exports`):
//!   the program exports every function and shared item by name, and is
//!   linked so that a library it loads can bind to them.
//! - Each build is summed up and compared with the program that runs
//!   ([`crate::hotsum`]). The functions that changed, and the functions,
//!   types and method tables that are new, are built alone into a patch
//!   (`Hot::Patch`), a shared library beside the build; the program itself
//!   is not written again. A type whose fields changed, or a change to what
//!   ran once when the program started, restarts the program as before.
//! - The running program, told by the file in `DOVY_UI_HOT`, loads the
//!   patch and puts the new code of each old function in the slot it is
//!   called through (`products/ui/core/src/hotpatch.dovy`), then answers in the file
//!   beside it. A Dovy-UI window then runs every component again, its
//!   state kept in memory. Without an answer the program is restarted,
//!   with its state saved as before.
//! - On Linux, macOS and Windows ([`supported`]); elsewhere a change
//!   restarts the program.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dovy_mir::Program;

use crate::hotsum::{Build, Plan, Running};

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
    /// The patches built, which numbers them, and those the running
    /// program loaded.
    built: u32,
    loaded: Vec<PathBuf>,
    /// The program that runs, as patched; and whether it does.
    running: Option<Running>,
    alive: bool,
    /// What the last build brings the program to, and how.
    pending: Option<(Running, Outcome)>,
    /// Whether the last build wrote no program, only a patch, or nothing.
    small: bool,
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
        loaded: Vec::new(),
        running: None,
        alive: false,
        pending: None,
        small: false,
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
    // An Android application, which `dovy run` starts on a phone (phone.rs).
    if crate::phone::chosen() {
        return true;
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
    let (running, outcome) = session.pending.take()?;
    let lib = if let Outcome::Patch { lib, .. } = &outcome { Some(lib.clone()) } else { None };
    session.loaded.extend(lib);
    session.pending = Some((running, Outcome::Nothing));
    Some(outcome)
}

/// Whether the program runs, which the next build is a patch for then.
pub(crate) fn runs(alive: bool) {
    if let Some(session) = SESSION.lock().unwrap().as_mut() {
        session.alive = alive;
        session.pending = None;
        session.small = false;
        if !alive {
            session.loaded.clear();
        }
    }
}

/// Whether the last build wrote no program, as the one that runs goes on.
pub(crate) fn small() -> bool {
    SESSION.lock().unwrap().as_ref().is_some_and(|s| s.small)
}

/// The program now does what the last build does: patched, or started
/// from it.
pub(crate) fn settled() {
    if let Some(session) = SESSION.lock().unwrap().as_mut()
        && let Some((running, _)) = session.pending.take()
    {
        session.running = Some(running);
    }
}

// The project as the watch read it, for the next build; and the checks of
// its builds, each doing what the change before it needs (chapter 21.3).
thread_local! {
    static LOADED: std::cell::RefCell<Option<crate::project::Unit>> = const { std::cell::RefCell::new(None) };
    static CHECKS: std::cell::RefCell<Option<dovy_hir::incremental::Session>> = const { std::cell::RefCell::new(None) };
}

/// Keep the project the watch read for the build it starts.
pub(crate) fn keep(unit: crate::project::Unit) {
    // One that is built for another system, or from a single file, is read
    // otherwise.
    LOADED.set(Some(unit).filter(|u| watching() && u.root.is_some() && !crate::targets::cross()));
}

pub(crate) fn loaded() -> Option<crate::project::Unit> {
    LOADED.take()
}

/// Every file of `unit` parsed, as [`crate::project::Unit::parses`]: those
/// that changed since the last build.
pub(crate) fn parses(unit: &crate::project::Unit) -> Vec<dovy_syntax::Parse> {
    CHECKS.with_borrow_mut(|checks| {
        let session = checks.get_or_insert_with(Default::default);
        session.set_scripts(&unit.files.iter().map(|f| f.script).collect::<Vec<_>>());
        let texts: Vec<&str> = unit.files.iter().map(|f| f.text.as_str()).collect();
        session.parse(&texts);
        let mut all = session.parses();
        all.truncate(texts.len());
        all
    })
}

/// The program of `unit` checked, as `dovy_hir::check_view` checks it.
pub(crate) fn check(unit: &crate::project::Unit) -> (dovy_hir::Hir, Vec<dovy_hir::Diagnostic>) {
    // A check that did not come to its end leaves nothing to go on from.
    let mut session = CHECKS.take().unwrap_or_default();
    session.set_packages(&unit.files.iter().map(|f| f.package.as_str()).collect::<Vec<_>>());
    session.set_projects(&unit.file_scope, &unit.scopes);
    session.set_scripts(&unit.files.iter().map(|f| f.script).collect::<Vec<_>>());
    session.library = unit.library || unit.package_only;
    let found = session.check(&unit.files.iter().map(|f| f.text.as_str()).collect::<Vec<_>>());
    CHECKS.set(Some(session));
    found
}

/// Compare `program` with the one that runs, before any of it is built:
/// whether that one goes on, with the patch built here or as it is. The
/// whole program is built when not.
pub(crate) fn take(unit: &crate::project::Unit, program: &Program) -> bool {
    let build = Build::of(program);
    let mut s = SESSION.lock().unwrap();
    let Some(session) = s.as_mut() else { return false };
    let taken = match &session.running {
        Some(running) if session.alive => running.plan(&build).and_then(|plan| {
            if !plan.held.iter().any(|h| *h) {
                return Ok((running.clone(), Outcome::Nothing));
            }
            if crate::targets::msvc(crate::targets::current()) && Running::binds_data(program, &plan) {
                return Err("a new type is made from one of the program".into());
            }
            session.built += 1;
            let n = session.built;
            let lib = build_patch(unit, program, &plan, n, session.exe.as_deref(), &session.loaded)?;
            let named =
                |(f, now): &(usize, String)| (now.clone(), dovy_codegen::hot_symbol(&program.functions[*f].symbol, n));
            let pairs = plan.replaces.iter().map(named).collect();
            Ok((running.patched(&build, &plan, n), Outcome::Patch { lib, n, pairs }))
        }),
        _ => Err("the program does not run".into()),
    };
    session.small = taken.is_ok();
    if !session.small {
        session.loaded.clear();
    }
    session.pending = Some(taken.unwrap_or_else(|why| (Running::started(&build), Outcome::Restart(why))));
    session.small
}

/// Build patch `n` of `program`, a library with what `plan` says.
fn build_patch(
    unit: &crate::project::Unit,
    program: &Program,
    plan: &Plan,
    n: u32,
    exe: Option<&Path>,
    loaded: &[PathBuf],
) -> Result<PathBuf, String> {
    use dovy_codegen::Backend;
    let mut options = dovy_codegen::Options::new(&unit.name);
    options.target = crate::targets::cross().then(crate::targets::current_parsed);
    options.part = Some(dovy_codegen::Part { index: 1, count: 2, functions: plan.held.clone(), all_release: false });
    options.hot = dovy_codegen::Hot::Patch {
        n,
        imports: plan.imports.clone(),
        shared: plan.shared.clone(),
        data: plan.data.clone(),
    };
    let object = dovy_codegen_cranelift::Cranelift.compile(program, &options).map_err(|e| e.to_string())?;
    let obj = unit.out_dir.join(format!("{}.hot{n}.o", unit.name));
    let lib = unit.out_dir.join(format!("{}.hot{n}.{}", unit.name, if windows() { "dll" } else { "so" }));
    std::fs::write(&obj, object).map_err(|e| format!("cannot write {}: {e}", obj.display()))?;
    if windows() {
        link_windows_patch(&obj, &lib, exe, loaded)?;
    } else if crate::phone::chosen() {
        link_phone_patch(&obj, &lib, exe, loaded)?;
    } else {
        link_patch(&obj, &lib)?;
    }
    let _ = std::fs::remove_file(&obj);
    Ok(lib)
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

/// Links the patch `obj` for an Android application, whose library is not
/// one every other sees: the patch names it, and the patches before it, as
/// the libraries it needs, which are loaded already.
fn link_phone_patch(obj: &Path, lib: &Path, exe: Option<&Path>, loaded: &[PathBuf]) -> Result<(), String> {
    let tc = crate::toolchain::current()?;
    let name = lib.file_name().and_then(|n| n.to_str()).ok_or("the patch's name is not text")?;
    let mut cmd = tc.linker();
    cmd.arg("-shared").arg(format!("-Wl,-soname,{name}")).arg("-Wl,-z,defs").arg("-o").arg(lib).arg(obj);
    cmd.arg(exe.ok_or("the application that runs is not known")?).args(loaded).args(tc.system_libs());
    let out = cmd.output().map_err(|e| format!("cannot link the patch: {e}"))?;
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
fn link_windows_patch(obj: &Path, lib: &Path, exe: Option<&Path>, loaded: &[PathBuf]) -> Result<(), String> {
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
        cmd.arg("-shared").arg("-o").arg(lib).arg(obj).arg(&implib);
        // What earlier patches brought is found in them.
        if !msvc {
            cmd.args(loaded);
        }
        cmd.args(tc.system_libs());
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
