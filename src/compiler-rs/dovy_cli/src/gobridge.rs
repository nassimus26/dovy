// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import go "net/url"` (chapter 15.11): a Go package called through
//! one C archive that the Go toolchain builds for the whole program.
//!
//! The program's bridge is a Go module in `target/<profile>/go/bridge`,
//! whose `go.mod` requires the modules of every `[go-dependencies]` that
//! the build's projects declare. The bridge generator
//! (`src/compiler/src/driver/gobridge.go`, built once into
//! `target/<profile>/go/gen`) reads the imported packages' API from Go's
//! export data and writes the bridge's `//export` functions and one Dovy
//! package of bindings per Go package; `go build -buildmode=c-archive`
//! then makes `libdovygo.a`, linked into the program with the libraries
//! the Go runtime needs. Nothing runs again while the inputs, recorded in
//! `go/stamp`, are the same. src/compiler/src/driver/gobridge.dovy does the
//! same for the compiler written in Dovy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// The generator, the same file both compilers build.
const GENERATOR: &str = include_str!("../../../compiler/src/driver/gobridge.go");

/// The Go release the bridge needs at least: `unsafe.String`, generics and
/// `runtime/cgo.Handle`, and `GOTOOLCHAIN` to fetch a pinned release.
const MIN_MINOR: u32 = 21;

/// Where earlier versions kept the checksums of the modules: read once,
/// moved into `dovy.lock` as `[[foreign]]` entries of kind `go`.
pub const SUM_FILE: &str = "dovy-go.sum";

/// The `go.sum` text of the `go` entries of a lock file: Go's own format,
/// one line for a module's files and one for its `go.mod`.
pub fn go_sum_of(foreign: &[dovy_pkg::lock::Foreign]) -> String {
    let mut entries: Vec<_> = foreign.iter().filter(|f| f.kind == "go").collect();
    entries.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    let mut out = String::new();
    for f in entries {
        let v = f.version.as_deref().unwrap_or("");
        if let Some(h) = &f.sha256 {
            out.push_str(&format!("{} {v} {h}\n", f.name));
        }
        if let Some(h) = &f.gomod {
            out.push_str(&format!("{} {v}/go.mod {h}\n", f.name));
        }
    }
    out
}

/// The `go` entries of a lock file for a `go.sum` text.
pub fn go_entries(sum: &str) -> Vec<dovy_pkg::lock::Foreign> {
    let mut out: Vec<dovy_pkg::lock::Foreign> = Vec::new();
    for line in sum.lines() {
        let mut parts = line.split_whitespace();
        let (Some(module), Some(version), Some(hash)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let (version, gomod) = match version.strip_suffix("/go.mod") {
            Some(v) => (v, true),
            None => (version, false),
        };
        let at = match out.iter().position(|f| f.name == module && f.version.as_deref() == Some(version)) {
            Some(i) => i,
            None => {
                out.push(dovy_pkg::lock::Foreign {
                    kind: "go".into(),
                    name: module.into(),
                    source: "go".into(),
                    version: Some(version.into()),
                    ..Default::default()
                });
                out.len() - 1
            }
        };
        if gomod {
            out[at].gomod = Some(hash.into());
        } else {
            out[at].sha256 = Some(hash.into());
        }
    }
    out
}

/// The checksums of the project at `root`: the `go` entries of its lock
/// file, or an older `dovy-go.sum`.
fn sums_of(root: &Path) -> String {
    let lock = crate::lockfile::read(root).unwrap_or_default();
    let sums = dovy_pkg::lock::parse_foreign(&lock).map(|f| go_sum_of(&f)).unwrap_or_default();
    if sums.is_empty() { std::fs::read_to_string(root.join(SUM_FILE)).unwrap_or_default() } else { sums }
}

/// Keep the checksums Go recorded as the `go` entries of the lock file of
/// the project at `root`, the other entries as they are.
fn keep_sums(root: &Path, sum: &str) -> Result<(), String> {
    let old = crate::lockfile::read(root).unwrap_or_else(|| dovy_pkg::lock::HEADER.to_string());
    let mut foreign: Vec<_> = dovy_pkg::lock::parse_foreign(&old)?.into_iter().filter(|f| f.kind != "go").collect();
    foreign.extend(go_entries(sum));
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
    if new != old {
        crate::lockfile::write(root, &new)?;
    }
    let _ = std::fs::remove_file(root.join(SUM_FILE));
    Ok(())
}

/// Whether the project at `root` names Go modules to fetch: what `dovy
/// vendor` copies (Go's standard library needs nothing).
pub fn has_go_modules(root: &Path) -> Result<bool, String> {
    Ok(manifest(root)?.1.values().any(|m| m.path.is_none()))
}

/// `vendor/go` of the project at `root`, when `dovy vendor` wrote it.
fn vendored(root: &Path) -> Option<PathBuf> {
    let dir = root.join("vendor").join("go");
    dir.join("modules.txt").is_file().then_some(dir)
}

/// Copy the tree `from` to `to`, which is emptied first.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(to);
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
        }
    }
    Ok(())
}

