// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! C libraries that `dovy` builds itself (chapter 12.11): from a Git
//! repository with CMake, Meson, `configure` or Make. Each is pinned in
//! `dovy.lock`, built once per commit, options and target into the
//! cache, without network access where the system can forbid it, and
//! linked statically.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::lock::Foreign;
use dovy_pkg::manifest::{CDep, CSource, Select};

use crate::cimport::CLibs;

/// Changing how libraries are built makes every cached build stale.
const BUILDER: &str = concat!("dovy-cbuild 1 ", env!("CARGO_PKG_VERSION"));

/// What resolving and building the C libraries gave.
pub struct Built {
    pub libs: CLibs,
    /// Their lock file entries.
    pub lock: Vec<Foreign>,
}

/// Build the `[c-dependencies]` that come from source, reusing what the
/// lock file pins and the cache holds.
pub fn build(
    deps: &[CDep],
    locked: &[Foreign],
    triple: &str,
    offline: bool,
    update: Option<&[String]>,
) -> Result<Built, String> {
    let mut out = Built { libs: CLibs::default(), lock: Vec::new() };
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    if deps.iter().all(|d| matches!(d.source, CSource::System(_))) {
        return Ok(out);
    }
    // A library is built once in the cache, for every project that names
    // it: one `dovy` at a time.
    let _cache = crate::cachelock::hold();
    // Libraries are built for the target, with its toolchain (chapter 23.4).
    let tc = crate::toolchain::for_target(triple)?;
    for d in deps {
        if let CSource::Conan(reference) = &d.source {
            let old = locked.iter().find(|f| f.kind == "c" && f.name == d.key && f.source == "conan");
            let updating = update.is_some_and(|u| u.is_empty() || u.iter().any(|n| n == &d.key));
            let version = reference.split_once('/').map(|(_, v)| v.to_string());
            let pinned = old.filter(|f| f.version == version && !updating).map(|f| f.requires.clone());
            if pinned.is_none() && offline {
                return Err(format!(
                    "C dependency `{}`: {reference} is not in dovy.lock and --offline forbids fetching it",
                    d.key
                ));
            }
            let (libs, requires) = conan(d, reference, pinned.as_deref(), &cache, &tc)?;
            out.libs.cflags.extend(libs.cflags);
            out.libs.link.extend(libs.link);
            out.lock.push(Foreign {
                kind: "c".into(),
                name: d.key.clone(),
                source: "conan".into(),
                version,
                requires,
                ..Default::default()
            });
            continue;
        }
        if let CSource::Vcpkg(port) = &d.source {
            let old = locked.iter().find(|f| f.kind == "c" && f.name == d.key && f.source == "vcpkg");
            let updating = update.is_some_and(|u| u.is_empty() || u.iter().any(|n| n == &d.key));
            let baseline = old.filter(|_| !updating).and_then(|f| f.baseline.clone());
            if baseline.is_none() && offline {
                return Err(format!(
                    "C dependency `{}`: {port} is not in dovy.lock and --offline forbids fetching it",
                    d.key
                ));
            }
            let (prefix, baseline, version) = vcpkg(d, port, baseline, &cache, &tc)?;
            add_flags(d, &prefix, &mut out.libs)?;
            out.lock.push(Foreign {
                kind: "c".into(),
                name: d.key.clone(),
                source: "vcpkg".into(),
                version: Some(version),
                baseline: Some(baseline),
                ..Default::default()
            });
            continue;
        }
        if let CSource::Archive { url, sha256 } = &d.source {
            let old = locked.iter().find(|f| f.kind == "c" && f.name == d.key && f.source == format!("archive+{url}"));
            let ctx = |e: String| format!("C dependency `{}`: {e}", d.key);
            let (bytes, sum) = dovy_pkg::archive::fetch(url, &cache, offline).map_err(ctx)?;
            let want = sha256.as_ref().map(|s| format!("sha256:{s}")).or_else(|| old.and_then(|f| f.sha256.clone()));
            if let Some(w) = want
                && w != sum
            {
                return Err(ctx(format!("{url} has the checksum {sum}, but {w} is required; the archive changed")));
            }
            let prefix = build_one(d, &sum, &cache, &tc, |src| dovy_pkg::archive::unpack(url, &bytes, src))?;
            add_flags(d, &prefix, &mut out.libs)?;
            out.lock.push(Foreign {
                kind: "c".into(),
                name: d.key.clone(),
                source: format!("archive+{url}"),
                sha256: Some(sum),
                ..Default::default()
            });
            continue;
        }
        let CSource::Git { url, select, .. } = &d.source else { continue };
        let source = format!("git+{url}");
        let old = locked.iter().find(|f| f.kind == "c" && f.name == d.key && f.source == source);
        let updating = update.is_some_and(|u| u.is_empty() || u.iter().any(|n| n == &d.key));
        let still = |f: &&Foreign| match select {
            Select::Tag(t) => f.tag.as_deref() == Some(t.as_str()),
            Select::Branch(b) => f.branch.as_deref() == Some(b.as_str()),
            Select::Rev(r) => f.commit.as_deref().is_some_and(|c| c.starts_with(r.as_str())),
            Select::Newest | Select::Version(_) => f.tag.is_some(),
        };
        let pinned = old.filter(still).filter(|_| !updating).and_then(|f| f.commit.clone());
        let (commit, tag) = match pinned {
            Some(c) => {
                if !offline || !built_before(&cache, d, &c, triple) {
                    dovy_pkg::git::fetch(url, &c, &cache).map_err(|e| format!("C dependency `{}`: {e}", d.key))?;
                }
                (c, old.and_then(|f| f.tag.clone()))
            }
            None if offline => {
                return Err(format!(
                    "C dependency `{}`: {url} is not in dovy.lock and --offline forbids fetching it",
                    d.key
                ));
            }
            None => resolve(&format!("C dependency `{}`", d.key), url, select, &cache)?,
        };
        let entry = Foreign {
            kind: "c".into(),
            name: d.key.clone(),
            source,
            tag,
            branch: match select {
                Select::Branch(b) => Some(b.clone()),
                _ => None,
            },
            commit: Some(commit.clone()),
            ..Default::default()
        };
        let prefix = build_one(d, &commit, &cache, &tc, |src| dovy_pkg::git::checkout(url, &commit, &cache, src))?;
        add_flags(d, &prefix, &mut out.libs)?;
        out.lock.push(entry);
    }
    Ok(out)
}

