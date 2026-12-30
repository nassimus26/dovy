// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import rust "textkit::geo"` (chapter 15.4): a Rust crate called
//! through one static library that Cargo builds for the whole program.
//!
//! The program's bridge is a Cargo crate in `target/<profile>/rust/bridge`
//! whose dependencies are the `[rust-dependencies]` of every project of the
//! build, with Cargo's own keys. Cargo resolves them (its `Cargo.lock` is
//! kept as the `rust` entries of `dovy.lock`) and rustdoc writes each
//! imported crate's public API as JSON; the bridge generator
//! (`compiler/src/driver/rustbridge_gen.rs`, built once with `rustc` into
//! `target/<profile>/rust/gen`) reads it and writes the bridge's
//! `extern "C"` functions and one Dovy package of bindings per module.
//! Cargo then builds the bridge as a static library, which is linked
//! into one relocatable object that exports only the bridge functions:
//! its copy of Rust's standard library stays private, beside the Dovy
//! runtime's own Rust code. Nothing runs again while the inputs, recorded
//! in `rust/stamp`, are the same. compiler/src/driver/rustbridge.dovy does
//! the same for the compiler written in Dovy.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// The generator, the same file both compilers build.
const GENERATOR: &str = include_str!("../../../compiler/src/driver/rustbridge_gen.rs");

/// The oldest Rust release the bridge reads rustdoc's JSON from.
const MIN_MINOR: u32 = 85;

/// The name of the bridge crate, and of its library.
const BRIDGE: &str = "dovybridge";