/// `dovy vendor` for Go: the packages of the modules the program's
/// bridge uses into `vendor/go` (`go mod vendor`), which later builds use
/// instead of Go's module cache and network. The bridge is the one the
/// last build of the unit wrote. What to say, or nothing without Go.
pub fn vendor(unit: &Unit) -> Result<Option<String>, String> {
    let (Some(root), bridge) = (&unit.root, unit.out_dir.join("go").join("bridge")) else { return Ok(None) };
    if !bridge.join("go.mod").is_file() {
        return Ok(None);
    }
    let go = go_command()?;
    let out = root.join("vendor").join("go");
    let _ = std::fs::remove_dir_all(&out);
    run(
        Command::new(&go)
            .args(["mod", "vendor", "-o", &out.display().to_string()])
            .current_dir(&bridge)
            .env("GOFLAGS", "-mod=mod")
            .env("GOTOOLCHAIN", "local"),
        "`go mod vendor`",
    )?;
    let modules = std::fs::read_to_string(out.join("modules.txt")).unwrap_or_default();
    let n = modules.lines().filter(|l| l.starts_with("# ")).count();
    Ok(Some(format!("Vendored {n} Go module{} into vendor/go", if n == 1 { "" } else { "s" })))
}

/// A module of `[go-dependencies]`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Module {
    version: Option<String>,
    path: Option<PathBuf>,
}