/// The vcpkg triplet of the target, static.
fn vcpkg_triplet(triple: &str) -> Result<&'static str, String> {
    let arch = if triple.starts_with("x86_64") {
        "x64"
    } else if triple.starts_with("aarch64") {
        "arm64"
    } else {
        return Err(format!("vcpkg has no triplet for {triple}"));
    };
    let os = if triple.ends_with("linux-gnu") {
        "linux"
    } else if triple.contains("apple") {
        "osx"
    } else if crate::targets::msvc(triple) {
        "windows"
    } else if triple.ends_with("windows-gnu") {
        "mingw"
    } else if crate::targets::android(triple) {
        "android"
    } else {
        return Err(format!(
            "vcpkg has no triplet for {}; build the library from Git or an archive instead",
            crate::targets::name_of(triple)
        ));
    };
    Ok(match (arch, os) {
        ("x64", "linux") => "x64-linux",
        ("arm64", "linux") => "arm64-linux",
        ("x64", "osx") => "x64-osx",
        ("arm64", "osx") => "arm64-osx",
        ("x64", "android") => "x64-android",
        ("arm64", "android") => "arm64-android",
        ("x64", "windows") => "x64-windows-static-md",
        ("arm64", "windows") => "arm64-windows-static-md",
        ("x64", _) => "x64-mingw-static",
        _ => "arm64-mingw-static",
    })
}

/// A vcpkg triplet that builds static libraries for the target with
/// `clang` and `lld`: the triplet, and the CMake toolchain it chains to.
fn write_triplet(dir: &Path, name: &str, tc: &crate::toolchain::Toolchain) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let toolchain = dir.join(format!("{name}.toolchain.cmake"));
    let mut text = String::from("# Written by dovy: the target's LLVM toolchain (chapter 23.4).\n");
    for d in tc.cmake_defines() {
        let Some((k, v)) = d.trim_start_matches("-D").split_once('=') else { continue };
        text.push_str(&format!("set({k} \"{v}\")\n"));
    }
    // The flags stay for every try-compile too.
    text.push_str(
        "set(CMAKE_TRY_COMPILE_PLATFORM_VARIABLES CMAKE_C_COMPILER_TARGET CMAKE_CXX_COMPILER_TARGET CMAKE_SYSROOT)\n",
    );
    std::fs::write(&toolchain, text).map_err(|e| format!("cannot write {}: {e}", toolchain.display()))?;
    let arch = if tc.triple.starts_with("aarch64") { "arm64" } else { "x64" };
    let system = if tc.triple.contains("windows") {
        "MinGW"
    } else if tc.triple.contains("apple") {
        "Darwin"
    } else {
        "Linux"
    };
    let triplet = format!(
        "set(VCPKG_TARGET_ARCHITECTURE {arch})\nset(VCPKG_CRT_LINKAGE dynamic)\nset(VCPKG_LIBRARY_LINKAGE static)\n\
         set(VCPKG_CMAKE_SYSTEM_NAME {system})\nset(VCPKG_CHAINLOAD_TOOLCHAIN_FILE \"{}\")\nset(VCPKG_BUILD_TYPE release)\n",
        toolchain.display()
    );
    let path = dir.join(format!("{name}.cmake"));
    std::fs::write(&path, triplet).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// vcpkg: `VCPKG_ROOT` when it holds one, otherwise a clone of its