/// What the manifest at `dir` says about Rust: `[rust] version` and its
/// `[rust-dependencies]`, as Cargo's own tables, with `path` made absolute.
fn manifest(dir: &Path) -> Result<(Option<String>, BTreeMap<String, toml::Value>), String> {
    let path = dir.join("dovy.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok((None, BTreeMap::new())) };
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let version = doc.get("rust").and_then(|g| g.get("version")).and_then(|v| v.as_str()).map(str::to_string);
    let mut out = BTreeMap::new();
    if let Some(deps) = doc.get("rust-dependencies") {
        let deps = deps.as_table().ok_or_else(|| {
            format!("{}: [rust-dependencies] must be a table, like `serde_json = \"1.0\"`", path.display())
        })?;
        for (key, v) in deps {
            let v = match v {
                toml::Value::String(_) => v.clone(),
                toml::Value::Table(t) => {
                    let mut t = t.clone();
                    if let Some(p) = t.get("path").and_then(|p| p.as_str()) {
                        let full = dir.join(p);
                        let full = std::fs::canonicalize(&full).map_err(|e| {
                            format!("{}: Rust dependency `{key}`: {}: {e}", path.display(), full.display())
                        })?;
                        t.insert("path".into(), toml::Value::String(full.display().to_string()));
                    }
                    if !["version", "path", "git"].iter().any(|k| t.contains_key(*k)) {
                        return Err(format!(
                            "{}: Rust dependency `{key}` needs a `version`, a `git` or a `path`",
                            path.display()
                        ));
                    }
                    toml::Value::Table(t)
                }
                _ => {
                    return Err(format!(
                        "{}: Rust dependency `{key}` must be a version (\"1.0\") or a table of Cargo's keys",
                        path.display()
                    ));
                }
            };
            out.insert(key.clone(), v);
        }
    }
    Ok((version, out))
}

/// `[rust-instances]` of the manifest at `dir`: for each crate, the types
/// its generic items are bound with (`Stack<i64>`, `largest<f64>`, or
/// `IntStack = Stack<i64>` to name one).
fn instances(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let path = dir.join("dovy.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(Vec::new()) };
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let Some(all) = doc.get("rust-instances") else { return Ok(Vec::new()) };
    let wrong =
        || format!("{}: [rust-instances] lists types by crate, like `mycrate = [\"Stack<i64>\"]`", path.display());
    let mut out = Vec::new();
    for (key, v) in all.as_table().ok_or_else(wrong)? {
        for t in v.as_array().ok_or_else(wrong)? {
            out.push((crate_name(key), t.as_str().ok_or_else(wrong)?.to_string()));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The name a dependency's library is imported by: its key, with `-` as
/// `_`, as Cargo names the crate in Rust code.
fn crate_name(key: &str) -> String {
    key.replace('-', "_")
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

/// A program of the installed Rust toolchain: `DOVY_CARGO` or
/// `DOVY_RUSTC` for those two, else on the path or in `~/.cargo/bin`.
fn tool(name: &str) -> Option<PathBuf> {
    let var = format!("DOVY_{}", name.to_uppercase());
    if let Some(p) = std::env::var_os(var) {
        return Some(PathBuf::from(p));
    }
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    if let Some(paths) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&paths) {
            if d.join(&exe).is_file() {
                return Some(d.join(&exe));
            }
        }
    }
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cargo")))?;
    let p = home.join("bin").join(&exe);
    p.is_file().then_some(p)
}

/// The toolchain a build uses: its `cargo` and `rustc`, the installed ones
/// or a release in `dovy`'s cache, and its version.
pub struct Toolchain {
    cargo: PathBuf,
    rustc: PathBuf,
    /// Its `rustdoc`, for a release in the cache, whose `cargo` has to be
    /// told which compiler is its own.
    rustdoc: Option<PathBuf>,
    /// The machine it runs on, as Rust names it.
    host: String,
    pub version: String,
}

impl Toolchain {
    /// Cargo building the crates under `dir` once they are fetched. Their
    /// build scripts and procedural macros run with it, so it has no
    /// network and, on macOS, writes only there (12.11).
    fn confined_cargo(&self, dir: &Path) -> Command {
        self.with_own(crate::cbuild::sandboxed(&self.cargo, dir, &cargo_state()))
    }
    fn cargo(&self) -> Command {
        self.with_own(Command::new(&self.cargo))
    }
    fn with_own(&self, mut c: Command) -> Command {
        if let Some(rustdoc) = &self.rustdoc {
            c.env("RUSTC", &self.rustc).env("RUSTDOC", rustdoc);
        }
        c
    }
    fn rustc(&self) -> Command {
        Command::new(&self.rustc)
    }
    /// Whether Cargo has to be told that it builds for `triple`.
    fn cross(&self, triple: &str) -> bool {
        !same_machine(&self.host, triple)
    }
    /// Where the standard library of `triple` is, when it is there.
    fn std_dir(&self, triple: &str) -> Option<PathBuf> {
        let o = self.rustc().args(["--print", "target-libdir", "--target", triple]).output().ok()?;
        let dir = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
        (o.status.success() && dir.is_dir()).then_some(dir)
    }
}

/// Whether two triples name one machine: a Linux distribution gives its
/// own Rust a vendor of its own (`aarch64-alpine-linux-musl`).
fn same_machine(a: &str, b: &str) -> bool {
    let ends = |t: &str| (t.split('-').next().map(str::to_string), t.split('-').next_back().map(str::to_string));
    a == b || (a.contains("-linux-") && b.contains("-linux-") && ends(a) == ends(b))
}

/// The files with which Cargo locks its cache and notes what it used, which
/// it writes when offline too.
fn cargo_state() -> Vec<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cargo")));
    let Some(home) = home.and_then(|h| h.canonicalize().ok()) else { return Vec::new() };
    [".package-cache", ".package-cache-mutate", ".global-cache", ".global-cache-journal"].map(|f| home.join(f)).into()
}

fn missing() -> String {
    "`[rust] version = \"system\"` uses the installed Rust (cargo and rustc), which was not found; pin a release, such as `version = \"1.100.1\"`, for `dovy` to fetch it, or name them with DOVY_CARGO and DOVY_RUSTC".into()
}

/// The release `dovy` fetches when no Rust is installed and none is pinned.
const RELEASE: &str = "1.100.1";

/// Where Rust's releases are; `RUSTUP_DIST_SERVER` names a mirror, as for
/// rustup.
const DIST: &str = "https://static.rust-lang.org";

/// The kind of the lock file's entry for the toolchain.
const TOOLCHAIN: &str = "toolchain";

/// Whether the release `version` is what `[rust] version = "pin"` asks for:
/// `1.90` is any `1.90.x`.
fn fits(version: &str, pin: &str) -> bool {
    version == pin || version.strip_prefix(pin).is_some_and(|r| r.starts_with('.'))
}

/// The toolchain for `[rust] version`: `"system"` is the installed one; a
/// release is the installed one when it is that release, else the one in
/// `dovy`'s cache, fetched when it is not there; none is the installed one
/// when there is one. It has the standard library of `triple`. A release
/// that is fetched is recorded in the lock file of the project at `root`.
pub fn toolchain(pinned: Option<&str>, triple: &str, root: Option<&Path>) -> Result<Toolchain, String> {
    let installed = match (tool("cargo"), tool("rustc")) {
        (Some(cargo), Some(rustc)) => {
            let text = run(Command::new(&rustc).arg("-vV"), "`rustc -vV`")?;
            let field = |k: &str| {
                text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default()
            };
            Some(Toolchain { cargo, rustc, rustdoc: None, host: field("host:"), version: field("release:") })
        }
        _ => None,
    };
    let locked = root.and_then(|r| locked_release(r, pinned.unwrap_or(RELEASE)));
    let own = |release: &str| {
        let (tc, sum) = fetched(release, locked.as_ref(), triple)?;
        if let Some(r) = root {
            keep_release(r, &tc.version, &sum)?;
        }
        Ok::<_, String>(tc)
    };
    let mut chosen = match (pinned, installed) {
        (Some("system"), None) => return Err(missing()),
        (None | Some("system"), Some(tc)) => tc,
        (Some(v), Some(tc)) if fits(&tc.version, v) && locked.as_ref().is_none_or(|(l, _)| *l == tc.version) => tc,
        (v, _) => own(v.unwrap_or(RELEASE))?,
    };
    let minor: u32 = chosen.version.split('.').nth(1).and_then(|m| m.parse().ok()).unwrap_or(0);
    if !chosen.version.starts_with("1.") || minor < MIN_MINOR {
        return Err(format!("`import rust` needs Rust 1.{MIN_MINOR} or newer; the toolchain is {}", chosen.version));
    }
    // The installed one may lack the standard library of another target:
    // the same release from the cache has it, and the machine stays as it is.
    // Likewise for the source of that library, which a program for
    // WebAssembly compiles.
    let whole = |t: &Toolchain| {
        let Some(dir) = t.std_dir(triple) else { return false };
        !crate::targets::wasm(triple) || dir.join(STD_SOURCE).is_file()
    };
    if chosen.cross(triple) && !whole(&chosen) {
        let version = chosen.version.clone();
        let what = if chosen.std_dir(triple).is_some() { "source of its standard library" } else { "standard library" };
        chosen = own(&version).map_err(|e| {
            format!("the installed Rust {version} has no {what} for `{triple}`, and dovy cannot fetch it: {e}")
        })?;
    }
    Ok(chosen)
}

/// The source of Rust's standard library, from the folder of a target's
/// compiled one.
const STD_SOURCE: &str = "../../src/rust/library/std/Cargo.toml";

/// The release the lock file of the project at `root` holds for `pin`, and
/// the hash of its index.
fn locked_release(root: &Path, pin: &str) -> Option<(String, String)> {
    let foreign = dovy_pkg::lock::parse_foreign(&crate::lockfile::read(root)?).ok()?;
    let f = foreign.into_iter().find(|f| f.kind == TOOLCHAIN && f.name == "rust")?;
    let version = f.version.filter(|v| fits(v, pin))?;
    Some((version, f.sha256?))
}

/// Record the release `version` in the lock file of the project at `root`.
fn keep_release(root: &Path, version: &str, sum: &str) -> Result<(), String> {
    let old = crate::lockfile::read(root).unwrap_or_else(|| dovy_pkg::lock::HEADER.to_string());
    let mut foreign: Vec<_> =
        dovy_pkg::lock::parse_foreign(&old)?.into_iter().filter(|f| f.kind != TOOLCHAIN || f.name != "rust").collect();
    foreign.push(dovy_pkg::lock::Foreign {
        kind: TOOLCHAIN.into(),
        name: "rust".into(),
        source: format!("{DIST}/dist"),
        version: Some(version.into()),
        sha256: Some(sum.into()),
        ..Default::default()
    });
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
    if new != old {
        crate::lockfile::write(root, &new)?;
    }
    Ok(())
}

/// The triple of this machine's own Rust: a static `dovy` made for musl
/// also runs where the C library is glibc.
fn rust_host() -> String {
    let own = crate::targets::host_triple();
    let arch = own.split('-').next().unwrap_or("");
    if own.ends_with("-linux-musl") && !Path::new(&format!("/lib/ld-musl-{arch}.so.1")).exists() {
        return own.replace("-musl", "-gnu");
    }
    own.to_string()
}

/// A Rust release in `dovy`'s cache, `~/.dovy/cache/rust/<version>-<host>`,
/// with the standard library of `triple`, and the hash of the release's
/// index. What is missing is downloaded from Rust's own server: the index of
/// the release, which has to be the one the lock file names, holds the hash
/// of every archive.
fn fetched(release: &str, locked: Option<&(String, String)>, triple: &str) -> Result<(Toolchain, String), String> {
    let _held = crate::cachelock::hold();
    let host = rust_host();
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    let store = cache.join("rust");
    let exe = |n: &str| if cfg!(windows) { format!("{n}.exe") } else { n.to_string() };
    let std_of = |dir: &Path, t: &str| dir.join("lib").join("rustlib").join(t).join("lib");
    let made = |dir: &Path, version: &str| Toolchain {
        cargo: dir.join("bin").join(exe("cargo")),
        rustc: dir.join("bin").join(exe("rustc")),
        rustdoc: Some(dir.join("bin").join(exe("rustdoc"))),
        host: host.clone(),
        version: version.to_string(),
    };
    let sum_of = |dir: &Path| std::fs::read_to_string(dir.join(".index")).ok().map(|s| s.trim().to_string());
    let version = locked.map_or(release, |(v, _)| v.as_str());
    let wasm = crate::targets::wasm(triple);
    let dir = store.join(format!("{version}-{host}"));
    if let Some(sum) = sum_of(&dir)
        && locked.is_none_or(|(_, l)| *l == sum)
        && std_of(&dir, triple).is_dir()
        && (!wasm || std_of(&dir, triple).join(STD_SOURCE).is_file())
    {
        return Ok((made(&dir, version), sum));
    }
    if crate::OFFLINE.get().copied().unwrap_or(false) {
        return Err(format!("Rust {version} for {triple} is not in dovy's cache, and --offline does not fetch it"));
    }

    let server = std::env::var("RUSTUP_DIST_SERVER").ok().filter(|s| !s.trim().is_empty());
    let server = server.as_deref().unwrap_or(DIST).trim_end_matches('/');
    let url = format!("{server}/dist/channel-rust-{version}.toml");
    dovy_pkg::archive::forget(&url, &cache);
    let (bytes, sum) = dovy_pkg::archive::fetch(&url, &cache, false).map_err(|e| format!("Rust {version}: {e}"))?;
    dovy_pkg::archive::forget(&url, &cache);
    let sum = sum.trim_start_matches("sha256:").to_string();
    if let Some((_, l)) = locked
        && *l != sum
    {
        return Err(format!("the index of Rust {version} has the SHA-256 {sum}, but dovy.lock says {l}"));
    }
    let index: toml::Table =
        String::from_utf8_lossy(&bytes).parse().map_err(|e| format!("the index of Rust {version}: {e}"))?;
    let package = |name: &str| index.get("pkg").and_then(|p| p.get(name));
    let version = package("rust")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .and_then(|v| v.split(' ').next())
        .filter(|v| fits(v, version))
        .ok_or_else(|| format!("{url} is not the index of Rust {version}"))?
        .to_string();
    let dir = store.join(format!("{version}-{host}"));
    let ready = sum_of(&dir).is_some_and(|s| s == sum);

    // Made beside its place, which it takes once it is complete.
    let staging = store.join(format!(".{version}-{host}.partial"));
    let _ = std::fs::remove_dir_all(&staging);
    let root = if ready { dir.clone() } else { staging.join("rust") };
    let mut parts: Vec<(&str, &str)> = Vec::new();
    if !ready {
        parts.extend([("rustc", host.as_str()), ("cargo", host.as_str()), ("rust-std", host.as_str())]);
    }
    if triple != host && !std_of(&root, triple).is_dir() {
        parts.push(("rust-std", triple));
    }
    if wasm && !std_of(&root, triple).join(STD_SOURCE).is_file() {
        parts.push(("rust-src", "*"));
    }
    let install = || -> Result<(), String> {
        for (name, target) in parts {
            let part = package(name).and_then(|p| p.get("target")).and_then(|t| t.get(target));
            let text = |k: &str| part.and_then(|p| p.get(k)).and_then(|v| v.as_str());
            let (Some(from), Some(hash)) = (text("url"), text("hash")) else {
                return Err(match name {
                    "rust-std" => format!("Rust {version} has no standard library for `{target}`"),
                    _ => format!("Rust {version} has no `{name}` for this machine ({target})"),
                });
            };
            let from = from.replacen(DIST, server, 1);
            eprintln!("Downloading {from}");
            let (bytes, got) = dovy_pkg::archive::fetch(&from, &cache, false)?;
            dovy_pkg::archive::forget(&from, &cache);
            if got != format!("sha256:{hash}") {
                return Err(format!("{from} has the checksum {got}, but Rust's index says sha256:{hash}"));
            }
            let unpacked = staging.join("part");
            let _ = std::fs::remove_dir_all(&unpacked);
            dovy_pkg::archive::unpack(&from, &bytes, &unpacked)?;
            let inner = if name == "rust-std" { format!("rust-std-{target}") } else { name.to_string() };
            merge_tree(&unpacked.join(inner), &root).map_err(|e| format!("cannot install {from}: {e}"))?;
        }
        if !ready {
            std::fs::write(root.join(".index"), &sum)
                .and_then(|()| match std::fs::remove_dir_all(&dir) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => std::fs::rename(&root, &dir),
                })
                .map_err(|e| format!("cannot write {}: {e}", dir.display()))?;
        }
        Ok(())
    };
    let done = install();
    let _ = std::fs::remove_dir_all(&staging);
    done.map(|()| (made(&dir, &version), sum))
}

/// Move what is under `from` into `to`, their common directories merged.
fn merge_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() && dest.is_dir() {
            merge_tree(&entry.path(), &dest)?;
        } else {
            std::fs::rename(entry.path(), &dest)?;
        }
    }
    Ok(())
}