/// What the manifest at `dir` says about Go: `[go] version` and its
/// `[go-dependencies]`.
fn manifest(dir: &Path) -> Result<(Option<String>, BTreeMap<String, Module>), String> {
    let path = dir.join("dovy.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok((None, BTreeMap::new())) };
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let version = doc.get("go").and_then(|g| g.get("version")).and_then(|v| v.as_str()).map(str::to_string);
    let mut out = BTreeMap::new();
    if let Some(deps) = doc.get("go-dependencies") {
        let deps = deps.as_table().ok_or_else(|| {
            format!(
                "{}: [go-dependencies] must be a table, like `\"github.com/google/uuid\" = \"v1.6.0\"`",
                path.display()
            )
        })?;
        for (key, v) in deps {
            let m = match v {
                toml::Value::String(s) => Module { version: Some(s.clone()), path: None },
                toml::Value::Table(t) => Module {
                    version: t.get("version").and_then(|v| v.as_str()).map(str::to_string),
                    path: t.get("path").and_then(|v| v.as_str()).map(|p| dir.join(p)),
                },
                _ => {
                    return Err(format!(
                        "{}: Go dependency `{key}` must be a version (\"v1.6.0\") or a table with `version` or `path`",
                        path.display()
                    ));
                }
            };
            if m.version.is_none() && m.path.is_none() {
                return Err(format!("{}: Go dependency `{key}` needs a `version` or a `path`", path.display()));
            }
            out.insert(key.clone(), m);
        }
    }
    Ok((version, out))
}

/// `[go] instantiate` of the manifest at `dir`: the instances of generic Go
/// functions and types to bind, as `path.Name[T1, T2]`, maybe followed by
/// `as DovyName`.
fn instantiations(dir: &Path) -> Result<Vec<String>, String> {
    go_list(dir, "instantiate", "slices.Max[[]int]")
}

/// `[go] concurrent` of the manifest at `dir`: the Go types whose values
/// fibers may share, since Go documents them as safe for concurrent use, as
/// `path.Type`, and the functions whose returned funcs they may, as
/// `path.Func` or `path.Type.Method`.
fn concurrent(dir: &Path) -> Result<Vec<String>, String> {
    go_list(dir, "concurrent", "net/http.Client")
}

/// The list of strings `key` of `[go]` in the manifest at `dir`, like
/// `example`.
fn go_list(dir: &Path, key: &str, example: &str) -> Result<Vec<String>, String> {
    let path = dir.join("dovy.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(Vec::new()) };
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let Some(list) = doc.get("go").and_then(|g| g.get(key)) else { return Ok(Vec::new()) };
    let bad = || format!("{}: [go] {key} must be a list of strings, like `[\"{example}\"]`", path.display());
    let list = list.as_array().ok_or_else(bad)?;
    list.iter().map(|v| v.as_str().map(str::to_string).ok_or_else(bad)).collect()
}

/// The directory of the manifest nearest above `file`.
fn project_of(file: &Path) -> Option<PathBuf> {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d.join("dovy.toml").is_file() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// Go's order of two versions `vX.Y.Z[-pre]`, good enough to keep the
/// higher of two requirements, as Go's minimal version selection does.
fn newer(a: &str, b: &str) -> bool {
    let key = |v: &str| -> (Vec<u64>, bool, String) {
        let v = v.trim_start_matches('v');
        let (core, pre) = v.split_once('-').map_or((v, ""), |(c, p)| (c, p));
        let nums = core.split('.').map(|n| n.parse().unwrap_or(0)).collect();
        (nums, pre.is_empty(), pre.to_string())
    };
    key(a) > key(b)
}

/// The `go` command: `DOVY_GO`, else `go` on the path or where its
/// installers put it.
pub fn go_command() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("DOVY_GO") {
        return Ok(PathBuf::from(p));
    }
    let exe = if cfg!(windows) { "go.exe" } else { "go" };
    if let Some(paths) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&paths) {
            if d.join(exe).is_file() {
                return Ok(d.join(exe));
            }
        }
    }
    let mut known = vec![
        PathBuf::from("/usr/local/go/bin/go"),
        PathBuf::from("/opt/homebrew/bin/go"),
        PathBuf::from("/usr/lib/go/bin/go"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        known.push(Path::new(&home).join("go/bin/go"));
        known.push(Path::new(&home).join("sdk/go/bin/go"));
    }
    if cfg!(windows) {
        known.push(PathBuf::from(r"C:\Program Files\Go\bin\go.exe"));
    }
    known.into_iter().find(|p| p.is_file()).ok_or_else(|| {
        let how = if cfg!(target_os = "macos") {
            "`brew install go`"
        } else if cfg!(windows) {
            "`winget install GoLang.Go`"
        } else {
            "`sudo apt install golang-go`, `sudo dnf install golang`, or the archive from https://go.dev/dl"
        };
        format!("`import go` needs the Go toolchain (1.{MIN_MINOR} or newer), which was not found; install it with {how}, or name it with DOVY_GO")
    })
}

/// Go's names for the target's system and architecture.
fn go_target(triple: &str) -> Result<(&'static str, &'static str), String> {
    if triple.contains("musl") {
        return Err(format!(
            "Go code cannot run in a program for `{triple}`: Go's C archive starts by reading argc and argv, which musl does not pass to initializers (chapter 15.11); build for the glibc target instead"
        ));
    }
    let os = if triple.contains("apple-darwin") {
        "darwin"
    } else if triple.contains("apple-ios") {
        "ios"
    } else if triple.contains("android") {
        "android"
    } else if triple.contains("linux") {
        "linux"
    } else if triple.contains("freebsd") {
        "freebsd"
    } else if triple.contains("windows") {
        "windows"
    } else {
        return Err(format!("Go does not build C archives for the target `{triple}`"));
    };
    let arch = match triple.split('-').next().unwrap_or("") {
        "x86_64" => "amd64",
        "aarch64" | "arm64" => "arm64",
        "riscv64" | "riscv64gc" => "riscv64",
        "i686" | "i386" => "386",
        "powerpc64le" => "ppc64le",
        "s390x" => "s390x",
        other => return Err(format!("Go does not build C archives for the architecture `{other}`")),
    };
    Ok((os, arch))
}

/// What the program's Go code needs from the linker, after the archive.
fn system_libs(triple: &str) -> Vec<String> {
    if triple.contains("apple") {
        ["-framework", "CoreFoundation", "-framework", "Security", "-lresolv"].map(String::from).to_vec()
    } else if triple.contains("linux") || triple.contains("freebsd") {
        ["-lpthread", "-ldl", "-lm"].map(String::from).to_vec()
    } else {
        Vec::new()
    }
}

fn run(cmd: &mut Command, what: &str) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("cannot run {what}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let hint = if err.contains("requires go >=") {
            "\nhelp: pin a newer Go release with `[go] version = \"1.N.M\"` in dovy.toml (Go fetches it), or require an older version of the module"
        } else {
            ""
        };
        return Err(format!("{what} failed:\n{}{hint}", err.trim_end()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A hash of the text, for the stamp.
fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Each file under `dir` with its size and time, so that changing the Go
/// code of a local module builds the bridge again.
fn tree_state(dir: &Path, out: &mut String) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if p.is_dir() {
            tree_state(&p, out);
        } else if let Ok(m) = e.metadata() {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            out.push_str(&format!("{} {} {t}\n", p.display(), m.len()));
        }
    }
}

/// Adds a package of bindings for each Go package the unit's files import,
/// and the Go archive to the link.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    // The Go packages imported, the scopes importing any, and the
    // projects that do.
    let mut targets: Vec<String> = Vec::new();
    let mut scopes: Vec<Option<usize>> = Vec::new();
    let mut projects: Vec<PathBuf> = Vec::new();
    let mut first: Option<usize> = None;
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("go") || f.generated {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            if imp.lang != "go" {
                continue;
            }
            first.get_or_insert(i);
            if !targets.contains(&imp.target) {
                targets.push(imp.target);
            }
            let scope = unit.file_scope.get(i).copied();
            if !scopes.contains(&scope) {
                scopes.push(scope);
            }
            let project = project_of(&f.path)
                .or_else(|| unit.root.clone())
                .unwrap_or_else(|| f.path.parent().map(Path::to_path_buf).unwrap_or_default());
            if !projects.contains(&project) {
                projects.push(project);
            }
        }
    }
    let Some(first) = first else { return Ok(()) };
    let shown = unit.files[first].display.clone();
    let wrap = |e: String| format!("{shown}: `import go`: {e}");
    let triple = crate::targets::current();
    if crate::targets::msvc(triple) {
        return Err(wrap(
            "Go code cannot be linked by link.exe yet: Go builds its C archive with MinGW's conventions (chapter 15.11)".into(),
        ));
    }
    let (goos, goarch) = go_target(triple).map_err(wrap)?;
    let go = go_command().map_err(wrap)?;

    // The modules: the higher version when two projects require one; the
    // root project's `[go] version` pins the toolchain.
    let mut modules: BTreeMap<String, Module> = BTreeMap::new();
    let mut pinned: Option<String> = None;
    let root = unit.root.clone().or_else(|| projects.first().cloned());
    let mut ordered = projects.clone();
    if let Some(r) = &root {
        ordered.retain(|p| p != r);
        ordered.insert(0, r.clone());
    }
    for (n, dir) in ordered.iter().enumerate() {
        let (version, deps) = manifest(dir).map_err(wrap)?;
        if n == 0 {
            pinned = version;
        }
        for (key, m) in deps {
            match modules.get(&key) {
                Some(old) if old.path.is_some() => {}
                Some(old)
                    if m.path.is_none()
                        && old.version.as_deref().zip(m.version.as_deref()).is_some_and(|(o, v)| !newer(v, o)) => {}
                _ => {
                    modules.insert(key, m);
                }
            }
        }
    }

    let insts = match &root {
        Some(r) => instantiations(r).map_err(wrap)?,
        None => Vec::new(),
    };
    let shared = match &root {
        Some(r) => concurrent(r).map_err(wrap)?,
        None => Vec::new(),
    };
    let dir = unit.out_dir.join("go");
    let bridge = dir.join("bridge");
    let gen_dir = dir.join("gen");
    {
        let d = &bridge;
        std::fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    // After `dovy vendor`, Go reads the modules from `vendor/go` only.
    let vendor = root.as_deref().and_then(vendored);
    let mod_flag = if vendor.is_some() { "-mod=vendor" } else { "-mod=mod" };
    let mut env: Vec<(&str, String)> = vec![("CGO_ENABLED", "1".into()), ("GOFLAGS", mod_flag.into())];
    if crate::OFFLINE.get().copied().unwrap_or(false) {
        // Only Go's module cache: a module not in it fails the build.
        env.push(("GOPROXY", "off".into()));
    }
    match pinned.as_deref() {
        Some("system") | None => env.push(("GOTOOLCHAIN", "local".into())),
        Some(v) => env.push(("GOTOOLCHAIN", format!("go{}", v.trim_start_matches("go")))),
    }
    let go_cmd = |args: &[&str], cwd: &Path, target: bool| {
        let mut c = Command::new(&go);
        c.args(args).current_dir(cwd);
        for (k, v) in &env {
            c.env(k, v);
        }
        if target {
            c.env("GOOS", goos).env("GOARCH", goarch);
            if crate::targets::cross() {
                c.env("CC", format!("clang --target={triple}"));
            }
        }
        c
    };
    let version = run(&mut go_cmd(&["env", "GOVERSION"], &bridge, false), "`go env GOVERSION`").map_err(wrap)?;
    let version = version.trim().to_string();
    let minor: u32 = version.trim_start_matches("go").split('.').nth(1).and_then(|m| m.parse().ok()).unwrap_or(0);
    if !version.starts_with("go1.") || minor < MIN_MINOR {
        return Err(wrap(format!("`import go` needs Go 1.{MIN_MINOR} or newer; {} is {version}", go.display())));
    }

    // The bridge module.
    let mut gomod = format!("module dovybridge\n\ngo 1.{MIN_MINOR}\n");
    let mut local_state = String::new();
    for (key, m) in &modules {
        match &m.path {
            Some(p) => {
                let p = std::fs::canonicalize(p)
                    .map_err(|e| wrap(format!("Go dependency `{key}`: {}: {e}", p.display())))?;
                let declared = std::fs::read_to_string(p.join("go.mod")).ok().and_then(|t| {
                    t.lines()
                        .find_map(|l| l.trim().strip_prefix("module ").map(|m| m.trim().trim_matches('"').to_string()))
                });
                match declared {
                    Some(d) if d == *key => {}
                    Some(d) => {
                        return Err(wrap(format!(
                            "Go dependency `{key}`: {}/go.mod declares the module `{d}`",
                            p.display()
                        )));
                    }
                    None => {
                        return Err(wrap(format!(
                            "Go dependency `{key}`: {} has no go.mod; create one with `go mod init {key}` there",
                            p.display()
                        )));
                    }
                }
                gomod.push_str(&format!("require {key} v0.0.0\nreplace {key} => {}\n", p.display()));
                tree_state(&p, &mut local_state);
            }
            None => gomod.push_str(&format!("require {key} {}\n", m.version.as_deref().unwrap_or("latest"))),
        }
    }
    // A package outside Go's standard library comes from a module the
    // manifest names, never from one Go would pick by itself.
    for t in &targets {
        let first_elem = t.split('/').next().unwrap_or("");
        if first_elem.contains('.') && !modules.keys().any(|m| t == m || t.starts_with(&format!("{m}/"))) {
            return Err(wrap(format!(
                "the Go package \"{t}\" is not in a module of [go-dependencies]; add it with `dovy add --go {t}`"
            )));
        }
    }
    let sums = root.as_deref().map(sums_of).unwrap_or_default();
    let vendor_state =
        vendor.as_ref().and_then(|v| std::fs::read_to_string(v.join("modules.txt")).ok()).map(|t| hash(&t));
    let mut wanted: Vec<(String, String)> = targets
        .iter()
        .map(|t| {
            let package =
                ForeignImport { lang: "go".into(), target: t.clone(), alias: None, target_range: Default::default() }
                    .package();
            (t.clone(), package)
        })
        .collect();
    wanted.sort();
    let archive = dir.join(if goos == "windows" { "dovygo.lib" } else { "libdovygo.a" });
    let stamp_text = format!(
        "{}\n{version} {goos} {goarch} {triple}\n{gomod}\n{}\n{local_state}\n{:?}\n{:?}\n{:?}\n{:?}\n",
        hash(GENERATOR),
        hash(&sums),
        wanted,
        vendor_state,
        insts,
        shared
    );
    let stamp = dir.join("stamp");
    let fresh = std::fs::read_to_string(&stamp).is_ok_and(|s| s == stamp_text)
        && archive.is_file()
        && dir.join(MODULES).is_file()
        && wanted.iter().all(|(_, p)| dir.join(format!("{p}.dovy")).is_file());
    if !fresh {
        let _ = std::fs::remove_file(&stamp);
        write_if_changed(&bridge.join("go.mod"), &gomod)?;
        write_if_changed(&bridge.join("go.sum"), &sums)?;
        match &vendor {
            Some(v) => copy_tree(v, &bridge.join("vendor"))?,
            None => {
                let _ = std::fs::remove_dir_all(bridge.join("vendor"));
            }
        }
        let gen_exe = generator(&go, &gen_dir).map_err(wrap)?;
        let mut generator = Command::new(&gen_exe);
        generator.current_dir(&bridge).arg("-out").arg(&dir);
        for i in &insts {
            generator.arg("-inst").arg(i);
        }
        for c in &shared {
            generator.arg("-concurrent").arg(c);
        }
        for (t, p) in &wanted {
            generator.arg(format!("{t}={p}"));
        }
        for (k, v) in &env {
            generator.env(k, v);
        }
        generator.env("GOOS", goos).env("GOARCH", goarch).env("PATH", path_with(&go));
        if crate::targets::cross() {
            generator.env("CC", format!("clang --target={triple}"));
        }
        run(&mut generator, "the Go bridge generator").map_err(wrap)?;
        let out = archive.display().to_string();
        run(
            &mut go_cmd(&["build", "-buildmode=c-archive", "-trimpath", "-o", &out, "."], &bridge, true),
            "`go build -buildmode=c-archive`",
        )
        .map_err(wrap)?;
        // What the bill of materials lists (18.12).
        let linked =
            run(&mut go_cmd(&["list", "-deps", "-f", MODULE_LINE, "."], &bridge, true), "`go list`").map_err(wrap)?;
        write_if_changed(&dir.join(MODULES), &linked_modules(&linked))?;
        // The checksums Go recorded, kept in the lock file.
        if let (Some(r), Ok(now)) = (&root, std::fs::read_to_string(bridge.join("go.sum")))
            && !now.is_empty()
            && (go_sum_of(&go_entries(&now)) != sums || r.join(SUM_FILE).is_file())
        {
            keep_sums(r, &now).map_err(wrap)?;
        }
        let sums_now = root.as_deref().map(sums_of).unwrap_or_default();
        let stamp_text = stamp_text.replacen(&hash(&sums), &hash(&sums_now), 1);
        let _ = std::fs::write(&stamp, stamp_text);
    }

    // Every scope that imports from Go sees every binding: a binding's
    // signatures name the classes of the others.
    for (_, package) in &wanted {
        let path = dir.join(format!("{package}.dovy"));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let target = &wanted.iter().find(|(_, p)| p == package).map(|(t, _)| t.clone()).unwrap_or_default();
        for scope in &scopes {
            let full = match scope.and_then(|s| unit.scopes.get(s)) {
                Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
                _ => package.clone(),
            };
            unit.files.push(File {
                display: format!("<go \"{target}\">"),
                path: path.clone(),
                text: text.clone(),
                package: full,
                generated: true,
                script: false,
            });
            if let Some(s) = scope {
                unit.file_scope.push(*s);
            }
        }
    }
    unit.c_libs.link.push(archive.display().to_string());
    for l in system_libs(triple) {
        unit.c_libs.link.push(l);
    }
    Ok(())
}