/// registry that `dovy` keeps in its own directory and bootstraps the
/// first time it is needed.
fn vcpkg_root() -> Result<PathBuf, String> {
    let exe = if cfg!(windows) { "vcpkg.exe" } else { "vcpkg" };
    if let Some(r) = std::env::var_os("VCPKG_ROOT").map(PathBuf::from)
        && r.join(exe).is_file()
    {
        return Ok(r);
    }
    let root = dovy_pkg::resolve::dovy_home().join("tools").join("vcpkg");
    if root.join(exe).is_file() {
        return Ok(root);
    }
    let run = |cmd: &mut Command, what: &str| -> Result<(), String> {
        let o = cmd.output().map_err(|e| format!("cannot run {what}: {e}"))?;
        if !o.status.success() {
            return Err(format!("{what} failed:\n{}", String::from_utf8_lossy(&o.stderr)));
        }
        Ok(())
    };
    if !root.join(".git").is_dir() {
        eprintln!("   Fetching vcpkg into {}", root.display());
        let _ = std::fs::remove_dir_all(&root);
        run(
            Command::new("git")
                .args(["clone", "-q", "--filter=tree:0", "https://github.com/microsoft/vcpkg"])
                .arg(&root),
            "`git clone` of vcpkg (vcpkg needs Git installed)",
        )?;
    }
    let boot = if cfg!(windows) { root.join("bootstrap-vcpkg.bat") } else { root.join("bootstrap-vcpkg.sh") };
    run(Command::new(boot).arg("-disableMetrics").current_dir(&root), "bootstrapping vcpkg")?;
    Ok(root)
}

/// Install a vcpkg port in manifest mode, against `baseline` or the
/// registry's newest commit; its install prefix, the baseline and the
/// port's version.
fn vcpkg(
    d: &CDep,
    port: &str,
    baseline: Option<String>,
    cache: &Path,
    tc: &crate::toolchain::Toolchain,
) -> Result<(PathBuf, String, String), String> {
    let ctx = |e: String| format!("C dependency `{}`: {e}", d.key);
    let root = vcpkg_root().map_err(ctx)?;
    // A cross build has a triplet of its own, which builds every port with
    // the target's LLVM toolchain (vcpkg's own cross triplets want GCC
    // cross compilers).
    let triplet = if tc.cross {
        format!("dovy-{}", crate::targets::name_of(&tc.triple))
    } else {
        vcpkg_triplet(&tc.triple).map_err(ctx)?.to_string()
    };
    let triplet = triplet.as_str();
    let git = |args: &[&str]| -> Result<String, String> {
        let o =
            Command::new("git").arg("-C").arg(&root).args(args).output().map_err(|e| format!("cannot run git: {e}"))?;
        if !o.status.success() {
            return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&o.stderr)));
        }
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let baseline = match baseline {
        Some(b) => b,
        None => {
            // The registry's newest commit becomes the baseline.
            let _ = git(&["fetch", "-q", "origin"]);
            git(&["rev-parse", "FETCH_HEAD"]).or_else(|_| git(&["rev-parse", "HEAD"])).map_err(ctx)?
        }
    };
    let key = format!("{BUILDER}\nvcpkg\n{port}\n{baseline}\n{:?}\n{:?}\n{triplet}", d.version, d.features);
    let dir = cache.join("c").join(&dovy_pkg::hex_digest(key.as_bytes())[..24]);
    let prefix = dir.join("installed").join(triplet);
    if !dir.join("built").is_file() {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut dep = serde_json::json!({ "name": port });
        if !d.features.is_empty() {
            dep["features"] = serde_json::json!(d.features);
        }
        if let Some(v) = &d.version {
            dep["version>="] = serde_json::json!(v.trim_start_matches(">="));
        }
        let manifest = serde_json::json!({ "dependencies": [dep], "builtin-baseline": baseline });
        std::fs::write(dir.join("vcpkg.json"), manifest.to_string())
            .map_err(|e| format!("cannot write the cache: {e}"))?;
        if tc.cross {
            write_triplet(&dir.join("triplets"), triplet, tc).map_err(ctx)?;
        }
        eprintln!("   Building C library {} (vcpkg, {port})", d.key);
        let exe = root.join(if cfg!(windows) { "vcpkg.exe" } else { "vcpkg" });
        let o = Command::new(exe)
            .arg("install")
            .arg(format!("--x-manifest-root={}", dir.display()))
            .arg(format!("--x-install-root={}", dir.join("installed").display()))
            .arg(format!("--triplet={triplet}"))
            .args(tc.cross.then(|| format!("--overlay-triplets={}", dir.join("triplets").display())))
            .arg("--disable-metrics")
            .env("VCPKG_ROOT", &root)
            .env("VCPKG_DISABLE_METRICS", "1")
            .output()
            .map_err(|e| ctx(format!("cannot run vcpkg: {e}")))?;
        let log = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let _ = std::fs::write(dir.join("build.log"), &log);
        if !o.status.success() {
            let tail: Vec<&str> = log.lines().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect();
            return Err(ctx(format!("`vcpkg install` failed:\n{}", tail.join("\n"))));
        }
        std::fs::write(dir.join("built"), &baseline).map_err(|e| format!("cannot write the cache: {e}"))?;
    }
    // The installed version, from the port's control file in vcpkg's
    // status database.
    let status = std::fs::read_to_string(dir.join("installed").join("vcpkg").join("status")).unwrap_or_default();
    let version = status
        .split("\n\n")
        .find(|para| para.lines().any(|l| l == format!("Package: {port}")) && !para.contains("\nFeature:"))
        .and_then(|para| para.lines().find_map(|l| l.strip_prefix("Version: ")))
        .unwrap_or("")
        .to_string();
    Ok((prefix, baseline, version))
}

