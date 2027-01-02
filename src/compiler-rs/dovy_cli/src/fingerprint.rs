// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The fingerprint of a whole build (chapter 18.2): a digest of
//! everything an executable is made from. When the executable is there,
//! unchanged since it was built, and the fingerprint recorded with it is
//! the fingerprint of the build asked for, `dovy build` and `dovy run`
//! skip checking, lowering, code generation and linking.
//!
//! What it covers: the `dovy` executable itself (whose standard library
//! is embedded), the `clang` of a release build, the build's options and target, every `DOVY_*`
//! environment variable but those only the running program reads
//! ([`of_the_run`]), the text of every source file of the unit (its
//! dependencies, the standard packages it imports and the bindings of
//! `import c`, `py`, `proto` and `openapi` included), every file read by
//! `embed` and `embedBytes`, the files of the C side (the headers each
//! `import c` binding was made from, as their stamps list them, the
//! objects of inline C shims, and every library, archive and include
//! directory the compiler and the linker are given), the files of `[gpu]
//! sources` with those beside them, and the manifest and lock file. `DOVY_FINGERPRINT=0` turns it off.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::BuildArgs;
use crate::project::Unit;

/// A build's fingerprint, and where it is recorded.
pub struct Stamp {
    path: PathBuf,
    digest: String,
}

impl Stamp {
    /// Whether `exe` was built from this fingerprint and has not changed
    /// since.
    pub fn fresh(&self, exe: &Path) -> bool {
        let Some(meta) = describe(exe) else { return false };
        std::fs::read_to_string(&self.path).is_ok_and(|text| text == format!("{}\n{meta}\n", self.digest))
    }

    /// The same fingerprint, recorded in the file at `path`.
    pub fn recorded_at(mut self, path: PathBuf) -> Stamp {
        self.path = path;
        self
    }

    /// Record that `exe` was just built from this fingerprint.
    pub fn write(&self, exe: &Path) {
        let Some(meta) = describe(exe) else { return };
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.path, format!("{}\n{meta}\n", self.digest));
    }
}

/// The size and modification time of a file, or `None` when it is not
/// there.
fn describe(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let at = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{} {}.{:09}", meta.len(), at.as_secs(), at.subsec_nanos()))
}

/// The fingerprint of building `unit` with `args` into `exe`, or `None`
/// for a build that does more than make an executable (an explanation, a
/// profile, a size report, a bill of materials, a C library, Python
/// glue), which always runs.
pub fn of(args: &BuildArgs, unit: &Unit, exe: &Path) -> Option<Stamp> {
    if args.explain
        || !args.pgo.is_empty()
        || args.prerender.is_some()
        || args.size_report
        || args.timings
        || args.sbom.is_some()
        || args.provenance
        || args.cluster_manifest
        || unit.library
        || unit.python_module.is_some()
        || unit.python_home.is_some()
        || unit.size_budget.is_some()
        || unit.embed_sbom
        || std::env::var_os("DOVY_FINGERPRINT").is_some_and(|v| v == "0")
    {
        return None;
    }
    let mut content = content(args, unit, &exe.display().to_string())?;
    if args.release {
        content.extend(clang().as_bytes());
    }
    let digest = dovy_pkg::hex_digest(&content);
    let name = dovy_pkg::hex_digest(exe.display().to_string().as_bytes());
    Some(Stamp { path: unit.out_dir.join("fingerprints").join(&name[..32]), digest })
}

/// The `clang` that a release build runs: the file it is, and its size
/// and time, so that a program is built again with another one.
fn clang() -> String {
    let asked = std::env::var_os("DOVY_CLANG").map_or_else(|| PathBuf::from("clang"), PathBuf::from);
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let named = asked.components().count() > 1;
    let places = std::env::split_paths(&paths).map(|dir| dir.join(&asked)).filter(|_| !named).chain([asked.clone()]);
    let found = places.flat_map(|p| [p.with_extension("exe"), p]).find(|p| p.is_file());
    let Some(file) = found.map(|p| p.canonicalize().unwrap_or(p)) else { return String::new() };
    format!("clang {} {}\n", file.display(), describe(&file).unwrap_or_default())
}

/// What names a build in a recording (33.4): the fingerprint without the
/// place the executable is written to, which `dovy run` of a single file
/// changes at every run. `dovy replay` refuses a recording of another one.
pub fn identity(args: &BuildArgs, unit: &Unit) -> Option<String> {
    Some(dovy_pkg::hex_digest(&content(args, unit, "")?))
}

/// Whether the environment variable `name` is read by the program as it
/// runs, and changes nothing in what is built: a recording made with
/// `DOVY_THREADS=1` replays without it (33.4).
fn of_the_run(name: &str) -> bool {
    matches!(
        name,
        "DOVY_CONFIG"
            | "DOVY_CONFIG_SECRETS"
            | "DOVY_DIAGNOSTICS"
            | "DOVY_FLIGHT_RECORDER"
            | "DOVY_KEEP_PERCENT"
            | "DOVY_LARGE_PAGES"
            | "DOVY_RUNTIME_STATS"
            | "DOVY_TENSOR_PROFILE"
            | "DOVY_THREADS"
    )
}

