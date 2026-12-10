// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Embedded CPython (chapter 15.3): the `python` package and `import py`
//! link the interpreter's shared library, found with `python3-config`, into
//! the programs that use them and no others.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::lock::Foreign;
use dovy_pkg::manifest::PyDep;
use dovy_pkg::resolve::Graph;

use crate::project::{DepOptions, Unit};

/// Whether the unit holds the `python` package, which every use of Python
/// imports.
pub fn used(unit: &Unit) -> bool {
    unit.files.iter().any(|f| f.package == "std.python" || f.package.ends_with(".std.python"))
}

/// The `python3-config` to ask: `DOVY_PYTHON_CONFIG`, else the one beside
/// `DOVY_PYTHON` (an interpreter's path), else `python3-config` on the PATH.
fn config() -> String {
    if let Ok(c) = std::env::var("DOVY_PYTHON_CONFIG") {
        return c;
    }
    if let Ok(p) = std::env::var("DOVY_PYTHON") {
        return format!("{p}-config");
    }
    "python3-config".to_string()
}

/// The linker flags of the embedding interpreter.
pub fn link_flags() -> Result<Vec<String>, String> {
    let tool = config();
    let out = std::process::Command::new(&tool).args(["--ldflags", "--embed"]).output().map_err(|e| {
        format!(
            "this program uses Python, and `{tool}` could not be run ({e}); install Python 3.12 or newer with its \
             development files (`brew install python` on macOS, `sudo apt install python3-dev` on Debian and Ubuntu), \
             or set DOVY_PYTHON_CONFIG to its `python3-config`"
        )
    })?;
    if !out.status.success() {
        return Err(format!("`{tool} --ldflags --embed` failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut flags = Vec::new();
    let mut words = text.split_whitespace();
    while let Some(w) = words.next() {
        // `-framework CoreFoundation` is two words.
        if w == "-framework" {
            if let Some(name) = words.next() {
                flags.push(w.to_string());
                flags.push(name.to_string());
            }
            continue;
        }
        flags.push(w.to_string());
    }
    // The shared library sits in `<prefix>/lib`; on macOS `--ldflags` names
    // the static `config` directory first, whose library is a link to the
    // same framework binary, so either works.
    if let Some(dir) = flags.iter().find_map(|f| f.strip_prefix("-L")).map(str::to_string)
        && !cfg!(target_os = "macos")
        && !cfg!(windows)
    {
        flags.push(format!("-Wl,-rpath,{dir}"));
    }
    Ok(flags)
}

/// The interpreter `dovy` runs to make environments: `DOVY_PYTHON`, else
/// `python3`, the one whose `python3-config` links programs.
fn interpreter() -> String {
    std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".to_string())
}

fn python_output(python: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(python).args(args).output().map_err(|e| format!("cannot run {}: {e}", python.display()))?;
    if !out.status.success() {
        return Err(format!("{} failed: {}", python.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The packages of every `[python-dependencies]`, the root's first, each
/// once.
fn requirements(graph: &Graph) -> Vec<PyDep> {
    let mut out: Vec<PyDep> = Vec::new();
    for p in &graph.packages {
        for d in &p.manifest.python_dependencies {
            if !out.iter().any(|o| normalize(&o.name) == normalize(&d.name)) {
                out.push(d.clone());
            }
        }
    }
    out
}

/// A Python package's name as its index compares names (PEP 503).
fn normalize(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = if matches!(c, '-' | '_' | '.') { '-' } else { c.to_ascii_lowercase() };
        if !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    out
}

/// What the lock file records of a requested package: its requirement,
/// and its index when not PyPI.
fn requested(d: &PyDep) -> String {
    match &d.index {
        Some(i) => format!("{} @ {i}", d.requirement()),
        None => d.requirement(),
    }
}

/// The private environment of `[python-dependencies]` (chapter 12.11):
/// made by the interpreter's own `venv` under `target/python/<version>`,
/// with the packages pip resolves (wheels only, unless `[python]
/// allow-source = true`) pinned with their hashes in `dovy.lock`, and
/// installed again from the lock file when it changes. Its
/// `site-packages`, or none when the project has no Python packages.
///
/// For another target than the host, each package's wheel for that target
/// is also downloaded, recorded in the lock file next to the host's, and
/// unpacked into `target/python/<version>-<target>`, whose folder is the
/// one returned (chapter 12.11, *Targets and cross-compilation*).
pub fn environment(root: &Path, graph: &Graph, triple: &str, opts: &DepOptions) -> Result<Option<PathBuf>, String> {
    let wanted = requirements(graph);
    if wanted.is_empty() {
        return Ok(None);
    }
    let config = &graph.packages[0].manifest.python;
    let python = PathBuf::from(interpreter());
    let version = python_output(&python, &["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .map_err(|e| format!("[python-dependencies] needs Python: {e}"))?;
    if let Some(v) = &config.version
        && *v != version
        && !version.starts_with(&format!("{v}."))
    {
        return Err(format!(
            "[python] version = \"{v}\", and the Python found is {version}: install Python {v} and set DOVY_PYTHON to it, \
             or write version = \"system\" (dovy does not download interpreters yet)"
        ));
    }
    let lock_path = root.join("dovy.lock");
    let old = std::fs::read_to_string(&lock_path).unwrap_or_default();
    let foreign = dovy_pkg::lock::parse_foreign(&old)?;
    let locked: Vec<Foreign> = foreign.iter().filter(|f| f.kind == "python").cloned().collect();
    let mut asked: Vec<String> = wanted.iter().map(requested).collect();
    asked.sort();
    let mut recorded: Vec<String> = locked.iter().flat_map(|f| f.requires.iter().cloned()).collect();
    recorded.sort();
    let update = opts.update.as_ref().is_some_and(|names| {
        names.is_empty() || wanted.iter().any(|d| names.iter().any(|n| normalize(n) == normalize(&d.name)))
    });
    let env = root.join("target").join("python").join(&version);
    let marker = env.join("dovy-installed");
    let resolve = update || asked != recorded || locked.is_empty();
    let pins = if resolve {
        if opts.offline {
            return Err(
                "[python-dependencies] changed, and resolving it needs the network; run without --offline".into()
            );
        }
        let mut pins = install(&python, &env, &wanted, config.allow_source, None)?;
        // The wheels of other targets stay while their version does.
        for p in &mut pins {
            if let Some(before) = locked.iter().find(|l| l.name == p.name && l.version == p.version) {
                let kept: Vec<_> = before
                    .artifacts
                    .iter()
                    .filter(|a| p.artifacts.iter().all(|b| b.target != a.target))
                    .cloned()
                    .collect();
                p.artifacts.extend(kept);
            }
        }
        write_lock(&lock_path, &old, &pins)?;
        pins
    } else {
        locked
    };
    let host = crate::targets::host_name();
    let summary = pins
        .iter()
        .map(|p| format!("{}=={} {}", p.name, p.version.as_deref().unwrap_or(""), wheel_hash(p, host).unwrap_or("")))
        .collect::<Vec<_>>()
        .join("\n");
    if std::fs::read_to_string(&marker).ok().as_deref() != Some(summary.as_str()) {
        if !resolve {
            if opts.offline {
                return Err("the Python packages of dovy.lock are not installed, and installing them needs the network; run without --offline".into());
            }
            install(&python, &env, &wanted, config.allow_source, Some(&pins))?;
        }
        std::fs::write(&marker, &summary).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    }
    let env_python = env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    if triple != crate::targets::host_triple() {
        let target = crate::targets::name_of(triple);
        let dir = root.join("target").join("python").join(format!("{version}-{target}"));
        let site = for_target(&env_python, &version, &wanted, pins, target, &dir, opts.offline, &lock_path)?;
        return Ok(Some(site));
    }
    let site = python_output(&env_python, &["-c", "import sysconfig; print(sysconfig.get_paths()['purelib'])"])?;
    Ok(Some(PathBuf::from(site)))
}

/// Write the Python entries of the lock file, keeping the others.
fn write_lock(lock_path: &Path, old: &str, pins: &[Foreign]) -> Result<(), String> {
    let foreign = dovy_pkg::lock::parse_foreign(old)?;
    let mut all: Vec<Foreign> = foreign.into_iter().filter(|f| f.kind != "python").collect();
    all.extend(pins.iter().cloned());
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(old)?, &all);
    if new != old {
        std::fs::write(lock_path, new).map_err(|e| format!("cannot write dovy.lock: {e}"))?;
    }
    Ok(())
}

/// The hash of a package's wheel for `target`: its artifact's, or, in a
/// lock file written before wheels were kept per target, its own.
fn wheel_hash<'a>(p: &'a Foreign, target: &str) -> Option<&'a str> {
    p.artifact(target).map(|a| a.sha256.as_str()).or(p.sha256.as_deref())
}

/// The platform tags pip is given for a target's wheels, most specific
/// first, or none for a target Python packages cannot reach.
fn platforms(target: &str) -> Option<&'static [&'static str]> {
    Some(match target {
        "linux-x64" => &["manylinux_2_28_x86_64", "manylinux_2_17_x86_64", "manylinux2014_x86_64"],
        "linux-arm64" => &["manylinux_2_28_aarch64", "manylinux_2_17_aarch64", "manylinux2014_aarch64"],
        "linux-x64-musl" => &["musllinux_1_2_x86_64", "musllinux_1_1_x86_64"],
        "linux-arm64-musl" => &["musllinux_1_2_aarch64", "musllinux_1_1_aarch64"],
        "macos-arm64" => &["macosx_11_0_arm64", "macosx_11_0_universal2"],
        "macos-x64" => &["macosx_11_0_x86_64", "macosx_10_9_x86_64", "macosx_10_9_universal2"],
        "windows-x64" | "windows-x64-gnu" => &["win_amd64"],
        "windows-arm64" => &["win_arm64"],
        _ => return None,
    })
}

/// The target a wheel is recorded for: `any` when its file says it fits
/// every platform.
fn wheel_target(file: &str, target: &str) -> String {
    if file.ends_with("-any.whl") { "any".into() } else { target.into() }
}

/// The packages of `pins` for another target: each one's wheel for it,
/// downloaded by the host's pip (checked against the lock file's hash when
/// it has one, and recorded there when it has not), then unpacked into
/// `dir/site`, which is returned.
#[allow(clippy::too_many_arguments)]
fn for_target(
    env_python: &Path,
    version: &str,
    wanted: &[PyDep],
    mut pins: Vec<Foreign>,
    target: &str,
    dir: &Path,
    offline: bool,
    lock_path: &Path,
) -> Result<PathBuf, String> {
    let Some(tags) = platforms(target) else {
        return Err(format!(
            "[python-dependencies] cannot be built for {target}: Python packages need a native target \
             (restrict them with `targets` and `@When`)"
        ));
    };
    let site = dir.join("site");
    let marker = dir.join("dovy-installed");
    let summary = |pins: &[Foreign]| {
        pins.iter()
            .map(|p| {
                let hash = p.artifact(target).map_or("", |a| a.sha256.as_str());
                format!("{}=={} {hash}", p.name, p.version.as_deref().unwrap_or(""))
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    if pins.iter().all(|p| p.artifact(target).is_some())
        && site.is_dir()
        && std::fs::read_to_string(&marker).ok().as_deref() == Some(summary(&pins).as_str())
    {
        return Ok(site);
    }
    if offline {
        return Err(format!(
            "the wheels of [python-dependencies] for {target} are not downloaded, and that needs the network; \
             run without --offline"
        ));
    }
    let wheels = dir.join("wheels");
    for d in [&wheels, &site] {
        if d.exists() {
            std::fs::remove_dir_all(d).map_err(|e| format!("cannot remove {}: {e}", d.display()))?;
        }
    }
    std::fs::create_dir_all(&wheels).map_err(|e| format!("cannot create {}: {e}", wheels.display()))?;
    let platform_args = |cmd: &mut Command| {
        for t in tags {
            cmd.args(["--platform", t]);
        }
        let short = version.replace('.', "");
        cmd.args(["--python-version", &short, "--implementation", "cp", "--only-binary=:all:"]);
    };
    // The packages with a hash for this target are checked; the others
    // are fetched once and their hash recorded.
    let mut text = String::new();
    for p in &pins {
        let v = p.version.as_deref().unwrap_or_default();
        match p.artifact(target) {
            Some(a) => text.push_str(&format!("{}=={v} --hash=sha256:{}\n", p.name, a.sha256)),
            None => text.push_str(&format!("{}=={v}\n", p.name)),
        }
    }
    let file = dir.join("dovy-requirements.txt");
    std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    let mut cmd = Command::new(env_python);
    cmd.args(["-m", "pip", "download", "--disable-pip-version-check", "--quiet", "--no-input", "--no-deps", "--dest"]);
    cmd.arg(&wheels);
    platform_args(&mut cmd);
    index_args(&mut cmd, wanted);
    if pins.iter().all(|p| p.artifact(target).is_some()) {
        cmd.arg("--require-hashes");
    }
    cmd.arg("-r").arg(&file);
    let out = cmd.output().map_err(|e| format!("cannot run pip: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "[python-dependencies] has no wheel for {target} ({}):\n{}",
            tags.join(", "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&wheels).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let mut parts = name.split('-');
        let (Some(dist), Some(v)) = (parts.next(), parts.next()) else { continue };
        let Some(p) = pins.iter_mut().find(|p| p.name == normalize(dist) && p.version.as_deref() == Some(v)) else {
            continue;
        };
        let bytes = std::fs::read(entry.path()).map_err(|e| format!("cannot read {name}: {e}"))?;
        let sha256 = dovy_pkg::hex_digest(&bytes);
        match p.artifact(target) {
            Some(a) if a.sha256 != sha256 => {
                return Err(format!("the wheel {name} does not have the hash dovy.lock records for {target}"));
            }
            Some(_) => {}
            None => p.artifacts.push(dovy_pkg::lock::Artifact {
                target: wheel_target(&name, target),
                file: name.clone(),
                sha256,
            }),
        }
        files.push(entry.path());
    }
    if let Some(p) = pins.iter().find(|p| p.artifact(target).is_none()) {
        return Err(format!("[python-dependencies]: pip gave no wheel of {} for {target}", p.name));
    }
    let old = std::fs::read_to_string(lock_path).unwrap_or_default();
    write_lock(lock_path, &old, &pins)?;
    let mut cmd = Command::new(env_python);
    cmd.args([
        "-m",
        "pip",
        "install",
        "--disable-pip-version-check",
        "--quiet",
        "--no-input",
        "--no-deps",
        "--no-index",
    ]);
    cmd.arg("--target").arg(&site);
    platform_args(&mut cmd);
    cmd.args(&files);
    let out = cmd.output().map_err(|e| format!("cannot run pip: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "pip could not unpack the wheels of [python-dependencies] for {target}:\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    std::fs::write(&marker, summary(&pins)).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    Ok(site)
}

/// The index options pip is given for the packages' indexes: when every
/// package names its index, PyPI is not asked at all; a `file://` index is
/// a directory of wheels.
fn index_args(cmd: &mut Command, wanted: &[PyDep]) {
    let mut indexes: Vec<&str> = wanted.iter().filter_map(|d| d.index.as_deref()).collect();
    indexes.dedup();
    let own = wanted.iter().all(|d| d.index.is_some());
    let local = |i: &str| i.starts_with("file://");
    if own && indexes.iter().all(|i| local(i)) {
        cmd.arg("--no-index");
    }
    let mut first = own;
    for i in indexes {
        if local(i) {
            cmd.args(["--find-links", i]);
        } else {
            cmd.args([if first { "--index-url" } else { "--extra-index-url" }, i]);
            first = false;
        }
    }
}

/// A new environment at `env` with the packages installed: resolved from
/// `wanted`, or exactly `pins` with their hashes. What was installed, as
/// lock entries.
fn install(
    python: &Path,
    env: &Path,
    wanted: &[PyDep],
    allow_source: bool,
    pins: Option<&[Foreign]>,
) -> Result<Vec<Foreign>, String> {
    if env.exists() {
        std::fs::remove_dir_all(env).map_err(|e| format!("cannot remove {}: {e}", env.display()))?;
    }
    let parent = env.parent().unwrap_or(env);
    std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    let made = Command::new(python)
        .args(["-m", "venv"])
        .arg(env)
        .status()
        .map_err(|e| format!("cannot run {}: {e}", python.display()))?;
    if !made.success() {
        return Err(format!("`{} -m venv` could not make the environment for [python-dependencies]", python.display()));
    }
    let env_python = env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    let report = env.join("dovy-report.json");
    let mut cmd = Command::new(&env_python);
    cmd.args(["-m", "pip", "install", "--disable-pip-version-check", "--quiet", "--no-input"]);
    if !allow_source {
        // Wheels only: installing them runs none of their code (12.11).
        cmd.arg("--only-binary=:all:");
    }
    index_args(&mut cmd, wanted);
    match pins {
        None => {
            cmd.arg("--report").arg(&report);
            cmd.args(wanted.iter().map(PyDep::requirement));
        }
        Some(pins) => {
            let mut text = String::new();
            let host = crate::targets::host_name();
            for p in pins {
                let version = p.version.as_deref().unwrap_or_default();
                match wheel_hash(p, host) {
                    Some(h) => text.push_str(&format!("{}=={version} --hash=sha256:{h}\n", p.name)),
                    None => text.push_str(&format!("{}=={version}\n", p.name)),
                }
            }
            let file = env.join("dovy-requirements.txt");
            std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
            if pins.iter().all(|p| wheel_hash(p, host).is_some()) {
                cmd.arg("--require-hashes");
            }
            cmd.arg("--no-deps").arg("-r").arg(&file);
        }
    }
    let out = cmd.output().map_err(|e| format!("cannot run pip: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let hint = if allow_source {
            ""
        } else {
            "\n(only wheels are installed; `[python] allow-source = true` lets pip build source distributions)"
        };
        return Err(format!("pip could not install [python-dependencies]:\n{}{hint}", err.trim()));
    }
    if let Some(pins) = pins {
        return Ok(pins.to_vec());
    }
    let text = std::fs::read_to_string(&report).map_err(|e| format!("cannot read pip's report: {e}"))?;
    let _ = std::fs::remove_file(&report);
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("pip's report is not JSON: {e}"))?;
    let mut out = Vec::new();
    for item in json["install"].as_array().into_iter().flatten() {
        let name = item["metadata"]["name"].as_str().unwrap_or_default();
        let version = item["metadata"]["version"].as_str().map(str::to_string);
        let info = &item["download_info"];
        let sha256 = info["archive_info"]["hashes"]["sha256"].as_str().map(str::to_string).or_else(|| {
            info["archive_info"]["hash"].as_str().and_then(|h| h.strip_prefix("sha256=")).map(str::to_string)
        });
        let url = info["url"].as_str().unwrap_or_default();
        let file = url.rsplit('/').next().unwrap_or_default().split(['#', '?']).next().unwrap_or_default().to_string();
        let artifacts = match &sha256 {
            Some(h) if file.ends_with(".whl") => vec![dovy_pkg::lock::Artifact {
                target: wheel_target(&file, crate::targets::host_name()),
                file,
                sha256: h.clone(),
            }],
            _ => Vec::new(),
        };
        let source = if url.starts_with("https://files.pythonhosted.org/") || url.is_empty() {
            "pypi".to_string()
        } else {
            url.to_string()
        };
        let requires = wanted.iter().filter(|d| normalize(&d.name) == normalize(name)).map(requested).collect();
        out.push(Foreign {
            kind: "python".into(),
            name: normalize(name),
            source,
            version,
            tag: None,
            branch: None,
            commit: None,
            baseline: None,
            // A wheel's hash is its artifact's; a source distribution,
            // which has none, keeps its own.
            sha256: if artifacts.is_empty() { sha256 } else { None },
            requires,
            artifacts,
        });
    }
    Ok(out)
}

/// A release build ships the packages of `[python-dependencies]` next to
/// the executable, in `lib/python`, where the program looks first, so the
/// machine it runs on needs only the interpreter (chapter 12.11).
pub fn ship(unit: &Unit, exe: &Path) -> Result<(), String> {
    let Some(site) = &unit.python_env else { return Ok(()) };
    if !used(unit) {
        return Ok(());
    }
    let to = exe.parent().unwrap_or(Path::new(".")).join("lib").join("python");
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(|e| format!("cannot remove {}: {e}", to.display()))?;
    }
    copy_dir(site, &to)?;
    // pip made the environment; the program does not need it.
    for entry in std::fs::read_dir(&to).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "pip" || (name.starts_with("pip-") && name.ends_with(".dist-info")) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        // Compiled bytecode is made again where the program runs.
        if name == "__pycache__" {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| format!("cannot copy {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// The generated part of the `python` package: where the program finds
/// its Python packages, the environment of `[python-dependencies]` when
/// the project has one (a release build also ships it next to the
/// executable, in `lib/python`).
pub fn add_environment(unit: &mut Unit, site: Option<&Path>) {
    if !used(unit) {
        return;
    }
    let paths = site
        .map(|s| {
            let text = s.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
            format!("\"{text}\"")
        })
        .unwrap_or_default();
    let Some(i) = unit.files.iter().position(|f| f.package == "std.python" || f.package.ends_with(".std.python"))
    else {
        return;
    };
    let package = unit.files[i].package.clone();
    if unit.file_scope.len() == unit.files.len() {
        unit.file_scope.push(unit.file_scope[i]);
    }
    // Typed bindings for the modules with stubs.
    let texts: Vec<&str> =
        unit.files.iter().filter(|f| !f.display.starts_with("<std>")).map(|f| f.text.as_str()).collect();
    let dirs = crate::pystubs::dirs(unit.root.as_deref(), site);
    let stubs: Vec<(String, PathBuf)> = crate::pystubs::imported(&texts)
        .into_iter()
        .filter_map(|m| crate::pystubs::find(&m, &dirs).map(|p| (m, p)))
        .collect();
    if !stubs.is_empty() {
        let text = crate::pystubs::generate(&stubs).unwrap_or_else(|e| format!("// {e}\n"));
        if unit.file_scope.len() == unit.files.len() {
            unit.file_scope.push(unit.file_scope[i]);
        }
        unit.files.push(crate::project::File {
            display: "<std>/python/stubs.dovy".into(),
            path: PathBuf::from("<std>/python/stubs.dovy"),
            text,
            package: package.clone(),
            generated: true,
            script: false,
        });
    }
    unit.files.push(crate::project::File {
        display: "<std>/python/environment.dovy".into(),
        path: PathBuf::from("<std>/python/environment.dovy"),
        text: format!(
            "// Generated by `dovy`: where the program's Python packages are (chapter 12.11).\n\ninternal fun environment(): List<String> = [{paths}]\n"
        ),
        package,
        generated: true,
        script: false,
    });
}