fn run(cmd: &mut Command, what: &str) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("cannot run {what}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{what} failed:\n{}", err.trim_end()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// For WebAssembly, Rust's standard library is built with the crates.
const BUILD_STD: &str = "build-std=std,panic_unwind";
const STD_CRATES: &str = "the crates that Rust's standard library is built from for WebAssembly";

/// A hash of the text, for the stamp.
fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Each file under `dir` with its size and time, so that changing the
/// code of a local crate builds the bridge again.
fn tree_state(dir: &Path, out: &mut String) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" {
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

fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The packages of a `Cargo.lock`, as the `rust` entries of `dovy.lock`:
/// each crate with its version, its source, its checksum and what it
/// depends on. The bridge crate itself is left out.
pub fn lock_entries(cargo_lock: &str) -> Result<Vec<dovy_pkg::lock::Foreign>, String> {
    let doc: toml::Table = cargo_lock.parse().map_err(|e| format!("Cargo.lock: {e}"))?;
    let mut out = Vec::new();
    for p in doc.get("package").and_then(|p| p.as_array()).map(Vec::as_slice).unwrap_or(&[]) {
        let s = |k: &str| p.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let name = s("name").unwrap_or_default();
        if name == BRIDGE {
            continue;
        }
        out.push(dovy_pkg::lock::Foreign {
            kind: "rust".into(),
            name,
            source: s("source").unwrap_or_else(|| "path".into()),
            version: s("version"),
            sha256: s("checksum"),
            requires: p
                .get("dependencies")
                .and_then(|d| d.as_array())
                .map(|d| d.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            ..Default::default()
        });
    }
    out.sort_by(|a, b| (&a.name, &a.version, &a.source).cmp(&(&b.name, &b.version, &b.source)));
    Ok(out)
}

/// The `Cargo.lock` of the `rust` entries of a lock file, or nothing when
/// there are none. Cargo adds the bridge crate itself.
pub fn cargo_lock_of(foreign: &[dovy_pkg::lock::Foreign]) -> String {
    let entries: Vec<_> = foreign.iter().filter(|f| f.kind == "rust").collect();
    if entries.is_empty() {
        return String::new();
    }
    let q = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut out = String::from(
        "# This file is automatically @generated by Cargo.\n# It is not intended for manual editing.\nversion = 4\n",
    );
    for f in entries {
        out.push_str(&format!(
            "\n[[package]]\nname = {}\nversion = {}\n",
            q(&f.name),
            q(f.version.as_deref().unwrap_or(""))
        ));
        if f.source != "path" {
            out.push_str(&format!("source = {}\n", q(&f.source)));
        }
        if let Some(c) = &f.sha256 {
            out.push_str(&format!("checksum = {}\n", q(c)));
        }
        if !f.requires.is_empty() {
            out.push_str("dependencies = [\n");
            for r in &f.requires {
                out.push_str(&format!(" {},\n", q(r)));
            }
            out.push_str("]\n");
        }
    }
    out
}

/// The `Cargo.lock` the lock file of the project at `root` holds.
fn locked(root: &Path) -> String {
    let lock = crate::lockfile::read(root).unwrap_or_default();
    dovy_pkg::lock::parse_foreign(&lock).map(|f| cargo_lock_of(&f)).unwrap_or_default()
}

/// Keep the crates Cargo resolved as the `rust` entries of the lock file
/// of the project at `root`, the other entries as they are.
fn keep_lock(root: &Path, cargo_lock: &str) -> Result<(), String> {
    let old = crate::lockfile::read(root).unwrap_or_else(|| dovy_pkg::lock::HEADER.to_string());
    let mut foreign: Vec<_> = dovy_pkg::lock::parse_foreign(&old)?.into_iter().filter(|f| f.kind != "rust").collect();
    foreign.extend(lock_entries(cargo_lock)?);
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
    if new != old {
        crate::lockfile::write(root, &new)?;
    }
    Ok(())
}

/// What makes the C code of a crate's build script build for another
/// machine: `CC_<target>`, `CFLAGS_<target>` and so on, as the `cc` and
/// `cmake` crates read them.
fn target_c_env(triple: &str) -> Result<Vec<(String, String)>, String> {
    let key = triple.replace('-', "_");
    let tc = crate::toolchain::current()?;
    let flags = tc.target_flags().join(" ");
    let mut out = Vec::new();
    for (k, v) in tc.build_env() {
        // The compiler alone, since its path may hold spaces, and its flags
        // apart, before those the user gives for this target.
        let own = match k.as_str() {
            "LDFLAGS" => continue,
            "CC" => Some("CFLAGS"),
            "CXX" => Some("CXXFLAGS"),
            _ => None,
        };
        let Some(own) = own else {
            out.push((format!("{k}_{key}"), v));
            continue;
        };
        out.push((format!("{k}_{key}"), v.strip_suffix(&flags).unwrap_or(&v).trim_end().to_string()));
        let name = format!("{own}_{key}");
        let given = std::env::var(&name).unwrap_or_default();
        out.push((name, format!("{flags} {given}").trim().to_string()));
    }
    Ok(out)
}

/// The crates the program holds, for its bill of materials: `name version
/// licence` by tabs, one a line.
const CRATES: &str = "crates.txt";

/// The crates of a `cargo metadata` whose code the bridge links, sorted: not
/// the procedural macros and what only build scripts and tests use, which
/// run on the machine that builds.
fn linked_crates(metadata: &str) -> Result<String, String> {
    let doc: serde_json::Value = serde_json::from_str(metadata).map_err(|e| format!("`cargo metadata`: {e}"))?;
    let list = |v: &serde_json::Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
    let packages: BTreeMap<String, serde_json::Value> =
        list(&doc, "packages").into_iter().map(|p| (p["id"].as_str().unwrap_or("").to_string(), p)).collect();
    let nodes: BTreeMap<String, serde_json::Value> =
        list(&doc["resolve"], "nodes").into_iter().map(|n| (n["id"].as_str().unwrap_or("").to_string(), n)).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![doc["resolve"]["root"].as_str().unwrap_or("").to_string()];
    let mut out = Vec::new();
    while let Some(id) = todo.pop() {
        let Some(p) = packages.get(&id) else { continue };
        if !seen.insert(id.clone())
            || list(p, "targets").iter().any(|t| list(t, "kind").iter().any(|k| k == "proc-macro"))
        {
            continue;
        }
        let text = |k: &str| p[k].as_str().unwrap_or("").to_string();
        if text("name") != BRIDGE {
            out.push(format!("{}\t{}\t{}\n", text("name"), text("version"), text("license").replace('/', " OR ")));
        }
        for d in nodes.get(&id).map(|n| list(n, "deps")).unwrap_or_default() {
            if list(&d, "dep_kinds").iter().any(|k| k["kind"].is_null()) {
                todo.push(d["pkg"].as_str().unwrap_or("").to_string());
            }
        }
    }
    out.sort();
    Ok(out.concat())
}

/// The crates the program of `unit` holds, with their versions and licences;
/// none when it imports none.
pub fn crates(unit: &Unit) -> Vec<(String, String, String)> {
    if !unit.files.iter().any(|f| f.package == "std.rustbridge" || f.package.ends_with(".std.rustbridge")) {
        return Vec::new();
    }
    let text = std::fs::read_to_string(unit.out_dir.join("rust").join(CRATES)).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut parts = l.split('\t').map(str::to_string);
            Some((parts.next()?, parts.next()?, parts.next()?))
        })
        .collect()
}