/// Everything the build of `unit` with `args` is made from, written to
/// `out`.
fn content(args: &BuildArgs, unit: &Unit, out: &str) -> Option<Vec<u8>> {
    let mut text = String::new();
    let me = std::env::current_exe().ok()?;
    let _ = writeln!(text, "dovy {} {}", env!("CARGO_PKG_VERSION"), describe(&me)?);
    let _ = writeln!(
        text,
        "target {} cpu {:?} chip {:?} {:?} release {} out {}",
        crate::targets::current(),
        args.cpu,
        args.chip,
        unit.board,
        args.release,
        out
    );
    let _ = writeln!(text, "recorder {}", dovy_codegen::recorder());
    if dovy_codegen::recorded_build() {
        // Built for a recorded run (33.4): its atomics are calls.
        let _ = writeln!(text, "recorded build");
    }
    // The profile the program is built for (24.3, 24.4): its components
    // and providers depend on it.
    let _ = writeln!(text, "profile {:?}", dovy_hir::inject::profile());
    // The annotations the configuration switches on or off (13.6).
    for s in dovy_hir::switches::switches() {
        let _ = writeln!(text, "switch {} {} {}", s.name, s.on, s.file);
    }
    // The features enabled (12.7): the build's, and each dependency's.
    let _ = writeln!(text, "features {}", dovy_hir::facts::features().join(","));
    for scope in unit.scopes.iter().filter(|s| !s.features.is_empty()) {
        let _ = writeln!(text, "features of {} {}", scope.prefix, scope.features.join(","));
    }
    let mut vars: Vec<(String, String)> =
        std::env::vars().filter(|(k, _)| k.starts_with("DOVY_") && !of_the_run(k)).collect();
    vars.sort();
    for (k, v) in vars {
        let _ = writeln!(text, "env {k}={v}");
    }
    let mut bytes = text.into_bytes();
    for f in &unit.files {
        let head = format!("\nfile {} {} {} {}\n", f.package, f.display, f.text.len(), f.generated);
        bytes.extend_from_slice(head.as_bytes());
        bytes.extend_from_slice(f.text.as_bytes());
    }
    let mut embeds: Vec<_> = crate::project::embeds(unit).into_iter().collect();
    embeds.sort_by(|a, b| a.0.cmp(&b.0));
    for ((file, path), read) in embeds {
        bytes.extend_from_slice(format!("\nembed {file} {path}\n").as_bytes());
        match read {
            Ok(data) => bytes.extend_from_slice(&data),
            Err(e) => bytes.extend_from_slice(format!("error {e}").as_bytes()),
        }
    }
    // The C side: each path the compiler and the linker are given, as it
    // is now, and the headers the bindings were made from.
    let mut c_paths: Vec<PathBuf> = Vec::new();
    for flag in unit.c_libs.cflags.iter().chain(&unit.c_libs.link) {
        let path = ["-I", "-L", "-isystem"].iter().find_map(|p| flag.strip_prefix(p)).unwrap_or(flag);
        let path = Path::new(path.trim());
        if path.is_absolute() || path.exists() {
            c_paths.push(path.to_path_buf());
        }
    }
    for dir in unit.files.iter().filter(|f| f.generated).filter_map(|f| f.path.parent()) {
        c_paths.push(dir.to_path_buf());
    }
    c_paths.sort();
    c_paths.dedup();
    for path in c_paths {
        c_side(&path, &mut bytes);
    }
    crate::gpusources::fingerprint(&unit.gpu, &mut bytes);
    if let Some(root) = &unit.root {
        bytes.extend_from_slice(b"\ndovy.toml\n");
        bytes.extend_from_slice(&std::fs::read(root.join("dovy.toml")).unwrap_or_default());
        // The pins as this project sees them: in a workspace, another
        // member's foreign artifacts change nothing here.
        bytes.extend_from_slice(b"\ndovy.lock\n");
        bytes.extend_from_slice(crate::lockfile::read(root).unwrap_or_default().as_bytes());
    }
    Some(bytes)
}

/// What a path of the C side adds: a file's size and time; a
/// directory's files, one level down (include directories, library
/// directories, the cache of `import c` bindings with their stamps); and
/// for each binding's stamp, the headers it lists, as they are now.
fn c_side(path: &Path, bytes: &mut Vec<u8>) {
    let describe_into = |p: &Path, bytes: &mut Vec<u8>| {
        let line = format!("\nc {} {}\n", p.display(), describe(p).unwrap_or_default());
        bytes.extend_from_slice(line.as_bytes());
    };
    if path.is_file() {
        describe_into(path, bytes);
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    for file in files {
        describe_into(&file, bytes);
        if file.extension().is_some_and(|e| e == "stamp")
            && let Ok(stamp) = std::fs::read_to_string(&file)
        {
            for header in stamp.lines().filter_map(|l| l.split_once('\t')).map(|(_, p)| p) {
                describe_into(Path::new(header), bytes);
            }
        }
    }
}