/// The Conan of this machine, or one `dovy` installs into its own
/// directory with Python's `venv` the first time it is needed.
fn conan_tool() -> Result<PathBuf, String> {
    const VERSION: &str = "2.32.0";
    if let Some(p) = std::env::var_os("DOVY_CONAN") {
        return Ok(PathBuf::from(p));
    }
    let works = |p: &Path| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("version 2."))
    };
    if works(Path::new("conan")) {
        return Ok(PathBuf::from("conan"));
    }
    let venv = dovy_pkg::resolve::dovy_home().join("tools").join(format!("conan-{VERSION}"));
    let bin = venv.join(if cfg!(windows) { "Scripts/conan.exe" } else { "bin/conan" });
    if works(&bin) {
        return Ok(bin);
    }
    eprintln!("   Installing Conan {VERSION} into {}", venv.display());
    let python = if cfg!(windows) { "python" } else { "python3" };
    let run = |cmd: &mut Command, what: &str| -> Result<(), String> {
        let o = cmd.output().map_err(|e| format!("cannot run {what}: {e}; Conan needs Python 3"))?;
        if !o.status.success() {
            return Err(format!("{what} failed:\n{}", String::from_utf8_lossy(&o.stderr)));
        }
        Ok(())
    };
    run(Command::new(python).args(["-m", "venv"]).arg(&venv), "creating Python's venv for Conan")?;
    let pip = venv.join(if cfg!(windows) { "Scripts/pip.exe" } else { "bin/pip" });
    run(Command::new(pip).args(["install", "--quiet", &format!("conan=={VERSION}")]), "installing Conan")?;
    if !works(&bin) {
        return Err(format!("Conan was installed into {} but does not run", venv.display()));
    }
    Ok(bin)
}