/// A TOML key: bare when it can be.
fn toml_key(k: &str) -> String {
    if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        k.to_string()
    } else {
        quoted(k)
    }
}

/// A value as one line of TOML: tables inline, their keys in order
/// (compiler/src/driver/rustbridge.dovy writes the same).
fn inline(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => quoted(s),
        toml::Value::Integer(n) => n.to_string(),
        toml::Value::Float(f) => f.to_string(),
        toml::Value::Boolean(b) => b.to_string(),
        toml::Value::Datetime(d) => d.to_string(),
        toml::Value::Array(a) => format!("[{}]", a.iter().map(inline).collect::<Vec<_>>().join(", ")),
        toml::Value::Table(t) => {
            let mut keys: Vec<&String> = t.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys.iter().map(|k| format!("{} = {}", toml_key(k), inline(&t[*k]))).collect();
            if parts.is_empty() { "{}".into() } else { format!("{{ {} }}", parts.join(", ")) }
        }
    }
}

/// The `Cargo.toml` of the bridge crate.
fn bridge_manifest(deps: &BTreeMap<String, toml::Value>) -> String {
    let mut lines = String::new();
    for (k, v) in deps {
        lines.push_str(&format!("{} = {}\n", toml_key(k), inline(v)));
    }
    format!(
        "# Written by `dovy` for `import rust` (chapter 15.4): the program's bridge to its Rust crates.\n\
         [package]\nname = \"{BRIDGE}\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
         [lib]\npath = \"src/lib.rs\"\ncrate-type = [\"staticlib\"]\n\n\
         [dependencies]\n{lines}\n\
         [profile.release]\npanic = \"unwind\"\nopt-level = 3\ndebug = false\nincremental = false\n\n\
         # A workspace of its own, whatever lies above it.\n[workspace]\n"
    )
}

/// A crate the bridge itself calls (Tokio, serde) as it depends on it: the
/// name it goes by, and its line of the manifest. The program's own entry
/// when it has one, whose source it must share.
fn own_entry(deps: &BTreeMap<String, toml::Value>, name: &str, feature: &str) -> (String, String) {
    let own = deps.iter().find(|(k, v)| v.get("package").and_then(|p| p.as_str()).unwrap_or(k) == name);
    let (key, parts, features) = match own {
        Some((k, toml::Value::Table(t))) => {
            let features = t.get("features").and_then(|f| f.as_array()).cloned().unwrap_or_default();
            let parts: Vec<String> = t
                .iter()
                .filter(|(k, _)| *k != "features")
                .map(|(k, v)| format!("{} = {}", toml_key(k), inline(v)))
                .collect();
            (k.clone(), parts, features)
        }
        Some((k, v)) => (k.clone(), vec![format!("version = {}", inline(v))], Vec::new()),
        None => (name.to_string(), vec!["version = \"1\"".to_string()], Vec::new()),
    };
    let mut features: Vec<String> = features.iter().map(inline).collect();
    features.push(format!("\"{feature}\""));
    let line = format!("{} = {{ {}, features = [{}] }}\n", toml_key(&key), parts.join(", "), features.join(", "));
    (key, line)
}