/// The modules the program holds, for its bill of materials: `path version
/// source` by tabs, one a line.
const MODULES: &str = "modules.txt";

/// What `go list` writes of each package the bridge links: its module, but
/// for the standard library and the bridge itself.
const MODULE_LINE: &str =
    "{{with .Module}}{{if not .Main}}{{.Path}}\t{{.Version}}\t{{if .Replace}}path{{else}}go{{end}}{{end}}{{end}}";

/// The modules of those lines, each once, sorted.
fn linked_modules(lines: &str) -> String {
    let all: std::collections::BTreeSet<&str> = lines.lines().filter(|l| !l.is_empty()).collect();
    all.into_iter().map(|l| format!("{l}\n")).collect()
}

/// The Go modules the program of `unit` holds: path, version and source
/// (`go`, or `path` for a local one); none when it imports none.
pub fn modules(unit: &Unit) -> Vec<(String, String, String)> {
    if !unit.files.iter().any(|f| f.display.starts_with("<go \"")) {
        return Vec::new();
    }
    let text = std::fs::read_to_string(unit.out_dir.join("go").join(MODULES)).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut parts = l.split('\t').map(str::to_string);
            Some((parts.next()?, parts.next()?, parts.next()?))
        })
        .collect()
}

/// The bridge generator, built for this machine into `dir` when its
/// source changed.
fn generator(go: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let src = dir.join("main.go");
    let exe = dir.join(if cfg!(windows) { "dovy-gobridge.exe" } else { "dovy-gobridge" });
    let stale = std::fs::read_to_string(&src).map_or(true, |t| t != GENERATOR) || !exe.is_file();
    if stale {
        write_if_changed(&dir.join("go.mod"), &format!("module dovygobridge\n\ngo 1.{MIN_MINOR}\n"))?;
        std::fs::write(&src, GENERATOR).map_err(|e| format!("cannot write {}: {e}", src.display()))?;
        run(
            Command::new(go)
                .args(["build", "-o", &exe.display().to_string(), "."])
                .current_dir(dir)
                .env("GOFLAGS", "")
                .env("GOTOOLCHAIN", "local")
                .env("CGO_ENABLED", "0"),
            "building the Go bridge generator",
        )?;
    }
    Ok(exe)
}