/// Install a Conan reference and its dependencies, static and of the
/// release build type, into a directory of the cache; the flags that use
/// them and the graph's references with their revisions, which pin it.
fn conan(
    d: &CDep,
    reference: &str,
    pinned: Option<&[String]>,
    cache: &Path,
    tc: &crate::toolchain::Toolchain,
) -> Result<(CLibs, Vec<String>), String> {
    let conan = conan_tool().map_err(|e| format!("C dependency `{}`: {e}", d.key))?;
    let home = cache.join("conan");
    let in_home = |args: &[&str]| -> Result<std::process::Output, String> {
        Command::new(&conan)
            .args(args)
            .env("CONAN_HOME", &home)
            .output()
            .map_err(|e| format!("C dependency `{}`: cannot run Conan: {e}", d.key))
    };
    if !home.join("profiles").join("default").is_file() {
        in_home(&["profile", "detect"])?;
    }
    // One directory per pinned graph and options; a graph resolved anew is
    // moved to its pinned directory once its revisions are known.
    let dir_for = |pinned: Option<&[String]>| {
        let key = format!("{BUILDER}\nconan\n{reference}\n{pinned:?}\n{:?}\n{}", d.options, tc.triple);
        cache.join("c").join(&dovy_pkg::hex_digest(key.as_bytes())[..24])
    };
    let mut dir = dir_for(pinned);
    let lockfile = dir.join("conan.lock");
    if !dir.join("built").is_file() {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut args: Vec<String> = vec![
            "install".into(),
            format!("--requires={reference}"),
            "--build=missing".into(),
            "-s".into(),
            "build_type=Release".into(),
            "-o".into(),
            "*:shared=False".into(),
            "-g".into(),
            "PkgConfigDeps".into(),
            "-of".into(),
            dir.display().to_string(),
            "--lockfile-out".into(),
            lockfile.display().to_string(),
        ];
        let name = reference.split('/').next().unwrap_or(reference);
        for (k, v) in &d.options {
            let v = match v.as_str() {
                "ON" => "True",
                "OFF" => "False",
                v => v,
            };
            args.push("-o".into());
            args.push(format!("{name}/*:{k}={v}"));
        }
        args.extend(tc.conan_host_args());
        if let Some(requires) = pinned {
            let pinned_lock = dir.join("pinned.lock");
            let list: Vec<String> = requires.iter().map(|r| format!("\"{r}\"")).collect();
            let text = format!(
                "{{\"version\": \"0.5\", \"requires\": [{}], \"build_requires\": [], \"python_requires\": [], \"config_requires\": []}}",
                list.join(", ")
            );
            std::fs::write(&pinned_lock, text).map_err(|e| format!("cannot write the cache: {e}"))?;
            args.push("--lockfile".into());
            args.push(pinned_lock.display().to_string());
        }
        eprintln!("   Building C library {} (Conan, {reference})", d.key);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let o = in_home(&refs)?;
        let log = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let _ = std::fs::write(dir.join("build.log"), &log);
        if !o.status.success() {
            let tail: Vec<&str> = log.lines().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect();
            return Err(format!("C dependency `{}`: `conan install` failed:\n{}", d.key, tail.join("\n")));
        }
        std::fs::write(dir.join("built"), reference).map_err(|e| format!("cannot write the cache: {e}"))?;
    }
    let text = std::fs::read_to_string(&lockfile).map_err(|e| format!("cannot read {}: {e}", lockfile.display()))?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{} is not JSON: {e}", lockfile.display()))?;
    let requires: Vec<String> = json
        .get("requires")
        .and_then(|r| r.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if pinned.is_none() {
        let to = dir_for(Some(&requires));
        if !to.join("built").is_file() {
            let _ = std::fs::remove_dir_all(&to);
            if std::fs::rename(&dir, &to).is_ok() {
                // The pkg-config files name the packages in Conan's cache,
                // not this directory, so they still hold.
                dir = to;
            }
        }
    }
    // The package's pkg-config file, or each of them for one Conan splits.
    let name = reference.split('/').next().unwrap_or(reference);
    let pcs: Vec<String> = if dir.join(format!("{name}.pc")).is_file() {
        vec![name.to_string()]
    } else {
        let mut all: Vec<String> = std::fs::read_dir(&dir)
            .map(|r| {
                r.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "pc"))
                    .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                    .collect()
            })
            .unwrap_or_default();
        all.sort();
        all
    };
    let mut libs = CLibs::default();
    for pc in pcs {
        let o = Command::new("pkg-config")
            .args(["--static", "--cflags", "--libs", &pc])
            .env("PKG_CONFIG_LIBDIR", &dir)
            .env("PKG_CONFIG_PATH", "")
            .output()
            .map_err(|e| format!("C dependency `{}`: cannot run pkg-config: {e}", d.key))?;
        if !o.status.success() {
            return Err(format!(
                "C dependency `{}`: pkg-config cannot read {pc}.pc: {}",
                d.key,
                String::from_utf8_lossy(&o.stderr)
            ));
        }
        let words: Vec<String> = String::from_utf8_lossy(&o.stdout).split_whitespace().map(str::to_string).collect();
        let dirs: Vec<PathBuf> = words.iter().filter_map(|w| w.strip_prefix("-L")).map(PathBuf::from).collect();
        for w in words {
            if w.starts_with("-I") || w.starts_with("-D") {
                if !libs.cflags.contains(&w) {
                    libs.cflags.push(w);
                }
            } else if let Some(n) = w.strip_prefix("-l") {
                // A library Conan built is linked by its path.
                let archive = dirs.iter().map(|d| d.join(format!("lib{n}.a"))).find(|p| p.is_file());
                let w = archive.map_or(w.clone(), |a| a.display().to_string());
                if !libs.link.contains(&w) {
                    libs.link.push(w);
                }
            }
        }
    }
    Ok((libs, requires))
}