/// Adds a package of bindings for each Rust module the unit's files
/// import, and the bridge to the link.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    // The Rust modules imported, the scopes importing any, and the
    // projects that do.
    let mut targets: Vec<String> = Vec::new();
    let mut scopes: Vec<Option<usize>> = Vec::new();
    let mut projects: Vec<PathBuf> = Vec::new();
    let mut first: Option<usize> = None;
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("rust") || f.generated {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            if imp.lang != "rust" {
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
    let wrap = |e: String| format!("{shown}: `import rust`: {e}");
    let triple = rust_triple(crate::targets::current());
    if triple.contains("apple") && !(cfg!(target_os = "macos") && triple.contains("darwin")) {
        return Err(wrap(format!(
            "Rust crates are not linked into programs for `{triple}` yet: this release links them for Linux, Windows, the BSDs, WebAssembly and, on a Mac, macOS (chapter 15.4)"
        )));
    }
    let wasm = crate::targets::wasm(triple);

    // The crates: the root project's entry wins over a dependency's; the
    // root project's `[rust] version` pins the toolchain.
    let mut deps: BTreeMap<String, toml::Value> = BTreeMap::new();
    let mut pinned: Option<String> = None;
    let root = unit.root.clone().or_else(|| projects.first().cloned());
    let mut ordered = projects.clone();
    if let Some(r) = &root {
        ordered.retain(|p| p != r);
        ordered.insert(0, r.clone());
    }
    let mut local_state = String::new();
    let mut listed: Vec<(String, String)> = Vec::new();
    for (n, dir) in ordered.iter().enumerate() {
        let (version, found) = manifest(dir).map_err(wrap)?;
        if n == 0 {
            pinned = version;
        }
        for i in instances(dir).map_err(wrap)? {
            if !listed.contains(&i) {
                listed.push(i);
            }
        }
        for (key, v) in found {
            if let Some(p) = v.get("path").and_then(|p| p.as_str()) {
                tree_state(Path::new(p), &mut local_state);
            }
            deps.entry(key).or_insert(v);
        }
    }
    // Each module comes from a crate the manifests name.
    let mut crate_of: BTreeMap<String, String> = BTreeMap::new();
    for t in &targets {
        let name = t.split("::").next().unwrap_or("");
        // A renamed crate (`package = ...`) goes by its key, as in Rust.
        let key = deps.keys().find(|k| crate_name(k) == name).cloned();
        match key {
            Some(k) => {
                crate_of.insert(t.clone(), k);
            }
            None => {
                return Err(wrap(format!(
                    "the crate `{name}` is not in [rust-dependencies]; add it with `dovy add --rust {name}`"
                )));
            }
        }
    }

    let tc = toolchain(pinned.as_deref(), triple, root.as_deref()).map_err(wrap)?;
    let dir = unit.out_dir.join("rust");
    let bridge = dir.join("bridge");
    let target_dir = dir.join("target");
    let gen_dir = dir.join("gen");
    let offline = crate::OFFLINE.get().copied().unwrap_or(false);
    let cross = tc.cross(triple);
    let mut c_env = target_c_env(triple).map_err(wrap)?;
    if wasm {
        c_env.push(wasm_flags(triple));
    }
    let cargo_cmd = |args: &[&str]| {
        let mut c = tc.cargo();
        c.args(args).current_dir(&bridge).env("CARGO_TARGET_DIR", &target_dir).env_remove("RUSTFLAGS");
        if offline {
            c.arg("--offline");
        }
        c
    };

    // What runs the crates' own code: everything is fetched by then.
    let confined_cmd = |args: &[&str]| {
        let mut c = tc.confined_cargo(&dir);
        c.args(args).arg("--offline");
        c.current_dir(&bridge).env("CARGO_TARGET_DIR", &target_dir).env_remove("RUSTFLAGS");
        c.envs(c_env.iter().map(|(k, v)| (k, v)));
        c
    };

    let manifest_text = bridge_manifest(&deps);
    let lock = root.as_deref().map(locked).unwrap_or_default();
    let mut wanted: Vec<(String, String)> = targets
        .iter()
        .map(|t| {
            let package =
                ForeignImport { lang: "rust".into(), target: t.clone(), alias: None, target_range: Default::default() }
                    .package();
            (t.clone(), package)
        })
        .collect();
    wanted.sort();
    // The generic functions used, as earlier builds found them.
    let uses = std::fs::read_to_string(dir.join(USES)).unwrap_or_default();
    let libs_file = dir.join("native-libs.txt");
    let object = dir.join(if triple.contains("windows") { "dovyrs.lib" } else { "dovyrs.o" });
    let stamp_text = format!(
        "{}\n{} {triple}\n{manifest_text}\n{}\n{local_state}\n{:?}\n{}\n{uses}",
        hash(GENERATOR),
        tc.version,
        hash(&lock),
        wanted,
        listed.iter().map(|(c, t)| format!("{c}={t}")).collect::<Vec<_>>().join("\n"),
    );
    let stamp = dir.join("stamp");
    let fresh = std::fs::read_to_string(&stamp).is_ok_and(|s| s == stamp_text)
        && dir.join(CRATES).is_file()
        && object.is_file()
        && libs_file.is_file()
        && wanted.iter().all(|(_, p)| dir.join(format!("{p}.dovy")).is_file());
    if !fresh {
        let _ = std::fs::remove_file(&stamp);
        write_if_changed(&bridge.join("Cargo.toml"), &manifest_text)?;
        if lock.is_empty() {
            let _ = std::fs::remove_file(bridge.join("Cargo.lock"));
        } else {
            write_if_changed(&bridge.join("Cargo.lock"), &lock)?;
        }
        let lib_rs = bridge.join("src").join("lib.rs");
        if !lib_rs.is_file() {
            write_if_changed(&lib_rs, "")?;
        }
        // Resolve: Cargo completes the lock with what the manifests add.
        let resolve = || run(&mut cargo_cmd(&["metadata", "--format-version", "1"]), "`cargo metadata`").map_err(wrap);
        let graph = resolve()?;
        let used = |name: &str| graph.contains(&format!("{{\"name\":\"{name}\",\"version\":\"1."));
        // What the bridge calls itself, when the crates use it: Tokio, to run
        // what they start on it, and serde, for Dovy's types.
        let serde = if used("serde") { "serde" } else { "serde_core" };
        let mut own = Vec::new();
        let threads = if wasm { "rt" } else { "rt-multi-thread" };
        for (option, name, feature) in [("-tokio", "tokio", threads), ("-serde", serde, "std")] {
            if used(name) {
                let (key, line) = own_entry(&deps, name, feature);
                own.push((option, crate_name(&key), line));
            }
        }
        let mut lines: String = own.iter().map(|o| o.2.as_str()).collect();
        if crate::targets::web(triple) && graph.contains("{\"name\":\"getrandom\",\"version\":\"0.2.") {
            lines.push_str(OLD_RANDOM);
        }
        if !lines.is_empty() {
            write_if_changed(
                &bridge.join("Cargo.toml"),
                &format!("{manifest_text}\n[target.'cfg(all())'.dependencies]\n{lines}"),
            )?;
            resolve()?;
        }
        // Rust's own library is compiled too, and needs crates of its own.
        // Asked for without the network first: they are fetched only once.
        if wasm {
            let fetch = |alone: bool| {
                let mut c = cargo_cmd(&["fetch", "--locked", "--target", triple, "-Z", BUILD_STD]);
                if alone && !offline {
                    c.arg("--offline");
                }
                run(c.env("RUSTC_BOOTSTRAP", "1"), "`cargo fetch`")
            };
            if let Err(e) = fetch(true) {
                if offline {
                    return Err(wrap(format!(
                        "{STD_CRATES} are not on this machine, and --offline does not fetch them: build once without it\n{e}"
                    )));
                }
                fetch(false).map_err(|e| {
                    wrap(format!("{STD_CRATES} could not be fetched, which needs the network the first time\n{e}"))
                })?;
            }
        }
        // What the bill of materials lists (18.12).
        let shown = run(
            confined_cmd(&["metadata", "--format-version", "1", "--locked", "--filter-platform", triple])
                .env("CARGO_TERM_COLOR", "never"),
            "`cargo metadata`",
        )
        .map_err(wrap)?;
        write_if_changed(&dir.join(CRATES), &linked_crates(&shown).map_err(wrap)?)?;
        // Each imported crate's API, as rustdoc's JSON.
        let mut docs: BTreeMap<String, PathBuf> = BTreeMap::new();
        for key in crate_of.values() {
            if docs.contains_key(key) {
                continue;
            }
            let package = deps.get(key).and_then(|v| v.get("package")).and_then(|p| p.as_str()).unwrap_or(key);
            let mut c = confined_cmd(&["rustdoc", "--locked", "--lib", "-p", package]);
            if cross {
                c.args(["--target", triple]);
            }
            c.args(["--", "-Z", "unstable-options", "--output-format", "json"]).env("RUSTC_BOOTSTRAP", "1");
            run(&mut c, &format!("reading the API of the crate `{key}` with rustdoc")).map_err(wrap)?;
            let doc_dir = if cross { target_dir.join(triple).join("doc") } else { target_dir.join("doc") };
            // rustdoc names the file after the library, which may differ
            // from the package (`package = ...`, or a `[lib] name`).
            let file = [crate_name(package), crate_name(key)]
                .iter()
                .map(|n| doc_dir.join(format!("{n}.json")))
                .find(|p| p.is_file())
                .ok_or_else(|| wrap(format!("rustdoc wrote no JSON for the crate `{key}` in {}", doc_dir.display())))?;
            docs.insert(key.clone(), file);
        }
        // The bindings and the bridge's code.
        let gen_exe = generator(&tc, &gen_dir).map_err(wrap)?;
        let mut args: Vec<OsString> = vec!["-out".into(), dir.clone().into()];
        for (option, name, _) in &own {
            args.extend([(*option).into(), name.into()]);
        }
        for (t, p) in &wanted {
            let key = &crate_of[t];
            // In Rust code the crate goes by its key in [rust-dependencies].
            let rust_path = match t.split_once("::") {
                Some((_, rest)) => format!("{}::{rest}", crate_name(key)),
                None => crate_name(key),
            };
            args.push(format!("{rust_path}={p}={}", docs[key].display()).into());
        }
        for (c, t) in &listed {
            args.extend(["-instance".into(), format!("{c}={t}").into()]);
        }
        for u in uses.lines() {
            args.extend(["-use".into(), u.into()]);
        }
        let generate = |more: &[OsString]| -> Result<String, String> {
            run(Command::new(&gen_exe).args(&args).args(more), "the Rust bridge generator").map_err(wrap)?;
            let code =
                std::fs::read_to_string(dir.join("lib.rs")).map_err(|e| wrap(format!("cannot read lib.rs: {e}")))?;
            write_if_changed(&lib_rs, &code)?;
            Ok(code)
        };
        let mut code = generate(&[])?;
        // The bridge, as a static library. Without colors, whatever
        // `CARGO_TERM_COLOR` says: a line of the output is read below.
        let mut c = confined_cmd(&[
            "rustc",
            "--color",
            "never",
            "--message-format",
            "json-render-diagnostics",
            "--locked",
            "--release",
            "--lib",
        ]);
        if cross {
            c.args(["--target", triple]);
        }
        if wasm {
            c.args(["-Z", BUILD_STD]).env("RUSTC_BOOTSTRAP", "1");
        }
        let built = dir.join("bridge.ll");
        c.args(["--", "--print", "native-static-libs"]).arg(format!("--emit=llvm-ir={}", built.display()));
        if wasm {
            c.arg(format!("--emit=obj={}", dir.join(OWN_OBJECT).display()));
        }
        let mut out = c.output().map_err(|e| wrap(format!("cannot run cargo: {e}")))?;
        // A function whose call Rust refuses is left out, and listed with
        // those not bound: one of them never costs the whole crate. The
        // compiler finds some errors only once others are gone.
        for _ in 0..8 {
            if out.status.success() {
                break;
            }
            let errors = dir.join("errors.txt");
            std::fs::write(&errors, &out.stderr)
                .map_err(|e| wrap(format!("cannot write {}: {e}", errors.display())))?;
            let next = generate(&["-refused".into(), errors.into()])?;
            if next == code {
                break;
            }
            code = next;
            out = c.output().map_err(|e| wrap(format!("cannot run cargo: {e}")))?;
        }
        let err = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            let why = if err.contains("custom build command") {
                "\nnote: the build scripts of crates run with no network (12.11)"
            } else {
                ""
            };
            return Err(wrap(format!("building the Rust crates failed:\n{}{why}", err.trim_end())));
        }
        // Again, now that the code Rust made of each function is known: the
        // simplest are called without the bridge's care (`leaves`).
        code = generate(&["-built".into(), built.into()])?;
        let native = err
            .lines()
            .find_map(|l| l.split_once("native-static-libs:").map(|(_, r)| r.trim().to_string()))
            .unwrap_or_default();
        // The prelinked object holds what Rust's library needs of C's.
        let native = if wasm { "" } else { &native };
        let native = native_libs(native, &String::from_utf8_lossy(&out.stdout), triple);
        let lib_dir = if cross { target_dir.join(triple).join("release") } else { target_dir.join("release") };
        let archive = if crate::targets::msvc(triple) { format!("{BRIDGE}.lib") } else { format!("lib{BRIDGE}.a") };
        if wasm {
            let std_dir = tc.std_dir(triple).unwrap_or_default();
            prelink_wasm(&lib_dir.join(archive), &object, &std_dir, &gen_exe).map_err(wrap)?;
        } else {
            prelink(&lib_dir.join(archive), &object, triple, &code).map_err(wrap)?;
        }
        write_if_changed(&libs_file, &native.join("\n"))?;
        // Rust carries the unwinder a static musl program links; a system
        // often has none of that name.
        if native.iter().any(|l| l == "-lunwind") {
            let carried = tc
                .rustc()
                .args(["--print", "target-libdir", "--target", triple])
                .output()
                .map(|o| Path::new(String::from_utf8_lossy(&o.stdout).trim()).join("self-contained/libunwind.a"));
            if let Ok(from) = carried
                && from.is_file()
            {
                std::fs::copy(&from, dir.join(UNWINDER))
                    .map_err(|e| wrap(format!("cannot copy {}: {e}", from.display())))?;
            }
        }
        // The crates Cargo resolved, kept in the lock file.
        if let (Some(r), Ok(now)) = (&root, std::fs::read_to_string(bridge.join("Cargo.lock"))) {
            keep_lock(r, &now).map_err(wrap)?;
        }
        let lock_now = root.as_deref().map(locked).unwrap_or_default();
        let stamp_text = stamp_text.replacen(&hash(&lock), &hash(&lock_now), 1);
        let _ = std::fs::write(&stamp, stamp_text);
    }

    // Every scope that imports from Rust sees every binding.
    for (target, package) in &wanted {
        let path = dir.join(format!("{package}.dovy"));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        for scope in &scopes {
            let full = match scope.and_then(|s| unit.scopes.get(s)) {
                Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
                _ => package.clone(),
            };
            unit.files.push(File {
                display: format!("<rust \"{target}\">"),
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
    unit.c_libs.link.push(object.display().to_string());
    let native = std::fs::read_to_string(&libs_file).unwrap_or_default();
    for l in native.lines() {
        if l == "-lunwind" && dir.join(UNWINDER).is_file() {
            unit.c_libs.link.push(dir.join(UNWINDER).display().to_string());
        } else {
            unit.c_libs.link.push(l.to_string());
        }
    }
    Ok(())
}

/// What the program links for the crates: the libraries `rustc` names, after
/// the directories where the crates' build scripts, in Cargo's messages, say
/// they are. The C library, its start files and the compiler's own are the
/// linker's.
fn native_libs(named: &str, messages: &str, triple: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in messages.lines().filter(|l| l.contains("\"build-script-executed\"")) {
        let Ok(m) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        for p in m["linked_paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str()) {
            let dir = match p.split_once('=') {
                Some(("native" | "all", d)) => d,
                Some(("dependency" | "crate" | "framework", _)) => continue,
                _ => p,
            };
            let flag = format!("-L{dir}");
            if !out.contains(&flag) {
                out.push(flag);
            }
        }
    }
    let mingw = triple.ends_with("windows-gnu");
    for l in named.split_whitespace() {
        let l = match l.strip_suffix(".lib") {
            Some(name) if triple.contains("windows") && !l.contains(['/', '\\']) => format!("-l{name}"),
            _ => l.to_string(),
        };
        let own = l == "-lc"
            || l.starts_with("/defaultlib:")
            || (mingw
                && matches!(
                    l.as_str(),
                    "-lgcc"
                        | "-lgcc_eh"
                        | "-lgcc_s"
                        | "-lmingw32"
                        | "-lmingwex"
                        | "-lmsvcrt"
                        | "-lucrt"
                        | "-l:libpthread.a"
                ));
        if !own {
            out.push(l);
        }
    }
    out
}

/// The generic functions of Rust crates that the program uses, a line
/// `PACKAGE=largest<Int>` each, beside the bridge.
const USES: &str = "uses.txt";

/// Rust's own unwinder, beside the bridge that needs it (musl targets).
const UNWINDER: &str = "libunwind.a";

/// The instances of generic Rust functions that `program` uses and the
/// bridge does not have (15.4): added to `uses.txt`, for the bridge to be
/// made again. An instance Rust refuses is an error.
fn new_uses(dir: &Path, program: &dovy_mir::Program) -> Result<bool, String> {
    let said = std::fs::read_to_string(dir.join("generics.txt")).unwrap_or_default();
    let mut templates: Vec<(&str, &str)> = Vec::new();
    let mut made: BTreeMap<(&str, &str), &str> = BTreeMap::new();
    for l in said.lines() {
        match l.split('\t').collect::<Vec<_>>().as_slice() {
            ["T", package, name] => templates.push((package, name)),
            ["I", package, instance, why] => {
                made.insert((package, instance), why);
            }
            _ => {}
        }
    }
    let mut new = String::new();
    let mut wrong = Vec::new();
    for f in &program.functions {
        let Some((name, _)) = f.name.split_once('<').filter(|_| f.symbol.contains("__rust_")) else { continue };
        let of = |p: &str| f.symbol.contains(&format!("{}{p}", p.len()));
        let Some((package, _)) = templates.iter().find(|(p, n)| *n == name && of(p)) else { continue };
        match made.get(&(*package, f.name.as_str())) {
            None => {
                let line = format!("{package}={}\n", f.name);
                if !new.contains(&line) {
                    new.push_str(&line);
                }
            }
            Some(why) if !why.is_empty() => {
                let module = package.trim_start_matches("__rust_").replace("__", "::");
                wrong.push(format!("the Rust function `{module}::{}` cannot be used: {why}", f.name));
            }
            Some(_) => {}
        }
    }
    if !wrong.is_empty() {
        wrong.sort();
        wrong.dedup();
        return Err(wrong.join("\nerror: "));
    }
    if new.is_empty() {
        return Ok(false);
    }
    let path = dir.join(USES);
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    std::fs::write(&path, before + &new).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
}

/// `unit` with its Rust bridge made again, when `program` uses a generic
/// Rust function at types the bridge does not have.
pub fn with_uses(unit: &Unit, program: &dovy_mir::Program) -> Result<Option<Unit>, String> {
    let bound = |f: &File| f.generated && f.display.starts_with("<rust \"");
    let Some(dir) = unit.files.iter().find(|f| bound(f)).and_then(|f| f.path.parent()) else { return Ok(None) };
    if !new_uses(dir, program)? {
        return Ok(None);
    }
    let mut again = unit.clone();
    // A release build and a test change where they write once loaded; the
    // bridge stays where it is.
    again.out_dir = dir.parent().map(Path::to_path_buf).unwrap_or_default();
    // The files are added again, in the same places: after the others.
    let link = again.c_libs.link.len();
    let count = again.files.len();
    add_bindings(&mut again)?;
    let made: Vec<File> = again.files.split_off(count);
    again.file_scope.truncate(count.min(again.file_scope.len()));
    again.c_libs.link.truncate(link);
    let mut made = made.into_iter();
    for f in again.files.iter_mut().filter(|f| bound(f)) {
        if let Some(new) = made.next() {
            *f = new;
        }
    }
    again.out_dir = unit.out_dir.clone();
    Ok(Some(again))
}

/// `dovy bind rust CRATE[::module]`: write the package `import rust` makes
/// for a crate of the project's `[rust-dependencies]` to `out`
/// (`bindings/<name>` by default), to read it or to start a curated wrapper
/// from; `import rust` never needs it. Gives what it says when done.
pub fn bind(module: &str, name: Option<&str>, out: Option<&Path>) -> Result<String, String> {
    if module.is_empty() || !module.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':') {
        return Err(format!("`{module}` is not a Rust crate or module: write `serde_json` or `regex::bytes`"));
    }
    let here = std::env::current_dir().map_err(|e| format!("cannot read the current folder: {e}"))?;
    let root = project_of(&here.join("dovy.toml")).ok_or(
        "`dovy bind rust` reads the crates of a project: run it in one, with the crate in [rust-dependencies]",
    )?;
    let name = name.unwrap_or_else(|| module.rsplit("::").next().unwrap_or(module));
    let first = name.chars().next().unwrap_or('0');
    if !(first.is_ascii_alphabetic() || first == '_') || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("`{name}` cannot name a package: use letters, digits and `_`"));
    }
    let out = out.map_or_else(|| PathBuf::from("bindings").join(name), Path::to_path_buf);
    // A program that only imports it, built beside the project's own builds.
    let work = root.join("target").join("bind");
    let file = work.join("bind.dovy");
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot create {}: {e}", work.display()))?;
    std::fs::write(&file, format!("import rust \"{module}\"\n"))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    let unit = crate::project::load(Some(&file), crate::targets::current(), &work, &Default::default())?;
    let shown = format!("<rust \"{module}\">");
    let made =
        unit.files.iter().find(|f| f.display == shown).ok_or_else(|| format!("nothing was bound for `{module}`"))?;
    std::fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let package = out.join(format!("{name}.dovy"));
    std::fs::write(&package, &made.text).map_err(|e| format!("cannot write {}: {e}", package.display()))?;
    let left = made.text.lines().filter(|l| l.starts_with("// - `")).count();
    Ok(format!(
        "Wrote {} from the Rust module {module} ({left} not bound, listed at the end of the package)",
        package.display()
    ))
}

/// The target of Rust whose library fits `triple`'s programs: those for
/// WASI are modules of its first version.
fn rust_triple(triple: &str) -> &str {
    if crate::targets::wasi(triple) { "wasm32-wasip1" } else { triple }
}

/// How Cargo compiles for WebAssembly: panics unwind, with the standard's
/// exceptions, for which Rust's library is compiled too (the one Rust
/// comes with ends the program instead), and in a page the crate
/// `getrandom` asks the bridge.
fn wasm_flags(triple: &str) -> (String, String) {
    let mut flags = "-Cpanic=unwind -Cllvm-args=-wasm-use-legacy-eh=false".to_string();
    if crate::targets::web(triple) {
        flags.push_str(" --cfg getrandom_backend=\"custom\"");
    }
    (format!("CARGO_TARGET_{}_RUSTFLAGS", triple.replace('-', "_").to_uppercase()), flags)
}

/// What makes `getrandom` 0.2 ask the bridge; later versions are told by a
/// flag of the compiler.
const OLD_RANDOM: &str = "dovy-getrandom = { package = \"getrandom\", version = \"0.2\", features = [\"custom\"] }\n";

/// The object of the bridge's own code, beside the library that holds it
/// and all of Rust's.
const OWN_OBJECT: &str = "bridge.o";

/// As [`prelink`], for WebAssembly: the bridge's own code and what it needs
/// of the crates, of Rust's library and, under WASI, of the C library Rust
/// comes with. No tool of LLVM hides a function of such an object: the
/// bridge generator does.
fn prelink_wasm(archive: &Path, object: &Path, std_dir: &Path, generator: &Path) -> Result<(), String> {
    let mut c = crate::toolchain::wasm_ld()?;
    c.args(["-r", "--strip-debug"]).arg(object.with_file_name(OWN_OBJECT)).arg(archive);
    // Under WASI, the C library and the unwinder Rust comes with.
    let own = std_dir.join("self-contained");
    c.args(["libunwind.a", "libc.a"].map(|n| own.join(n)).iter().filter(|p| p.is_file()));
    run(c.arg("-o").arg(object), "linking the Rust bridge")?;
    run(Command::new(generator).arg("-hide").arg(object), "hiding the Rust bridge's standard library").map(|_| ())
}

/// The C functions the bridge's code defines, `dovyrs_*`.
fn exported(code: &str) -> Vec<&str> {
    code.lines()
        .filter_map(|l| l.strip_prefix("pub extern \"C\" fn "))
        .map(|l| l.split(['(', '<']).next().unwrap_or("").trim())
        .filter(|n| n.starts_with("dovyrs_"))
        .collect()
}

/// The bridge's static library as one relocatable object that exports
/// only the bridge's functions (`dovyrs_*`): its copy of Rust's standard
/// library, which defines what the Dovy runtime's Rust code also defines
/// (`rust_eh_personality`, the compiler's builtins), stays inside it.
fn prelink(archive: &Path, object: &Path, triple: &str, code: &str) -> Result<(), String> {
    if triple.contains("apple") {
        // Apple's linker hides what the list does not name. It also takes
        // the list as what is needed: only the archive's members the bridge
        // reaches come in, not the compiler's builtins written in assembly,
        // which would keep the program's linker from leaving out a function
        // that nothing calls (their code is not in sections of its own).
        let names = exported(code);
        if names.is_empty() {
            return Err("the Rust bridge has no functions".into());
        }
        let list = object.with_extension("exports");
        let text: String = names.iter().map(|n| format!("_{n}\n")).collect();
        std::fs::write(&list, text).map_err(|e| format!("cannot write {}: {e}", list.display()))?;
        let arch = if triple.starts_with("aarch64") { "arm64" } else { "x86_64" };
        let linker = std::env::var_os("DOVY_LINKER").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("cc"));
        let mut c = Command::new(linker);
        c.args(["-nostdlib", "-r", "-arch", arch]);
        c.arg(format!("-Wl,-exported_symbols_list,{}", list.display())).arg(archive).arg("-o").arg(object);
        return run(&mut c, "linking the Rust bridge").map(|_| ());
    }
    if triple.contains("windows") {
        // COFF has no relocatable link: the archive itself, of which the
        // linker takes what the program reaches. The runtime holds no copy
        // of Rust's standard library, so the bridge's is the only one. It
        // has the function MinGW's unwinder asks what to do with a panic,
        // by the same name, which does nothing: the bridge's is renamed.
        if triple.ends_with("windows-gnu") {
            let objcopy = match std::env::var_os("DOVY_OBJCOPY") {
                Some(p) => PathBuf::from(p),
                None => crate::toolchain::current()?.llvm("llvm-objcopy")?,
            };
            return run(
                Command::new(objcopy)
                    .args(["--redefine-sym", "rust_eh_personality=dovyrs_eh_personality"])
                    .arg(archive)
                    .arg(object),
                "hiding the Rust bridge's standard library",
            )
            .map(|_| ());
        }
        return std::fs::copy(archive, object)
            .map(|_| ())
            .map_err(|e| format!("cannot copy {}: {e}", archive.display()));
    }
    let whole = object.with_extension("whole.o");
    let tc = crate::toolchain::current()?;
    // For another machine, LLVM's tools, which read any target's objects.
    let of = |var: &str, own: &str, llvm: &str| match std::env::var_os(var) {
        Some(p) => Ok(PathBuf::from(p)),
        None if tc.cross => tc.llvm(llvm),
        None => Ok(PathBuf::from(own)),
    };
    let ld = of("DOVY_LD", "ld", "ld.lld")?;
    let mut c = Command::new(&ld);
    c.arg("-r").arg("--whole-archive").arg(archive).arg("--no-whole-archive").arg("-o").arg(&whole);
    run(&mut c, "linking the Rust bridge")?;
    let objcopy = of("DOVY_OBJCOPY", "objcopy", "llvm-objcopy")?;
    run(
        Command::new(&objcopy)
            .args(["-w", "--keep-global-symbol=dovyrs_*"])
            // The data a function's unwinding tables use to find the
            // personality is shared by name between objects (a COMDAT
            // group): the bridge's own, renamed, stays with its personality.
            .args(["--redefine-sym", "DW.ref.rust_eh_personality=DW.ref.dovyrs_eh_personality"])
            .arg(&whole)
            .arg(object),
        "hiding the Rust bridge's standard library",
    )?;
    let _ = std::fs::remove_file(&whole);
    Ok(())
}

