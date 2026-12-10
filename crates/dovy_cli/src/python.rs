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
/// made by the interpreter's own `venv` under `target/python/<version>`
/// (for another target, a plain directory,
/// `target/python/<version>-<target>/site`), with the packages pip resolves
/// (wheels only, unless `[python] allow-source = true`) pinned in
/// `dovy.lock` with one wheel and its hash per target, and installed again
/// from the lock file when it changes. Its `site-packages`, or none when
/// the project has no Python packages for the target.
pub fn environment(root: &Path, graph: &Graph, triple: &str, opts: &DepOptions) -> Result<Option<PathBuf>, String> {
    environment_for(root, graph, opts, crate::targets::name_of(triple))
}

/// The environment of `[python-dependencies]` for the target named
/// `target`, locked for it first when the lock file has no wheels for it.
pub fn environment_for(root: &Path, graph: &Graph, opts: &DepOptions, target: &str) -> Result<Option<PathBuf>, String> {
    let all = requirements(graph);
    if all.is_empty() {
        return Ok(None);
    }
    let host = crate::targets::host_name().to_string();
    let target = target.to_string();
    for d in &all {
        if let Some(t) = d.targets.iter().find(|t| !crate::targets::TARGETS.iter().any(|(n, _)| n == t)) {
            return Err(format!("Python dependency `{}`: `{t}` is not a target (chapter 23.2)", d.name));
        }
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
    let mut pins: Vec<Foreign> = foreign.iter().filter(|f| f.kind == "python").cloned().collect();
    let mut asked: Vec<String> = all.iter().map(requested).collect();
    asked.sort();
    let mut recorded: Vec<String> = pins.iter().flat_map(|f| f.requires.iter().cloned()).collect();
    recorded.sort();
    let update = opts.update.as_ref().is_some_and(|names| {
        names.is_empty() || all.iter().any(|d| names.iter().any(|n| normalize(n) == normalize(&d.name)))
    });
    let mut locked = locked_targets(&pins, &host);
    let full = update || asked != recorded || pins.is_empty();
    // A wheel recorded for `any` target fits them all.
    let missing =
        !locked.contains(&target) && !locked.iter().any(|t| t == "any") && !for_target(&all, &target).is_empty();
    if full || missing {
        if opts.offline {
            return Err(format!(
                "[python-dependencies] {}, and resolving it needs the network; run without --offline",
                if full { "changed".to_string() } else { format!("is not locked for {target}") }
            ));
        }
        let tool = tool_python(&python, &root.join("target").join("python").join(format!("pip-{version}")))?;
        let targets: Vec<String> = if full {
            locked.extend([host.clone(), target.clone()]);
            locked.sort();
            locked.dedup();
            pins.clear();
            locked.clone()
        } else {
            vec![target.clone()]
        };
        for t in &targets {
            let wanted = for_target(&all, t);
            if wanted.is_empty() {
                continue;
            }
            let found = resolve(&tool, &wanted, t, *t == host, &version, config.allow_source)?;
            for (name, ver, source, artifact) in found {
                let entry = match pins.iter().position(|p| p.name == name && p.version == ver && p.source == source) {
                    Some(i) => &mut pins[i],
                    None => {
                        pins.push(Foreign {
                            kind: "python".into(),
                            name: name.clone(),
                            source,
                            version: ver,
                            requires: all.iter().filter(|d| normalize(&d.name) == name).map(requested).collect(),
                            ..Default::default()
                        });
                        pins.last_mut().unwrap()
                    }
                };
                entry.sha256 = None;
                entry.artifacts.retain(|a| a.target != *t);
                entry.artifacts.push(artifact);
            }
        }
        let mut entries: Vec<Foreign> = foreign.into_iter().filter(|f| f.kind != "python").collect();
        entries.extend(pins.iter().cloned());
        let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &entries);
        if new != old {
            std::fs::write(&lock_path, new).map_err(|e| format!("cannot write dovy.lock: {e}"))?;
        }
    }
    // What the target installs: each package with its wheel's hash.
    let chosen: Vec<(String, String, Option<String>)> = pins
        .iter()
        .filter_map(|p| {
            let hash = match p.artifact(&target) {
                Some(a) => Some(a.sha256.clone()),
                None if p.artifacts.is_empty() && target == host => p.sha256.clone(),
                None => return None,
            };
            Some((p.name.clone(), p.version.clone().unwrap_or_default(), hash))
        })
        .collect();
    if chosen.is_empty() {
        return Ok(None);
    }
    let summary = chosen
        .iter()
        .map(|(n, v, h)| format!("{n}=={v} {}", h.as_deref().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("\n");
    let wanted = for_target(&all, &target);
    if target == host {
        let env = root.join("target").join("python").join(&version);
        let marker = env.join("dovy-installed");
        if std::fs::read_to_string(&marker).ok().as_deref() != Some(summary.as_str()) {
            if opts.offline && !local_only(&wanted) {
                return Err("the Python packages of dovy.lock are not installed, and installing them needs the network; run without --offline".into());
            }
            install(&python, &env, &wanted, config.allow_source, &chosen)?;
            std::fs::write(&marker, &summary).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
        }
        let env_python = env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
        let site = python_output(&env_python, &["-c", "import sysconfig; print(sysconfig.get_paths()['purelib'])"])?;
        return Ok(Some(PathBuf::from(site)));
    }
    let dir = root.join("target").join("python").join(format!("{version}-{target}"));
    let site = dir.join("site");
    let marker = dir.join("dovy-installed");
    if !site.is_dir() || std::fs::read_to_string(&marker).ok().as_deref() != Some(summary.as_str()) {
        if opts.offline && !local_only(&wanted) {
            return Err(format!(
                "the Python packages of dovy.lock are not installed for {target}, and installing them needs the network; run without --offline"
            ));
        }
        let tool = tool_python(&python, &root.join("target").join("python").join(format!("pip-{version}")))?;
        if site.exists() {
            std::fs::remove_dir_all(&site).map_err(|e| format!("cannot remove {}: {e}", site.display()))?;
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut cmd = pip(&tool, Some(&target), &version);
        cmd.arg("install").args(QUIET).arg("--only-binary=:all:").arg("--target").arg(&site);
        platform_args(&mut cmd, &target, &version)?;
        index_args(&mut cmd, &wanted);
        requirements_file(&mut cmd, &dir, &chosen)?;
        run_pip(cmd, std::slice::from_ref(&target), false)?;
        std::fs::write(&marker, &summary).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    }
    Ok(Some(site))
}

/// The packages that apply to `target`: those without `targets`, and those
/// that name it.
fn for_target(all: &[PyDep], target: &str) -> Vec<PyDep> {
    all.iter().filter(|d| d.targets.is_empty() || d.targets.iter().any(|t| t == target)).cloned().collect()
}

/// The targets the lock file has wheels for. An entry from before wheels
/// were locked per target holds the machine's own.
fn locked_targets(pins: &[Foreign], host: &str) -> Vec<String> {
    let mut out: Vec<String> = pins
        .iter()
        .flat_map(|p| {
            if p.artifacts.is_empty() && p.sha256.is_some() {
                vec![host.to_string()]
            } else {
                p.artifacts.iter().map(|a| a.target.clone()).collect()
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Whether every package comes from a `file://` index, which needs no
/// network.
fn local_only(wanted: &[PyDep]) -> bool {
    wanted.iter().all(|d| d.index.as_deref().is_some_and(|i| i.starts_with("file://")))
}

const QUIET: &[&str] = &["--disable-pip-version-check", "--quiet", "--no-input"];

/// Runs pip with the environment markers of `target` (`sys_platform`,
/// `platform_machine`, ...) in place of the machine's, so that the
/// dependencies a package declares for that platform only are resolved
/// too: pip's `--platform` changes the wheels it accepts, not the markers.
const PIP: &str = r#"import json, os, sys
markers = os.environ.get("DOVY_PIP_MARKERS")
if markers:
    import pip._vendor.packaging.markers as m
    base = m.default_environment
    values = json.loads(markers)
    m.default_environment = lambda: {**base(), **values}
from pip._internal.cli.main import main
sys.exit(main())
"#;

fn pip(tool: &Path, target: Option<&str>, version: &str) -> Command {
    let mut cmd = Command::new(tool);
    cmd.arg("-I").arg("-c").arg(PIP);
    match target.and_then(markers) {
        Some(m) => {
            let mut values: Vec<String> = m.iter().map(|(k, v)| format!("\"{k}\": \"{v}\"")).collect();
            values.push(format!("\"python_version\": \"{version}\""));
            cmd.env("DOVY_PIP_MARKERS", format!("{{{}}}", values.join(", ")));
        }
        None => {
            cmd.env_remove("DOVY_PIP_MARKERS");
        }
    }
    cmd
}

/// The environment markers of a target (PEP 508).
fn markers(target: &str) -> Option<[(&'static str, &'static str); 4]> {
    let (os, sys, system, machine) = match target {
        "linux-x64" | "linux-x64-musl" => ("posix", "linux", "Linux", "x86_64"),
        "linux-arm64" | "linux-arm64-musl" => ("posix", "linux", "Linux", "aarch64"),
        "macos-arm64" => ("posix", "darwin", "Darwin", "arm64"),
        "macos-x64" => ("posix", "darwin", "Darwin", "x86_64"),
        "windows-x64" | "windows-x64-gnu" => ("nt", "win32", "Windows", "AMD64"),
        "windows-arm64" => ("nt", "win32", "Windows", "ARM64"),
        "wasm32-wasi" => ("posix", "wasi", "", "wasm32"),
        _ => return None,
    };
    Some([("os_name", os), ("sys_platform", sys), ("platform_system", system), ("platform_machine", machine)])
}

/// The wheel platform tags a target accepts (12.11): glibc 2.17 to 2.28
/// on Linux, musl 1.1 and 1.2, macOS 11 and older, and pure-Python wheels
/// only on WASI.
fn platform_tags(target: &str) -> Result<Vec<String>, String> {
    let glibc = |arch: &str| {
        let mut tags: Vec<String> = (17..=28).rev().map(|v| format!("manylinux_2_{v}_{arch}")).collect();
        tags.push(format!("manylinux2014_{arch}"));
        if arch == "x86_64" {
            tags.extend(
                ["manylinux_2_12_x86_64", "manylinux2010_x86_64", "manylinux_2_5_x86_64", "manylinux1_x86_64"]
                    .map(String::from),
            );
        }
        tags
    };
    let musl = |arch: &str| vec![format!("musllinux_1_2_{arch}"), format!("musllinux_1_1_{arch}")];
    Ok(match target {
        "linux-x64" => glibc("x86_64"),
        "linux-arm64" => glibc("aarch64"),
        "linux-x64-musl" => musl("x86_64"),
        "linux-arm64-musl" => musl("aarch64"),
        // pip adds the older macOS versions and the universal wheels.
        "macos-arm64" => vec!["macosx_11_0_arm64".into()],
        "macos-x64" => vec!["macosx_11_0_x86_64".into()],
        "windows-x64" | "windows-x64-gnu" => vec!["win_amd64".into()],
        "windows-arm64" => vec!["win_arm64".into()],
        "wasm32-wasi" => vec!["any".into()],
        _ => return Err(format!("Python packages are not available on {target} (12.11)")),
    })
}

fn platform_args(cmd: &mut Command, target: &str, version: &str) -> Result<(), String> {
    for tag in platform_tags(target)? {
        cmd.args(["--platform", &tag]);
    }
    cmd.args(["--python-version", version, "--implementation", "cp"]);
    Ok(())
}

/// The indexes of the packages: when every package names its index, PyPI
/// is not asked at all; a `file://` index is a directory of wheels.
fn index_args(cmd: &mut Command, wanted: &[PyDep]) {
    let mut indexes: Vec<&str> = wanted.iter().filter_map(|d| d.index.as_deref()).collect();
    indexes.sort();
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

/// Exactly the pinned packages, each with its hash.
fn requirements_file(cmd: &mut Command, dir: &Path, chosen: &[(String, String, Option<String>)]) -> Result<(), String> {
    let mut text = String::new();
    for (name, version, hash) in chosen {
        match hash {
            Some(h) => text.push_str(&format!("{name}=={version} --hash=sha256:{h}\n")),
            None => text.push_str(&format!("{name}=={version}\n")),
        }
    }
    let file = dir.join("dovy-requirements.txt");
    std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    if chosen.iter().all(|c| c.2.is_some()) {
        cmd.arg("--require-hashes");
    }
    cmd.arg("--no-deps").arg("-r").arg(&file);
    Ok(())
}

/// Runs pip; a failure names the packages that have no wheel for the
/// targets, with the two fixes (12.11, *Clear failure*).
fn run_pip(mut cmd: Command, targets: &[String], allow_source: bool) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("cannot run pip: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let missing: Vec<&str> =
        err.lines().filter_map(|l| l.trim().strip_prefix("ERROR: No matching distribution found for ")).collect();
    if !missing.is_empty() {
        let mut table = String::from("  dependency            target            reason\n");
        for m in &missing {
            for t in targets {
                table.push_str(&format!("  {m:<21} {t:<17} no wheel for this target's platform\n"));
            }
        }
        return Err(format!(
            "[python-dependencies] cannot be resolved for every target:\n{table}\
             fix: restrict the package with `targets = [...]` in [python-dependencies] and the code that uses it with @When, \
             or choose another `index`"
        ));
    }
    let hint = if allow_source {
        ""
    } else {
        "\n(only wheels are installed; `[python] allow-source = true` lets pip build source distributions)"
    };
    Err(format!("pip could not install [python-dependencies]:\n{}{hint}", err.trim()))
}

/// The interpreter of an environment of `dovy`'s own that holds pip, made
/// once, which resolves and installs packages for every target.
fn tool_python(python: &Path, env: &Path) -> Result<PathBuf, String> {
    let env_python = env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    if env_python.exists() {
        return Ok(env_python);
    }
    make_venv(python, env)?;
    Ok(env_python)
}

fn make_venv(python: &Path, env: &Path) -> Result<(), String> {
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
    Ok(())
}

/// What pip resolves `wanted` to for `target`, without installing it:
/// each package's normalized name, version, source and wheel.
type Resolved = (String, Option<String>, String, dovy_pkg::lock::Artifact);

fn resolve(
    tool: &Path,
    wanted: &[PyDep],
    target: &str,
    host: bool,
    version: &str,
    allow_source: bool,
) -> Result<Vec<Resolved>, String> {
    // The report goes in the tool's environment: `<env>/bin/python`.
    let env = tool.parent().and_then(Path::parent).unwrap_or(Path::new("."));
    let report = env.join(format!("dovy-report-{target}.json"));
    let mut cmd = pip(tool, (!host).then_some(target), version);
    cmd.args(["install", "--dry-run", "--ignore-installed"]).args(QUIET).arg("--report").arg(&report);
    if !host {
        platform_args(&mut cmd, target, version)?;
    }
    if !(host && allow_source) {
        // Wheels only: installing them runs none of their code (12.11).
        cmd.arg("--only-binary=:all:");
    }
    index_args(&mut cmd, wanted);
    cmd.args(wanted.iter().map(PyDep::requirement));
    run_pip(cmd, &[target.to_string()], allow_source)?;
    let text = std::fs::read_to_string(&report).map_err(|e| format!("cannot read pip's report: {e}"))?;
    let _ = std::fs::remove_file(&report);
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("pip's report is not JSON: {e}"))?;
    let mut out = Vec::new();
    for item in json["install"].as_array().into_iter().flatten() {
        let name = normalize(item["metadata"]["name"].as_str().unwrap_or_default());
        let ver = item["metadata"]["version"].as_str().map(str::to_string);
        let info = &item["download_info"];
        let sha256 = info["archive_info"]["hashes"]["sha256"]
            .as_str()
            .map(str::to_string)
            .or_else(|| {
                info["archive_info"]["hash"].as_str().and_then(|h| h.strip_prefix("sha256=")).map(str::to_string)
            })
            .ok_or_else(|| format!("pip gave no sha256 hash for the Python package {name}"))?;
        let url = info["url"].as_str().unwrap_or_default();
        let url = url.split(['#', '?']).next().unwrap_or_default();
        let (dir, file) = url.rsplit_once('/').unwrap_or(("", url));
        let source = if url.starts_with("https://files.pythonhosted.org/") || url.is_empty() {
            "pypi".to_string()
        } else {
            dir.to_string()
        };
        let artifact = dovy_pkg::lock::Artifact { target: target.to_string(), file: file.to_string(), sha256 };
        out.push((name, ver, source, artifact));
    }
    Ok(out)
}

/// A new environment at `env` with exactly the pinned packages, checked
/// against their hashes.
fn install(
    python: &Path,
    env: &Path,
    wanted: &[PyDep],
    allow_source: bool,
    chosen: &[(String, String, Option<String>)],
) -> Result<(), String> {
    make_venv(python, env)?;
    let env_python = env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    let mut cmd = Command::new(&env_python);
    cmd.args(["-m", "pip", "install"]).args(QUIET);
    if !allow_source {
        cmd.arg("--only-binary=:all:");
    }
    index_args(&mut cmd, wanted);
    requirements_file(&mut cmd, env, chosen)?;
    run_pip(cmd, &[crate::targets::host_name().to_string()], allow_source)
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