/// The commit a dependency's tag, branch or revision names, fetched, and
/// its tag.
pub fn resolve(what: &str, url: &str, select: &Select, cache: &Path) -> Result<(String, Option<String>), String> {
    let ctx = |e: String| format!("{what}: {e}");
    let (refname, tag) = match select {
        Select::Tag(t) => (format!("refs/tags/{t}"), Some(t.clone())),
        Select::Branch(b) => (format!("refs/heads/{b}"), None),
        Select::Rev(r) if r.len() == 40 => (r.clone(), None),
        Select::Rev(r) => (dovy_pkg::git::resolve_prefix(url, r, cache).map_err(ctx)?, None),
        Select::Newest | Select::Version(_) => {
            let refs = dovy_pkg::git::list_refs(url, cache).map_err(ctx)?;
            let newest = refs
                .iter()
                .filter_map(|r| r.name.strip_prefix("refs/tags/"))
                .filter_map(|t| {
                    let v = dovy_pkg::version::Version::parse(t.strip_prefix('v').unwrap_or(t))?;
                    v.pre.is_empty().then_some((v, t))
                })
                .max_by(|a, b| a.0.cmp(&b.0))
                .map(|(_, t)| t.to_string())
                .ok_or_else(|| format!("{what}: {url} has no version tag; give `tag`, `branch` or `rev`"))?;
            (format!("refs/tags/{newest}"), Some(newest))
        }
    };
    let commit = dovy_pkg::git::fetch(url, &refname, cache).map_err(ctx)?;
    Ok((commit, tag))
}

/// Where a build of `d` at `commit` is kept: one directory per commit,
/// build system, options and compiler.
fn build_dir(cache: &Path, d: &CDep, commit: &str, triple: &str) -> PathBuf {
    let cc = std::env::var("CC").unwrap_or_default();
    let key = format!("{BUILDER}\n{commit}\n{:?}\n{:?}\n{:?}\n{triple}\n{cc}", d.build, d.options, d.libs);
    cache.join("c").join(&dovy_pkg::hex_digest(key.as_bytes())[..24])
}

fn built_before(cache: &Path, d: &CDep, commit: &str, triple: &str) -> bool {
    build_dir(cache, d, commit, triple).join("built").is_file()
}