/// The bridge generator, built for this machine into `dir` when its
/// source changed.
fn generator(tc: &Toolchain, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let src = dir.join("main.rs");
    let exe = dir.join(if cfg!(windows) { "dovy-rustbridge.exe" } else { "dovy-rustbridge" });
    let stale = std::fs::read_to_string(&src).map_or(true, |t| t != GENERATOR) || !exe.is_file();
    if stale {
        std::fs::write(&src, GENERATOR).map_err(|e| format!("cannot write {}: {e}", src.display()))?;
        run(
            tc.rustc().args(["--edition", "2021", "-O", "-o"]).arg(&exe).arg(&src),
            "building the Rust bridge generator",
        )?;
    }
    Ok(exe)
}

/// What `dovy add --rust` is asked for.
#[derive(Debug, Clone, Default)]
pub struct AddRust {
    /// `serde_json`, maybe with a requirement: `serde_json@1.0`.
    pub spec: Option<String>,
    pub path: Option<String>,
    pub git: Option<String>,
    pub tag: Option<String>,
    pub branch: Option<String>,
    pub rev: Option<String>,
    pub features: Vec<String>,
    pub no_default_features: bool,
}

/// A TOML string.
fn quoted(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// The `[package] name` of the crate in `dir`.
fn package_name(dir: &Path) -> Result<String, String> {
    let path = dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&path).map_err(|_| format!("{} has no Cargo.toml", dir.display()))?;
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    doc.get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{} names no package; a workspace's crates are added one by one", path.display()))
}