/// `[lib] go = "example.com/mathlib"` of a C library (chapter 15.11): the
/// Go package that calls it, in `OUT/go/NAME`, with the archive and the
/// header beside it, so that a Go module uses it through a `replace`.
pub fn go_package(
    root: Option<&Path>,
    name: &str,
    written: &[PathBuf],
    out: &Path,
    links: &[String],
) -> Result<Vec<PathBuf>, String> {
    let Some(root) = root else { return Ok(Vec::new()) };
    let Ok(text) = std::fs::read_to_string(root.join("dovy.toml")) else { return Ok(Vec::new()) };
    let doc: toml::Table = text.parse().map_err(|e| format!("dovy.toml: {e}"))?;
    let Some(module) = doc.get("lib").and_then(|l| l.get("go")) else { return Ok(Vec::new()) };
    let module = module
        .as_str()
        .ok_or("[lib] go is the Go module path of the package to write, like \"example.com/mathlib\"")?;
    if links.iter().any(|l| l.ends_with("libdovygo.a") || l.ends_with("dovygo.lib")) {
        return Err(
            "a Dovy library for Go cannot import Go itself: a program has one Go runtime (chapter 15.11)".into()
        );
    }
    let go = go_command()?;
    let exe = generator(&go, &out.join("go").join("gen"))?;
    let dir = out.join("go").join(name);
    let header = out.join("include").join(format!("{name}.h"));
    run(
        Command::new(&exe).args([
            "-header",
            &header.display().to_string(),
            "-lib",
            name,
            "-module",
            module,
            "-out",
            &dir.display().to_string(),
        ]),
        "writing the Go package",
    )?;
    std::fs::create_dir_all(dir.join("include")).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let mut made = vec![dir.join(format!("{name}.go"))];
    for (from, to) in [
        (header, dir.join("include").join(format!("{name}.h"))),
        (written.first().cloned().unwrap_or_default(), dir.join(format!("lib{name}.a"))),
    ] {
        std::fs::copy(&from, &to).map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))?;
    }
    made.push(dir.join("go.mod"));
    Ok(made)
}

/// PATH with the directory of `go` first, so that the generator's own
/// `go list` runs the same toolchain.
fn path_with(go: &Path) -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = go.parent().map(Path::to_path_buf).into_iter().collect();
    if let Some(p) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&p));
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_go_orders_them() {
        assert!(newer("v1.10.0", "v1.9.3"));
        assert!(newer("v1.6.0", "v1.6.0-rc.1"));
        assert!(!newer("v1.2.0", "v1.2.0"));
        assert!(newer("v2.0.0", "v1.99.99"));
    }

    #[test]
    fn targets_map_to_go_names() {
        assert_eq!(go_target("x86_64-unknown-linux-gnu"), Ok(("linux", "amd64")));
        assert_eq!(go_target("aarch64-apple-darwin"), Ok(("darwin", "arm64")));
        assert_eq!(go_target("x86_64-pc-windows-gnu"), Ok(("windows", "amd64")));
        assert!(go_target("wasm32-unknown-unknown").is_err());
    }
}