/// Build `d` at `commit` (a Git commit, or an archive's checksum) unless
/// the cache has it, with `fetch` writing its sources; its install prefix.
fn build_one(
    d: &CDep,
    commit: &str,
    cache: &Path,
    tc: &crate::toolchain::Toolchain,
    fetch: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let dir = build_dir(cache, d, commit, &tc.triple);
    let prefix = dir.join("prefix");
    if dir.join("built").is_file() {
        return Ok(prefix);
    }
    let _ = std::fs::remove_dir_all(&dir);
    let src = dir.join("src");
    let work = dir.join("build");
    let fetched = |to: &Path| fetch(to).map_err(|e| format!("C dependency `{}`: {e}", d.key));
    // An archive that holds the library built, for this target.
    if d.build.as_deref() == Some("none") {
        eprintln!("   Unpacking C library {} ({})", d.key, crate::targets::name_of(&tc.triple));
        fetched(&prefix)?;
        std::fs::write(dir.join("built"), commit).map_err(|e| format!("cannot write the cache: {e}"))?;
        return Ok(prefix);
    }
    fetched(&src)?;
    let url = match &d.source {
        CSource::Git { url, .. } | CSource::Archive { url, .. } => url.as_str(),
        _ => "",
    };
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot create {}: {e}", work.display()))?;
    let system = match d.build.as_deref() {
        Some(b) => b,
        None if src.join("CMakeLists.txt").is_file() => "cmake",
        None if src.join("meson.build").is_file() => "meson",
        None if src.join("configure").is_file() => "configure",
        None if src.join("Makefile").is_file() || src.join("makefile").is_file() => "make",
        None => {
            return Err(format!(
                "C dependency `{}`: {url} has no CMakeLists.txt, meson.build, configure or Makefile at its root; say how to build it with `build`",
                d.key
            ));
        }
    };
    if crate::targets::msvc(&tc.triple) && matches!(system, "configure" | "make") {
        return Err(format!(
            "C dependency `{}`: {system} builds need a Unix shell and compiler, which MSVC targets do not have; \
             use the library's CMake or Meson build (`build = \"cmake\"`), or vcpkg",
            d.key
        ));
    }
    let target = if tc.cross { format!(", for {}", crate::targets::name_of(&tc.triple)) } else { String::new() };
    eprintln!("   Building C library {} ({system}, {}{target})", d.key, &commit.trim_start_matches("sha256:")[..12]);
    let p = prefix.display().to_string();
    let jobs = std::thread::available_parallelism().map_or(4, |n| n.get()).to_string();
    let defines = |dash_d: bool| -> Vec<String> {
        d.options.iter().map(|(k, v)| if dash_d { format!("-D{k}={v}") } else { format!("--{k}={v}") }).collect()
    };
    let steps: Vec<(Vec<String>, PathBuf)> = match system {
        "cmake" => {
            let mut configure = vec![
                "cmake".to_string(),
                "-S".into(),
                src.display().to_string(),
                "-B".into(),
                work.display().to_string(),
                "-DCMAKE_BUILD_TYPE=Release".into(),
                format!("-DCMAKE_INSTALL_PREFIX={p}"),
                "-DCMAKE_INSTALL_LIBDIR=lib".into(),
                "-DBUILD_SHARED_LIBS=OFF".into(),
                "-DBUILD_TESTING=OFF".into(),
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON".into(),
                "-DCMAKE_EXPORT_NO_PACKAGE_REGISTRY=ON".into(),
            ];
            configure.extend(tc.cmake_defines());
            configure.extend(defines(true));
            vec![
                (configure, work.clone()),
                (
                    vec![
                        "cmake".into(),
                        "--build".into(),
                        work.display().to_string(),
                        "--config".into(),
                        "Release".into(),
                        "--parallel".into(),
                        jobs.clone(),
                    ],
                    work.clone(),
                ),
                (
                    vec![
                        "cmake".into(),
                        "--install".into(),
                        work.display().to_string(),
                        "--config".into(),
                        "Release".into(),
                    ],
                    work.clone(),
                ),
            ]
        }
        "meson" => {
            let mut setup = vec![
                "meson".to_string(),
                "setup".into(),
                work.display().to_string(),
                src.display().to_string(),
                format!("--prefix={p}"),
                "--libdir=lib".into(),
                "--buildtype=release".into(),
                "--default-library=static".into(),
                "-Db_staticpic=true".into(),
            ];
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            if let Some(cross) = tc.meson_cross_file(&dir)? {
                setup.push(format!("--cross-file={}", cross.display()));
            }
            setup.extend(defines(true));
            vec![
                (setup, work.clone()),
                (vec!["meson".into(), "compile".into(), "-C".into(), work.display().to_string()], work.clone()),
                (vec!["meson".into(), "install".into(), "-C".into(), work.display().to_string()], work.clone()),
            ]
        }
        "configure" => {
            let mut configure = vec![
                "sh".to_string(),
                src.join("configure").display().to_string(),
                format!("--prefix={p}"),
                format!("--libdir={p}/lib"),
                "--disable-shared".into(),
                "--enable-static".into(),
                "--with-pic".into(),
            ];
            if let Some(host) = tc.configure_host() {
                configure.push(format!("--host={host}"));
            }
            configure.extend(defines(false));
            vec![
                (configure, work.clone()),
                (vec!["make".into(), format!("-j{jobs}")], work.clone()),
                (vec!["make".into(), "install".into()], work.clone()),
            ]
        }
        _ => {
            // Make builds in its source directory.
            let vars: Vec<String> = d.options.iter().map(|(k, v)| format!("{k}={v}")).collect();
            let mut all = vec!["make".to_string(), format!("-j{jobs}"), format!("PREFIX={p}")];
            // On the command line, the target's tools win over a
            // Makefile's own `CC = gcc`.
            for (k, v) in tc.build_env() {
                if k == "CC" || k == "AR" {
                    all.push(format!("{k}={v}"));
                }
            }
            all.extend(vars.iter().cloned());
            let mut install = vec!["make".to_string(), "install".into(), format!("PREFIX={p}")];
            install.extend(vars);
            vec![(all, src.clone()), (install, src.clone())]
        }
    };
    let log_path = dir.join("build.log");
    let mut log = String::new();
    for (args, cwd) in &steps {
        let mut cmd = sandboxed(Path::new(&args[0]), &dir, &[]);
        cmd.args(&args[1..]).current_dir(cwd);
        if !crate::targets::msvc(&tc.triple) {
            cmd.env("CFLAGS", append_env("CFLAGS", "-fPIC")).env("CXXFLAGS", append_env("CXXFLAGS", "-fPIC"));
        }
        cmd.envs(tc.build_env());
        let output = cmd.output().map_err(|e| {
            format!(
                "C dependency `{}`: cannot run `{}`: {e}; install it to build the library with {system}",
                d.key, args[0]
            )
        })?;
        log.push_str(&format!("$ {}\n", args.join(" ")));
        log.push_str(&String::from_utf8_lossy(&output.stdout));
        log.push_str(&String::from_utf8_lossy(&output.stderr));
        let _ = std::fs::write(&log_path, &log);
        if !output.status.success() {
            let tail: Vec<&str> = log.lines().rev().take(25).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            return Err(format!(
                "C dependency `{}`: `{}` failed; the end of {}:\n{}",
                d.key,
                args.join(" "),
                log_path.display(),
                tail.join("\n")
            ));
        }
    }
    std::fs::write(dir.join("built"), commit).map_err(|e| format!("cannot write the cache: {e}"))?;
    Ok(prefix)
}