/// `dovy add --rust` in the project at `root`: the entry written into
/// `[rust-dependencies]`, a toolchain pinned in `[rust]` when none is, the
/// crate graph resolved by Cargo into the lock file. What to say.
pub fn add_rust(root: &Path, a: &AddRust, offline: bool) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let doc: toml::Table = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let pinned = doc.get("rust").and_then(|g| g.get("version")).and_then(|v| v.as_str()).map(str::to_string);
    let triple = crate::targets::current();
    let tc = toolchain(pinned.as_deref(), triple, Some(root))?;
    let (name, req) = match a.spec.as_deref() {
        Some(s) => match s.split_once('@') {
            Some((n, r)) => (Some(n.to_string()), Some(r.to_string())),
            None => (Some(s.to_string()), None),
        },
        None => (None, None),
    };
    let mut fields: Vec<(&str, String)> = Vec::new();
    let key = if let Some(p) = &a.path {
        let found = package_name(&root.join(p))?;
        if let Some(n) = &name
            && crate_name(n) != crate_name(&found)
        {
            return Err(format!("{p} holds the crate `{found}`, not `{n}`"));
        }
        fields.push(("path", quoted(p)));
        found
    } else {
        let name = name.ok_or("name a crate, such as `dovy add --rust serde_json`, or give --path")?;
        // Cargo finds the version and checks the features, in a crate of
        // its own.
        let scratch = std::env::temp_dir().join(format!("dovy-rust-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("src"))
            .map_err(|e| format!("cannot create {}: {e}", scratch.display()))?;
        std::fs::write(scratch.join("src/lib.rs"), "").map_err(|e| format!("cannot write: {e}"))?;
        std::fs::write(
            scratch.join("Cargo.toml"),
            "[package]\nname = \"dovy-add\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n",
        )
        .map_err(|e| format!("cannot write: {e}"))?;
        let mut c = tc.cargo();
        c.arg("add").current_dir(&scratch).env("CARGO_TARGET_DIR", scratch.join("target"));
        match &a.git {
            Some(g) => {
                c.args(["--git", g]);
                for (flag, v) in [("--tag", &a.tag), ("--branch", &a.branch), ("--rev", &a.rev)] {
                    if let Some(v) = v {
                        c.args([flag, v]);
                    }
                }
                c.arg(&name);
            }
            None => {
                c.arg(match &req {
                    Some(r) => format!("{name}@{r}"),
                    None => name.clone(),
                });
            }
        }
        if !a.features.is_empty() {
            c.args(["--features", &a.features.join(",")]);
        }
        if a.no_default_features {
            c.arg("--no-default-features");
        }
        if offline {
            c.arg("--offline");
        }
        let out = c.output().map_err(|e| format!("cannot run cargo: {e}"))?;
        let added = std::fs::read_to_string(scratch.join("Cargo.toml")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&scratch);
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let err = err.lines().filter(|l| l.trim_start().starts_with("error")).collect::<Vec<_>>().join("\n");
            return Err(format!("Cargo cannot add the crate `{name}`:\n{}", err.trim_end()));
        }
        let added: toml::Table = added.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
        let entry = added.get("dependencies").and_then(|d| d.as_table()).and_then(|d| d.get(&name)).cloned();
        let version = match &entry {
            Some(toml::Value::String(v)) => Some(v.clone()),
            Some(toml::Value::Table(t)) => t.get("version").and_then(|v| v.as_str()).map(str::to_string),
            _ => None,
        };
        if a.git.is_none() {
            fields.push(("version", quoted(&version.unwrap_or_else(|| "*".into()))));
        }
        if let Some(g) = &a.git {
            fields.push(("git", quoted(g)));
            for (k, v) in [("tag", &a.tag), ("branch", &a.branch), ("rev", &a.rev)] {
                if let Some(v) = v {
                    fields.push((k, quoted(v)));
                }
            }
        }
        name
    };
    if !a.features.is_empty() {
        let list: Vec<String> = a.features.iter().map(|f| quoted(f)).collect();
        fields.push(("features", format!("[{}]", list.join(", "))));
    }
    if a.no_default_features {
        fields.push(("default-features", "false".into()));
    }
    let value = if fields.len() == 1 && fields[0].0 == "version" {
        fields[0].1.clone()
    } else {
        let parts: Vec<String> = fields.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        format!("{{ {} }}", parts.join(", "))
    };

    let mut edit: toml_edit::DocumentMut = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let table = edit
        .entry("rust-dependencies")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or("[rust-dependencies] in dovy.toml is not a table")?;
    if table.contains_key(&key) {
        return Err(format!("`{key}` is already a Rust dependency; remove it first with `dovy remove --rust {key}`"));
    }
    let item: toml_edit::Value = value.parse().map_err(|e| format!("cannot write the entry of `{key}`: {e}"))?;
    table.insert(&key, toml_edit::value(item));
    let mut said = vec![format!(
        "Added rust {key} {}",
        fields
            .iter()
            .find(|(k, _)| *k == "version" || *k == "path" || *k == "git")
            .map(|(_, v)| v.trim_matches('"').to_string())
            .unwrap_or_default()
    )];
    if pinned.is_none() {
        let rust = edit
            .entry("rust")
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_mut()
            .ok_or("[rust] in dovy.toml is not a table")?;
        rust.insert("version", toml_edit::value(tc.version.clone()));
        said.push(format!("  rust     {} (pinned toolchain; none was set)", tc.version));
    }
    let before = text.clone();
    std::fs::write(root.join("dovy.toml"), edit.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))?;
    // The graph, resolved and locked.
    match resolve(root, &tc, offline) {
        Ok(crates) => {
            let mut shown: Vec<String> = Vec::new();
            for (n, v) in crates.iter().filter(|(n, _)| *n == key).chain(crates.iter().filter(|(n, _)| *n != key)) {
                shown.push(format!("{n} {v}"));
            }
            said.push(format!("  resolve  {}", shown.join(", ")));
        }
        Err(e) => {
            let _ = std::fs::write(root.join("dovy.toml"), before);
            return Err(e);
        }
    }
    said.push(format!("  use      import rust \"{}\"", crate_name(&key)));
    Ok(said.join("\n"))
}

/// Cargo's resolution of the `[rust-dependencies]` of the project at
/// `root`, kept in its lock file: each crate and its version, by name.
fn resolve(root: &Path, tc: &Toolchain, offline: bool) -> Result<Vec<(String, String)>, String> {
    let (_, deps) = manifest(root)?;
    let dir = root.join("target").join("dev").join("rust");
    let bridge = dir.join("bridge");
    write_if_changed(&bridge.join("Cargo.toml"), &bridge_manifest(&deps))?;
    let lock = locked(root);
    if lock.is_empty() {
        let _ = std::fs::remove_file(bridge.join("Cargo.lock"));
    } else {
        write_if_changed(&bridge.join("Cargo.lock"), &lock)?;
    }
    let lib_rs = bridge.join("src").join("lib.rs");
    if !lib_rs.is_file() {
        write_if_changed(&lib_rs, "")?;
    }
    let mut c = tc.cargo();
    c.args(["metadata", "--format-version", "1"]).current_dir(&bridge).env("CARGO_TARGET_DIR", dir.join("target"));
    if offline {
        c.arg("--offline");
    }
    run(&mut c, "`cargo metadata`")?;
    let now =
        std::fs::read_to_string(bridge.join("Cargo.lock")).map_err(|e| format!("Cargo wrote no Cargo.lock: {e}"))?;
    keep_lock(root, &now)?;
    let mut out: Vec<(String, String)> =
        lock_entries(&now)?.into_iter().map(|f| (f.name, f.version.unwrap_or_default())).collect();
    out.sort();
    Ok(out)
}

/// `dovy remove --rust <crate>`: what to say.
pub fn remove_rust(root: &Path, name: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let found =
        doc.get_mut("rust-dependencies").and_then(|t| t.as_table_mut()).is_some_and(|t| t.remove(name).is_some());
    if !found {
        return Err(format!("`{name}` is not a Rust dependency"));
    }
    std::fs::write(root.join("dovy.toml"), doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))?;
    // Its crates leave the lock file.
    let lock = crate::lockfile::read(root).unwrap_or_default();
    if let Ok(foreign) = dovy_pkg::lock::parse_foreign(&lock)
        && foreign.iter().any(|f| f.kind == "rust")
    {
        let tc = manifest(root)
            .ok()
            .and_then(|(v, deps)| (!deps.is_empty()).then_some(v))
            .map(|v| toolchain(v.as_deref(), crate::targets::current(), Some(root)));
        match tc {
            Some(Ok(tc)) => {
                let _ = resolve(root, &tc, true);
            }
            _ => {
                let kept: Vec<_> = foreign.into_iter().filter(|f| f.kind != "rust" && f.kind != TOOLCHAIN).collect();
                let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&lock)?, &kept);
                crate::lockfile::write(root, &new)?;
            }
        }
    }
    Ok(format!("Removed rust {name}"))
}