fn append_env(var: &str, flag: &str) -> String {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => format!("{v} {flag}"),
        _ => flag.to_string(),
    }
}

/// A command that may not reach the network and, on macOS, may write only
/// under `dir`, the temporary directories and the files `also` (chapter
/// 12.11, *Safety*).
pub fn sandboxed(program: &Path, dir: &Path, also: &[PathBuf]) -> Command {
    if cfg!(target_os = "macos") && Path::new("/usr/bin/sandbox-exec").is_file() {
        let also: String = also.iter().map(|f| format!(" (literal \"{}\")", f.display())).collect();
        let profile = format!(
            "(version 1)(allow default)(deny network*)(allow network* (local unix))(deny file-write*)\
             (allow file-write* (subpath \"{}\") (subpath \"/private/tmp\") (subpath \"/private/var/folders\") (subpath \"/dev\"){also})",
            dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf()).display()
        );
        let mut c = Command::new("/usr/bin/sandbox-exec");
        c.arg("-p").arg(profile).arg(program);
        return c;
    }
    if cfg!(target_os = "linux") && unshare_works() {
        let mut c = Command::new("unshare");
        c.args(["--user", "--map-root-user", "--net", "--"]).arg(program);
        return c;
    }
    Command::new(program)
}

/// Whether this Linux lets an unprivileged process have its own network
/// namespace.
fn unshare_works() -> bool {
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WORKS.get_or_init(|| {
        Command::new("unshare")
            .args(["--user", "--map-root-user", "--net", "--", "true"])
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// The flags that compile against and link a built library: its headers,
/// and its static libraries with what their pkg-config files add.
fn add_flags(d: &CDep, prefix: &Path, out: &mut CLibs) -> Result<(), String> {
    out.cflags.push(format!("-I{}", prefix.join("include").display()));
    let lib = prefix.join("lib");
    let archive = |name: &str| -> Option<PathBuf> {
        [format!("lib{name}.a"), format!("{name}.lib"), format!("{name}.a")]
            .iter()
            .map(|f| lib.join(f))
            .find(|p| p.is_file())
    };
    let mut archives = Vec::new();
    if d.libs.is_empty() {
        let mut found: Vec<PathBuf> =
            std::fs::read_dir(&lib).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        found.retain(|p| p.extension().is_some_and(|e| e == "a" || e == "lib"));
        found.sort();
        archives = found;
    } else {
        for name in &d.libs {
            archives.push(archive(name).ok_or_else(|| {
                format!("C dependency `{}`: the build installed no static library `{name}` in {}", d.key, lib.display())
            })?);
        }
    }
    if archives.is_empty() {
        return Err(format!(
            "C dependency `{}`: the build installed no static library in {}; name the libraries with `libs`",
            d.key,
            lib.display()
        ));
    }
    // System libraries the archives need, from their pkg-config files.
    let mut extra = Vec::new();
    let pc_dir = lib.join("pkgconfig");
    if let Ok(entries) = std::fs::read_dir(&pc_dir) {
        let mut pcs: Vec<PathBuf> =
            entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "pc")).collect();
        pcs.sort();
        for pc in pcs {
            let name = pc.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let Ok(o) = Command::new("pkg-config")
                .args(["--static", "--libs", &name])
                .env("PKG_CONFIG_LIBDIR", &pc_dir)
                .env("PKG_CONFIG_PATH", "")
                .output()
            else {
                break;
            };
            for w in String::from_utf8_lossy(&o.stdout).split_whitespace() {
                // The built libraries themselves are linked by path, so
                // that no shared library of the same name is chosen.
                let own = w.strip_prefix("-l").is_some_and(|n| archive(n).is_some());
                if !own && !w.starts_with("-L") && !extra.iter().any(|x| x == w) {
                    extra.push(w.to_string());
                }
            }
        }
    }
    let group = crate::targets::current().contains("linux") && archives.len() > 1;
    if group {
        out.link.push("-Wl,--start-group".into());
    }
    out.link.extend(archives.iter().map(|a| a.display().to_string()));
    if group {
        out.link.push("-Wl,--end-group".into());
    }
    out.link.extend(extra);
    Ok(())
}
