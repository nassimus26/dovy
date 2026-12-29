// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Embedded CPython (chapter 15.3): the `python` package and `import py`
//! link the interpreter's shared library, found with `python3-config`, into
//! the programs that use them and no others.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::lock::Foreign;
use dovy_pkg::manifest::{PyDep, Select, py_name};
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
    // Windows installers ship no `python3-config`: the import library is
    // `libs/python3XY.lib` under the interpreter's base prefix, and the
    // DLL sits beside `python.exe`, which the installer puts on the PATH.
    if cfg!(windows) && std::env::var("DOVY_PYTHON_CONFIG").is_err() {
        let python = interpreter();
        let text = python_output(
            Path::new(&python),
            &["-c", "import sys; print(sys.base_prefix); print('%d%d' % sys.version_info[:2])"],
        )
        .map_err(|e| format!("this program uses Python, and {e}; install Python 3.12 or newer, or set DOVY_PYTHON"))?;
        let mut lines = text.lines();
        let (Some(prefix), Some(version)) = (lines.next(), lines.next()) else {
            return Err(format!("`{python}` did not give its prefix and version"));
        };
        return Ok(vec![
            format!("-L{}", Path::new(prefix.trim()).join("libs").display()),
            format!("-lpython{}", version.trim()),
        ]);
    }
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
/// `python3`, the one whose `python3-config` links programs (`python` on
/// Windows, whose installers name it so).
pub(crate) fn interpreter() -> String {
    std::env::var("DOVY_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.to_string())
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
            // `native = "only"` (15.10): the package is never used.
            if d.native.as_deref() == Some("only") {
                continue;
            }
            if !out.iter().any(|o| py_name(&o.name) == py_name(&d.name)) {
                out.push(d.clone());
            }
        }
    }
    out
}

/// Whether every Python package the graph asks for, and it asks for some,
/// has a library of Dovy's own in its place (15.10); an error for a
/// `native` that names no such library.
pub fn replaced(graph: &Graph) -> Result<bool, String> {
    let mut all = true;
    let mut any = false;
    for (i, d) in
        graph.packages.iter().enumerate().flat_map(|(i, p)| p.manifest.python_dependencies.iter().map(move |d| (i, d)))
    {
        any = true;
        let choices = native_choices(graph, i);
        let own = dovy_hir::native::of_package(&py_name(&d.name), &choices);
        if d.typed {
            if let Some(o) = own.filter(|o| !dovy_hir::native::kept(&choices, o)) {
                return Err(format!(
                    "Python dependency `{}`: `{}` replaces it, so `typed` says nothing; `native = false` keeps the Python package",
                    d.name, o.library
                ));
            }
            typed_binding(&d.name)?;
        }
        match (d.native.as_deref(), own) {
            (Some("false"), _) => all = false,
            (Some(n), own)
                if !own.is_some_and(|o| o.library == n) && graph.packages[i].deps.iter().any(|(k, _)| k == n) =>
            {
                return Err(format!(
                    "Python dependency `{}`: `{n}` does not say that it replaces it, in [provides] of its dovy.toml",
                    d.name
                ));
            }
            (Some(_), None) => {
                if let Some(library) = dovy_hir::native::offered(&py_name(&d.name)) {
                    return Err(format!(
                        "Python dependency `{}`: `native = \"{library}\"` is how Dovy's own library is asked for",
                        d.name
                    ));
                }
                return Err(format!("Python dependency `{}`: no library of Dovy's own replaces it yet", d.name));
            }
            (Some(n), Some(own)) if n != "only" && n != own.library => {
                return Err(format!(
                    "Python dependency `{}`: `{n}` does not replace it; `{}` does",
                    d.name, own.library
                ));
            }
            (_, own) => all &= own.is_some(),
        }
    }
    Ok(any && all)
}

/// Dovy's typed binding of the package `name` (15.3): the module it is
/// for, and its own.
fn typed_binding(name: &str) -> Result<(&'static str, &'static str), String> {
    dovy_hir::native::typed_package(&py_name(name))
        .ok_or_else(|| format!("Python dependency `{name}`: Dovy has no typed binding of it, so leave `typed` out"))
}

/// What the project `i` of `graph` says of its Python packages (15.10):
/// its manifest's choices, and what the dependency `native` names provides.
pub fn native_choices(graph: &Graph, i: usize) -> Vec<String> {
    let p = &graph.packages[i];
    let mut out = p.manifest.native_choices();
    for d in &p.manifest.python_dependencies {
        let Some(library) = &d.native else { continue };
        let name = py_name(&d.name);
        let Some((key, at)) = p.deps.iter().find(|(k, _)| k == library) else {
            if dovy_hir::native::offered(&name) == Some(library) {
                out.push(format!("{name}={library}"));
            }
            continue;
        };
        if let Some(g) = graph.packages[*at].manifest.provides.iter().find(|g| g.package == name) {
            let facade = if g.facade.is_empty() { key.clone() } else { format!("{key}.{}", g.facade) };
            out.push(format!("{name}={key}:{}:{facade}", g.module));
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
    // pip runs on this machine: the pinned interpreter for it, or the
    // installed one.
    let pin = pinned(root, graph, opts, &host)?;
    let python = pin.as_ref().map_or_else(|| PathBuf::from(interpreter()), Pinned::python);
    let version = python_output(&python, &["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .map_err(|e| format!("[python-dependencies] needs Python: {e}"))?;
    let old = crate::lockfile::read(root).unwrap_or_default();
    let foreign = dovy_pkg::lock::parse_foreign(&old)?;
    let mut pins: Vec<Foreign> = foreign.iter().filter(|f| f.kind == "python").cloned().collect();
    let mut asked: Vec<String> = all.iter().map(requested).collect();
    asked.sort();
    let mut recorded: Vec<String> = pins.iter().flat_map(|f| f.requires.iter().cloned()).collect();
    recorded.sort();
    let update = opts.update.as_ref().is_some_and(|names| {
        names.is_empty() || all.iter().any(|d| names.iter().any(|n| py_name(n) == py_name(&d.name)))
    });
    let mut locked = locked_targets(&pins, &host);
    let full = update || asked != recorded || pins.is_empty();
    if let Some(d) = all.iter().find(|d| d.git.is_some() && !config.allow_source) {
        return Err(format!(
            "Python dependency `{}` is built from a Git repository, which runs its code on this machine: write `allow-source = true` under [python] to let it",
            d.name
        ));
    }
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
        let uv = uv(config, &all, opts)?;
        let tool = match &uv {
            Some(_) => PathBuf::new(),
            None => tool_python(&python, &root.join("target").join("python").join(format!("pip-{version}")))?,
        };
        let targets: Vec<String> = if full {
            locked.extend([host.clone(), target.clone()]);
            locked.sort();
            locked.dedup();
            pins.clear();
            locked.clone()
        } else {
            vec![target.clone()]
        };
        // The commit of each package from Git: the locked one, unless
        // `dovy update` moves it.
        let mut commits: Vec<(String, String, Option<String>)> = Vec::new();
        for d in &all {
            let Some((url, select)) = &d.git else { continue };
            let name = py_name(&d.name);
            let known =
                foreign.iter().find(|f| f.kind == "python" && f.name == name && f.requires.contains(&requested(d)));
            let (commit, tag) = match known.and_then(|f| f.commit.clone().map(|c| (c, f.tag.clone()))) {
                Some(k) if !update => k,
                _ => {
                    let what = format!("Python dependency `{}`", d.name);
                    let newest = match select {
                        Select::Newest => Some(Select::Tag(newest_tag(&what, url)?)),
                        _ => None,
                    };
                    crate::cbuild::resolve(&what, url, newest.as_ref().unwrap_or(select), &git_cache())?
                }
            };
            commits.push((name, commit, tag));
        }
        for t in &targets {
            let mut wanted = for_target(&all, t);
            if wanted.is_empty() {
                continue;
            }
            for d in wanted.iter_mut().filter(|d| d.git.is_some()) {
                let name = py_name(&d.name);
                let (_, commit, tag) = commits.iter().find(|c| c.0 == name).unwrap();
                let file = git_wheel(root, d, commit, tag.as_deref(), &python, &version, uv.as_deref(), opts.offline)?;
                fits(d, &file, t, &host)?;
                d.wheel = Some(file_url(&file));
            }
            let found = match &uv {
                Some(uv) => uv_resolve(uv, &python, root, &wanted, t, *t == host, &version, config.allow_source)?,
                None => resolve(&tool, &wanted, t, *t == host, &version, config.allow_source)?,
            };
            for (name, mut ver, mut source, mut artifact) in found {
                let git = commits.iter().find(|c| c.0 == name);
                if git.is_some() {
                    let d = all.iter().find(|d| py_name(&d.name) == name).unwrap();
                    source = format!("git+{}", d.git.as_ref().map_or("", |g| &g.0));
                    ver = artifact.file.split('-').nth(1).map(str::to_string);
                    artifact.sha256.clear();
                }
                let entry = match pins.iter().position(|p| p.name == name && p.version == ver && p.source == source) {
                    Some(i) => &mut pins[i],
                    None => {
                        pins.push(Foreign {
                            kind: "python".into(),
                            name: name.clone(),
                            source,
                            version: ver,
                            requires: all.iter().filter(|d| py_name(&d.name) == name).map(requested).collect(),
                            tag: git.and_then(|g| g.2.clone()),
                            commit: git.map(|g| g.1.clone()),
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
            crate::lockfile::write(root, &new)?;
        }
    }
    // What the target installs: each package with its wheel's hash.
    let mut chosen: Vec<Chosen> = pins
        .iter()
        .filter_map(|p| {
            let hash = match p.artifact(&target) {
                // Installed from the wheel built here.
                Some(_) if p.commit.is_some() => p.commit.clone(),
                Some(a) => Some(a.sha256.clone()),
                None if p.artifacts.is_empty() && target == host => p.sha256.clone(),
                None => return None,
            };
            Some(Chosen { name: p.name.clone(), version: p.version.clone().unwrap_or_default(), hash, wheel: None })
        })
        .collect();
    if chosen.is_empty() {
        return Ok(None);
    }
    let summary = chosen
        .iter()
        .map(|c| format!("{}=={} {}", c.name, c.version, c.hash.as_deref().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("\n");
    let wanted = for_target(&all, &target);
    // The wheel of each package from Git, built when this machine has not.
    let build = |chosen: &mut Vec<Chosen>, uv: Option<&Path>| -> Result<(), String> {
        for p in pins.iter().filter(|p| p.commit.is_some()) {
            let Some(c) = chosen.iter_mut().find(|c| c.name == p.name) else { continue };
            let Some(d) = wanted.iter().find(|d| py_name(&d.name) == p.name) else { continue };
            let commit = p.commit.as_deref().unwrap_or_default();
            let file = git_wheel(root, d, commit, p.tag.as_deref(), &python, &version, uv, opts.offline)?;
            fits(d, &file, &target, &host)?;
            let bytes = std::fs::read(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
            c.hash = Some(dovy_pkg::hex_digest(&bytes));
            c.wheel = Some(file_url(&file));
        }
        Ok(())
    };
    if target == host {
        let env = root.join("target").join("python").join(&version);
        let marker = env.join("dovy-installed");
        if std::fs::read_to_string(&marker).ok().as_deref() != Some(summary.as_str()) {
            if opts.offline && !local_only(&wanted) {
                return Err("the Python packages of dovy.lock are not installed, and installing them needs the network; run without --offline".into());
            }
            let uv = uv(config, &wanted, opts)?;
            build(&mut chosen, uv.as_deref())?;
            install(uv.as_deref(), &python, &env, &wanted, config.allow_source, &chosen)?;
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
        let uv = uv(config, &wanted, opts)?;
        build(&mut chosen, uv.as_deref())?;
        if site.exists() {
            std::fs::remove_dir_all(&site).map_err(|e| format!("cannot remove {}: {e}", site.display()))?;
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut cmd = match &uv {
            Some(uv) => {
                let mut c = uv_command(uv, &["pip", "install"]);
                c.arg("--python").arg(&python).args(["--python-version", &version]);
                c.args(["--python-platform", uv_platform(&target)?, "--only-binary=:all:", "--target"]).arg(&site);
                c
            }
            None => {
                let tool = tool_python(&python, &root.join("target").join("python").join(format!("pip-{version}")))?;
                let mut c = pip(&tool, Some(&target), &version);
                c.arg("install").args(QUIET).arg("--only-binary=:all:").arg("--target").arg(&site);
                platform_args(&mut c, &target, &version)?;
                c
            }
        };
        index_args(&mut cmd, &wanted);
        requirements_file(&mut cmd, &dir, &chosen)?;
        run_pip(cmd, std::slice::from_ref(&target), false)?;
        std::fs::write(&marker, &summary).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    }
    Ok(Some(site))
}

/// The interpreter of the project's own environment, made when the project
/// has no Python packages yet: what `dovy python` runs.
pub fn project_python(root: &Path, graph: &Graph, opts: &DepOptions) -> Result<PathBuf, String> {
    let host = crate::targets::host_name();
    environment_for(root, graph, opts, host)?;
    let pin = pinned(root, graph, opts, host)?;
    let python = pin.as_ref().map_or_else(|| PathBuf::from(interpreter()), Pinned::python);
    let version = python_output(&python, &["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])?;
    tool_python(&python, &root.join("target").join("python").join(version))
}

/// `dovy python [arguments]`: the project's interpreter in its
/// environment, with the project's own modules (`python/`) and none of the
/// shell's or the user's.
pub fn run(root: &Path, args: &[String], offline: bool) -> Result<i32, String> {
    let opts = DepOptions { offline, ..Default::default() };
    let graph = crate::project::graph(root, &opts)?;
    let python = project_python(root, &graph, &opts)?;
    let mut cmd = Command::new(&python);
    cmd.args(args).env_remove("PYTHONHOME").env_remove("PYTHONPATH").env("PYTHONNOUSERSITE", "1");
    let own = root.join("python");
    if own.is_dir() {
        cmd.env("PYTHONPATH", own);
    }
    let status = cmd.status().map_err(|e| format!("cannot run {}: {e}", python.display()))?;
    Ok(status.code().unwrap_or(1))
}

/// What `dovy add --python` is given.
#[derive(Clone, Default)]
pub struct AddPython {
    /// `pandas`, `pandas@2.2` or `pandas>=2.2,<3`.
    pub spec: String,
    pub extras: Vec<String>,
    pub index: Option<String>,
    /// The repository it is built from, and what is taken of it.
    pub git: Option<String>,
    pub tag: Option<String>,
    pub branch: Option<String>,
    pub rev: Option<String>,
    /// With Dovy's typed binding of it.
    pub typed: bool,
    /// The Python package, even where a library of Dovy's own replaces it.
    pub no_native: bool,
}

/// The modules the installed package `name` gives, by the files it
/// recorded: `scikit-learn` is imported as `sklearn`.
const MODULES: &str = r#"import importlib.metadata as m, re, sys
n = lambda s: re.sub(r"[-_.]+", "-", s).lower()
print("\n".join(sorted(k for k, v in m.packages_distributions().items() if n(sys.argv[1]) in map(n, v) and not k.startswith("_"))))
"#;

/// The names Python programs give the packages they use most.
fn usual_name(module: &str) -> Option<&'static str> {
    Some(match module {
        "numpy" => "np",
        "pandas" => "pd",
        "polars" => "pl",
        "tensorflow" => "tf",
        "seaborn" => "sns",
        "networkx" => "nx",
        _ => return None,
    })
}

/// `dovy add --python`: the entry, an interpreter when none is pinned, the
/// packages resolved, locked and installed, and the import to write. A
/// failure leaves `dovy.toml` and `dovy.lock` as they were.
pub fn add(root: &Path, a: &AddPython, offline: bool) -> Result<String, String> {
    let toml_path = root.join("dovy.toml");
    let before = std::fs::read_to_string(&toml_path).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let (name, asked) = spec_of(&a.spec);
    let mut offered = String::new();
    let mut a = a.clone();
    if !a.no_native && a.git.is_none() && a.index.is_none() && a.extras.is_empty() {
        let graph = crate::project::graph(root, &DepOptions { offline, ..Default::default() })?;
        let choices = native_choices(&graph, 0);
        let own =
            dovy_hir::native::of_package(&py_name(name), &choices).filter(|n| !dovy_hir::native::kept(&choices, n));
        match own {
            // Its typed binding is of the Python package.
            Some(_) if a.typed => a.no_native = true,
            Some(own) => return add_native(&toml_path, &before, name, &asked, &own),
            None => {}
        }
        // A package that says so itself is offered, not chosen.
        let found = graph.packages[0]
            .deps
            .iter()
            .find(|(_, at)| graph.packages[*at].manifest.provides.iter().any(|g| g.package == py_name(name)));
        if let Some((key, _)) = found {
            offered = format!("\n  native   `native = \"{key}\"` on its line takes {key}, which replaces it");
        } else if let Some(library) = dovy_hir::native::offered(&py_name(name)) {
            offered = format!(
                "\n  native   `native = \"{library}\"` on its line takes `{library}`, Dovy's own library, under its names"
            );
        }
    }
    let a = &a;
    let lock_before = crate::lockfile::read(root);
    let undo = |toml: &str, lock: &Option<String>| {
        let _ = std::fs::write(&toml_path, toml);
        if let Some(l) = lock
            && crate::lockfile::read(root).as_ref() != Some(l)
        {
            let _ = crate::lockfile::write(root, l);
        }
    };
    let mut said = match add_entry(root, &before, a, offline) {
        Ok(said) => said,
        Err(e) => {
            undo(&before, &lock_before);
            return Err(e);
        }
    };
    said.push_str(&offered);
    // The types: its own, else typeshed's when it has some.
    let name = name.to_string();
    let binding = typed_binding(&name).ok();
    if let Some((_, own)) = binding.filter(|_| a.typed) {
        said.push_str(&format!("\n  types    {own}, Dovy's typed binding"));
        return Ok(said);
    }
    let ask = |what: &str, name: &str| -> Result<bool, String> {
        let opts = DepOptions { offline, ..Default::default() };
        let graph = crate::project::graph(root, &opts)?;
        let python = project_python(root, &graph, &opts)?;
        Ok(python_output(&python, &["-c", crate::pystubs::GENERATOR, what, name])? == "yes")
    };
    if ask("--typed", &name)? {
        said.push_str("\n  types    its own");
    } else if a.git.is_some() {
        // Its name says nothing of a package of PyPI's.
        said.push_str("\n  types    read from its source, where it can be");
    } else if !py_name(&name).starts_with("types-") {
        let read = || std::fs::read_to_string(&toml_path).map_err(|e| format!("cannot read dovy.toml: {e}"));
        let (toml, lock) = (read()?, crate::lockfile::read(root));
        let stubs = format!("types-{}", py_name(&name));
        let more = AddPython { spec: stubs.clone(), index: a.index.clone(), ..Default::default() };
        let found = add_entry(root, &toml, &more, offline).is_ok() && ask("--only-stubs", &stubs).unwrap_or(false);
        if found {
            said.push_str(&format!("\n  types    {stubs}, from typeshed"));
        } else {
            undo(&toml, &lock);
            said.push_str("\n  types    read from its source, where it can be");
        }
    }
    if let Some((_, own)) = binding {
        said.push_str(&format!("\n           `typed = true` on its line takes {own}, Dovy's typed binding, instead"));
    }
    Ok(said)
}

/// `pandas@2.2` or `pandas>=2`: the name, and the requirement.
fn spec_of(spec: &str) -> (&str, String) {
    let at = spec.find(|c: char| "@<>=!~ ".contains(c)).unwrap_or(spec.len());
    let (name, rest) = spec.split_at(at);
    (name, rest.strip_prefix('@').unwrap_or(rest).trim().to_string())
}

/// The package `name` where a library of Dovy's own replaces it (15.10):
/// the entry that says so, and nothing installed.
fn add_native(
    toml_path: &Path,
    before: &str,
    name: &str,
    asked: &str,
    own: &dovy_hir::native::Native,
) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = before.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let table = doc
        .entry("python-dependencies")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or("[python-dependencies] in dovy.toml is not a table")?;
    if let Some(key) = table.iter().map(|(k, _)| k.to_string()).find(|k| py_name(k) == py_name(name)) {
        return Err(already(&key));
    }
    let mut t = toml_edit::InlineTable::new();
    if !asked.is_empty() {
        t.insert("version", asked.into());
    }
    t.insert("native", own.library.into());
    let check: toml::Table = format!("x = {t}").parse().map_err(|e| format!("{e}"))?;
    dovy_pkg::manifest::parse_py_dep(name, &check["x"])?;
    table.insert(name, toml_edit::value(t));
    std::fs::write(toml_path, doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))?;
    Ok(format!(
        "Added python {name}, served by Dovy's own {}\n  native   {}; the Python package is installed only for a name it lacks\n  use      import py \"{}\"\n           `--no-native` takes the Python package instead",
        own.library, own.facade, own.module
    ))
}

fn already(key: &str) -> String {
    format!("`{key}` is already a Python dependency; remove it first with `dovy remove --python {key}`")
}

fn add_entry(root: &Path, before: &str, a: &AddPython, offline: bool) -> Result<String, String> {
    let toml_path = root.join("dovy.toml");
    let mut doc: toml_edit::DocumentMut = before.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let (name, asked) = spec_of(&a.spec);
    let taken = |t: &toml_edit::Item| {
        t.as_table_like().and_then(|t| t.iter().map(|(k, _)| k.to_string()).find(|k| py_name(k) == py_name(name)))
    };
    if let Some(key) = doc.get("python-dependencies").and_then(taken) {
        return Err(already(&key));
    }
    if a.typed {
        typed_binding(name)?;
    }
    if a.git.is_some() && !asked.is_empty() {
        return Err("a package from Git takes `--tag`, `--branch` or `--rev`, not a version".into());
    }
    let entry = |version: &str| -> toml_edit::Item {
        if let Some(git) = &a.git {
            let mut t = toml_edit::InlineTable::new();
            t.insert("git", git.as_str().into());
            for (k, v) in [("tag", &a.tag), ("branch", &a.branch), ("rev", &a.rev)] {
                if let Some(v) = v {
                    t.insert(k, v.as_str().into());
                }
            }
            // None given: the newest version tag, which is then written.
            if a.tag.is_none() && a.branch.is_none() && a.rev.is_none() && !version.is_empty() && version != "*" {
                t.insert("tag", version.into());
            }
            if !a.extras.is_empty() {
                t.insert("extras", a.extras.iter().map(String::as_str).collect::<toml_edit::Array>().into());
            }
            if let Some(i) = &a.index {
                t.insert("index", i.as_str().into());
            }
            if a.typed {
                t.insert("typed", true.into());
            }
            if a.no_native {
                t.insert("native", false.into());
            }
            return toml_edit::value(t);
        }
        if a.extras.is_empty() && a.index.is_none() && !a.typed && !a.no_native {
            return toml_edit::value(version);
        }
        let mut t = toml_edit::InlineTable::new();
        t.insert("version", version.into());
        if !a.extras.is_empty() {
            t.insert("extras", a.extras.iter().map(String::as_str).collect::<toml_edit::Array>().into());
        }
        if let Some(i) = &a.index {
            t.insert("index", i.as_str().into());
        }
        if a.typed {
            t.insert("typed", true.into());
        }
        if a.no_native {
            t.insert("native", false.into());
        }
        toml_edit::value(t)
    };
    let write = |doc: &toml_edit::DocumentMut| {
        std::fs::write(&toml_path, doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))
    };
    fn table<'a>(doc: &'a mut toml_edit::DocumentMut, name: &str) -> Result<&'a mut toml_edit::Table, String> {
        doc.entry(name)
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_mut()
            .ok_or_else(|| format!("[{name}] in dovy.toml is not a table"))
    }
    let first = entry(if asked.is_empty() { "*" } else { &asked });
    let check: toml::Table = format!("x = {}", first.to_string().trim()).parse().map_err(|e| format!("{e}"))?;
    let dep = dovy_pkg::manifest::parse_py_dep(name, &check["x"])?;
    table(&mut doc, "python-dependencies")?.insert(name, first);
    let mut pinned_now = false;
    if doc.get("python").and_then(|t| t.get("version")).is_none() {
        let newest = STANDALONE_VERSIONS[0].rsplit_once('.').map_or(STANDALONE_VERSIONS[0], |p| p.0);
        table(&mut doc, "python")?.insert("version", toml_edit::value(newest));
        pinned_now = true;
    }
    write(&doc)?;
    let opts = DepOptions { offline, ..Default::default() };
    let graph = crate::project::graph(root, &opts)?;
    let python = project_python(root, &graph, &opts)?;
    let lock = crate::lockfile::read(root).unwrap_or_default();
    let mut foreign = dovy_pkg::lock::parse_foreign(&lock)?;
    let host = crate::targets::host_name();
    let mut packages: Vec<(String, String)> = foreign
        .iter()
        .filter(|f| f.kind == "python" && f.artifact(host).is_some())
        .map(|f| (f.name.clone(), f.version.clone().unwrap_or_default()))
        .collect();
    packages.sort_by_key(|(n, _)| (*n != py_name(name), n.clone()));
    let version = packages.first().filter(|p| p.0 == py_name(name)).map(|p| p.1.clone()).unwrap_or_default();
    // None asked for: from the version found on, in the manifest and in
    // what the lock file says was asked.
    let mut shown = asked;
    if a.git.is_some() {
        let own = foreign.iter().find(|f| f.kind == "python" && f.name == py_name(name)).cloned().unwrap_or_default();
        if let (Some((url, Select::Newest)), Some(tag)) = (&dep.git, &own.tag) {
            let now = requested(&PyDep { git: Some((url.clone(), Select::Tag(tag.clone()))), ..dep.clone() });
            let was = requested(&dep);
            for r in foreign.iter_mut().filter(|f| f.kind == "python").flat_map(|f| f.requires.iter_mut()) {
                if *r == was {
                    r.clone_from(&now);
                }
            }
            table(&mut doc, "python-dependencies")?.insert(name, entry(tag));
            write(&doc)?;
            crate::lockfile::write(root, &dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&lock)?, &foreign))?;
        }
        let commit = own.commit.unwrap_or_default();
        shown = format!("{version} from Git, commit {}", &commit[..commit.len().min(12)]);
    } else if shown.is_empty() && !version.is_empty() {
        shown = format!(">={}", version.split('.').take(2).collect::<Vec<_>>().join("."));
        let (was, now) = (requested(&dep), requested(&PyDep { version: shown.clone(), ..dep.clone() }));
        for r in foreign.iter_mut().filter(|f| f.kind == "python").flat_map(|f| f.requires.iter_mut()) {
            if *r == was {
                r.clone_from(&now);
            }
        }
        table(&mut doc, "python-dependencies")?.insert(name, entry(&shown));
        write(&doc)?;
        crate::lockfile::write(root, &dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&lock)?, &foreign))?;
    }
    let full = python_output(&python, &["-c", "import sys; print('%d.%d.%d' % sys.version_info[:3])"])?;
    let modules = python_output(&python, &["-c", MODULES, name])?;
    let mut said = format!("Added python {name} {shown}");
    if pinned_now {
        said.push_str(&format!("\n  python   {full} (pinned; none was set)"));
    }
    let list: Vec<String> = packages.iter().map(|(n, v)| format!("{n} {v}")).collect();
    said.push_str(&format!("\n  resolve  {}", list.join(", ")));
    let minor = full.rsplit_once('.').map_or(full.as_str(), |p| p.0);
    let wheels = if packages.len() == 1 { "1 wheel".to_string() } else { format!("{} wheels", packages.len()) };
    said.push_str(&format!("\n  install  target/python/{minor} ({wheels})"));
    for m in modules.lines().filter(|m| !m.is_empty()) {
        let known = usual_name(m).map(|n| format!(" as {n}")).unwrap_or_default();
        said.push_str(&format!("\n  use      import py \"{m}\"{known}"));
    }
    Ok(said)
}

/// `dovy remove --python <name>`: the entry, and the packages nothing else
/// needs.
pub fn remove(root: &Path, name: &str, offline: bool) -> Result<String, String> {
    let toml_path = root.join("dovy.toml");
    let before = std::fs::read_to_string(&toml_path).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let mut doc: toml_edit::DocumentMut = before.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let missing = || format!("`{name}` is not a Python dependency");
    let table = doc.get_mut("python-dependencies").and_then(|t| t.as_table_like_mut()).ok_or_else(missing)?;
    let key = table.iter().map(|(k, _)| k.to_string()).find(|k| py_name(k) == py_name(name)).ok_or_else(missing)?;
    table.remove(&key);
    // Its types, which `dovy add` took with it.
    let stubs = format!("types-{}", py_name(name));
    let with = table.iter().map(|(k, _)| k.to_string()).find(|k| py_name(k) == stubs);
    if let Some(k) = with {
        table.remove(&k);
    }
    let names = |root: &Path| -> Result<Vec<String>, String> {
        let foreign = dovy_pkg::lock::parse_foreign(&crate::lockfile::read(root).unwrap_or_default())?;
        Ok(foreign.into_iter().filter(|f| f.kind == "python").map(|f| f.name).collect())
    };
    let had = names(root)?;
    std::fs::write(&toml_path, doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))?;
    let opts = DepOptions { offline, ..Default::default() };
    let done = crate::project::graph(root, &opts).and_then(|graph| {
        if had.is_empty() {
            // Nothing was installed: Dovy's own libraries served them all.
            return Ok(());
        }
        if requirements(&graph).is_empty() {
            // Nothing is asked for: the lock file and the environment hold
            // no package any more.
            let old = crate::lockfile::read(root).unwrap_or_default();
            let mut foreign = dovy_pkg::lock::parse_foreign(&old)?;
            foreign.retain(|f| f.kind != "python");
            let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
            if new != old {
                crate::lockfile::write(root, &new)?;
            }
            let pin = pinned(root, &graph, &opts, crate::targets::host_name())?;
            let python = pin.as_ref().map_or_else(|| PathBuf::from(interpreter()), Pinned::python);
            let version = python_output(&python, &["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])?;
            let env = root.join("target").join("python").join(version);
            if env.exists() {
                std::fs::remove_dir_all(&env).map_err(|e| format!("cannot remove {}: {e}", env.display()))?;
            }
            return Ok(());
        }
        environment_for(root, &graph, &opts, crate::targets::host_name()).map(|_| ())
    });
    if let Err(e) = done {
        let _ = std::fs::write(&toml_path, before);
        return Err(e);
    }
    let left = names(root)?;
    let mut gone: Vec<String> = had.into_iter().filter(|n| !left.contains(n) && *n != py_name(&key)).collect();
    gone.sort();
    let also = if gone.is_empty() { String::new() } else { format!("\n  dropped  {}", gone.join(", ")) };
    Ok(format!("Removed python {key}{also}"))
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
    wanted.iter().all(|d| {
        d.index.as_deref().is_some_and(|i| i.starts_with("file://"))
            && d.git.as_ref().is_none_or(|g| g.0.starts_with("file://"))
    })
}

/// A package to install: its version and the hash of its file; for one
/// from Git the commit, until its wheel is built here.
struct Chosen {
    name: String,
    version: String,
    hash: Option<String>,
    wheel: Option<String>,
}

/// The newest tag of a repository that is a final version as Python writes
/// them: `v1.4`, `2.0.1`, `2024.10.1.2`.
fn newest_tag(what: &str, url: &str) -> Result<String, String> {
    let refs = dovy_pkg::git::list_refs(url, &git_cache()).map_err(|e| format!("{what}: {e}"))?;
    refs.iter()
        .filter_map(|r| r.name.strip_prefix("refs/tags/"))
        .filter_map(|t| {
            let parts = t.strip_prefix('v').unwrap_or(t).split('.');
            let mut v = parts.map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
            // `1.0` is `1`.
            while v.last() == Some(&0) {
                v.pop();
            }
            Some((v, t))
        })
        .max()
        .map(|(_, t)| t.to_string())
        .ok_or_else(|| format!("{what}: {url} has no version tag; give `tag`, `branch` or `rev`"))
}

fn git_cache() -> PathBuf {
    dovy_pkg::resolve::dovy_home().join("cache")
}

fn file_url(p: &Path) -> String {
    let p = p.display().to_string().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23");
    if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }
}

/// Whether the wheel built here from a repository runs on `target`.
fn fits(d: &PyDep, file: &Path, target: &str, host: &str) -> Result<(), String> {
    if target == host || file.to_string_lossy().ends_with("-none-any.whl") {
        return Ok(());
    }
    Err(format!(
        "Python dependency `{}`: what is built here from its repository holds compiled code for {host}, not for {target}; \
         restrict it with `targets = [\"{host}\"]`, or take it from an index",
        d.name
    ))
}

/// The wheel of `d` at `commit` of its repository, built once for the
/// project with this interpreter.
#[allow(clippy::too_many_arguments)]
fn git_wheel(
    root: &Path,
    d: &PyDep,
    commit: &str,
    tag: Option<&str>,
    python: &Path,
    version: &str,
    uv: Option<&Path>,
    offline: bool,
) -> Result<PathBuf, String> {
    let ctx = |e: String| format!("Python dependency `{}`: {e}", d.name);
    let (url, _) = d.git.as_ref().ok_or_else(|| ctx("it is not from a Git repository".into()))?;
    let name = py_name(&d.name);
    let base = root.join("target").join("python");
    let dir = base.join("git").join(format!("{name}-{}-{version}", &commit[..commit.len().min(12)]));
    let built = || {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "whl"))
            .collect();
        found.sort();
        found.into_iter().next()
    };
    if let Some(p) = built() {
        return Ok(p);
    }
    let cache = git_cache();
    if !offline {
        dovy_pkg::git::fetch(url, commit, &cache).map_err(ctx)?;
    }
    let _ = std::fs::remove_dir_all(&dir);
    let (src, out) = (dir.join("src"), dir.join("out"));
    dovy_pkg::git::checkout(url, commit, &cache, &src).map_err(ctx)?;
    let mut cmd = match uv {
        Some(uv) => {
            let mut c = uv_command(uv, &["build", "--wheel", "--python"]);
            c.arg(python).arg("--out-dir").arg(&out);
            if offline {
                c.arg("--offline");
            }
            c
        }
        None => {
            let mut c = pip(&tool_python(python, &base.join(format!("pip-{version}")))?, None, version);
            c.arg("wheel").args(QUIET).args(["--no-deps", "-w"]).arg(&out);
            c
        }
    };
    index_args(&mut cmd, std::slice::from_ref(d));
    cmd.arg(&src);
    // A version made from Git's tags cannot be read from these sources.
    let own = match tag {
        Some(t) => t.trim_start_matches('v').to_string(),
        None => format!("0+g{}", &commit[..commit.len().min(7)]),
    };
    cmd.env("SETUPTOOLS_SCM_PRETEND_VERSION", own);
    let done = cmd.output().map_err(|e| ctx(format!("cannot run the build of its wheel: {e}")))?;
    let _ = std::fs::remove_dir_all(&src);
    if !done.status.success() {
        let _ = std::fs::remove_dir_all(&dir);
        let why = String::from_utf8_lossy(&done.stderr).trim().to_string();
        return Err(ctx(format!("its wheel could not be built from {url} at {commit}:\n{why}")));
    }
    // Out of `out` once whole, so that a build cut short is made again.
    for e in std::fs::read_dir(&out).into_iter().flatten().flatten() {
        let file = e.file_name().to_string_lossy().to_string();
        if !file.ends_with(".whl") {
            continue;
        }
        let called = py_name(file.split('-').next().unwrap_or_default());
        if called != name {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(ctx(format!("the package of {url} is called `{called}`; name it so")));
        }
        std::fs::rename(e.path(), dir.join(&file)).map_err(|e| ctx(format!("cannot keep its wheel: {e}")))?;
    }
    let _ = std::fs::remove_dir_all(&out);
    built().ok_or_else(|| ctx(format!("the build of {url} gave no wheel")))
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
fn requirements_file(cmd: &mut Command, dir: &Path, chosen: &[Chosen]) -> Result<(), String> {
    let mut text = String::new();
    for c in chosen {
        match &c.wheel {
            Some(w) => text.push_str(&format!("{} @ {w}", c.name)),
            None => text.push_str(&format!("{}=={}", c.name, c.version)),
        }
        if let Some(h) = &c.hash {
            text.push_str(&format!(" --hash=sha256:{h}"));
        }
        text.push('\n');
    }
    let file = dir.join("dovy-requirements.txt");
    std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    if chosen.iter().all(|c| c.hash.is_some()) {
        cmd.arg("--require-hashes");
    }
    cmd.arg("--no-deps").arg("-r").arg(&file);
    Ok(())
}

/// uv, the installer (15.3): one release, whose archives have these
/// checksums. `DOVY_UV` names another uv.
const UV: &str = "https://github.com/astral-sh/uv/releases/download/0.14.0";
const UV_ARCHIVES: &[(&str, &str, &str)] = &[
    ("macos-arm64", "uv-aarch64-apple-darwin", "9f29a3f22aff771cb5695eb5e3f77e359177e6d09ea0278b0aa3928ec6b63fb1"),
    ("macos-x64", "uv-x86_64-apple-darwin", "07fdb9ee2c47f75a690aa112499a47795d16f4d4c6003e1fb039d129a7f75f45"),
    ("linux-arm64", "uv-aarch64-unknown-linux-gnu", "8c02faed8eca1fba99194a9ee56c4795ff78d894bb28559cc2898257d7a88fef"),
    ("linux-x64", "uv-x86_64-unknown-linux-gnu", "5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9"),
    (
        "linux-arm64-musl",
        "uv-aarch64-unknown-linux-musl",
        "b2e6fd5c9810c7a510850c23d53b673c46c38cbdf88c20c20a4e2f2fcc6c699c",
    ),
    (
        "linux-x64-musl",
        "uv-x86_64-unknown-linux-musl",
        "faea6f7a44be208b108a0356a889cad02491e558920276c8622cf8c9d2caca08",
    ),
    ("windows-x64", "uv-x86_64-pc-windows-msvc", "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f"),
    (
        "windows-x64-gnu",
        "uv-x86_64-pc-windows-msvc",
        "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f",
    ),
    ("windows-arm64", "uv-aarch64-pc-windows-msvc", "8499027486706f43a068b484e8ff22cc2eafe84d9207da46de848832544ff404"),
];

/// The uv that resolves and installs `wanted`, fetched once into `dovy`'s
/// cache; none when pip does it: with `installer = "pip"`, on a machine uv
/// has no archive for (the BSDs), and, while uv is not in the cache, when
/// nothing else needs the network (`--offline`, packages of a local index).
fn uv(
    config: &dovy_pkg::manifest::PythonConfig,
    wanted: &[PyDep],
    opts: &DepOptions,
) -> Result<Option<PathBuf>, String> {
    if config.pip {
        return Ok(None);
    }
    if let Some(p) = std::env::var_os("DOVY_UV") {
        return Ok(Some(PathBuf::from(p)));
    }
    let host = crate::targets::host_name();
    let Some((_, name, sha)) = UV_ARCHIVES.iter().find(|(t, _, _)| *t == host) else { return Ok(None) };
    let _cache = crate::cachelock::hold();
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    let version = UV.rsplit('/').next().unwrap_or_default();
    let dir = cache.join("tools").join(format!("{name}-{version}"));
    let exe = dir.join(if cfg!(windows) { "uv.exe" } else { "uv" });
    if exe.is_file() {
        return Ok(Some(exe));
    }
    if opts.offline || local_only(wanted) {
        return Ok(None);
    }
    let url = format!("{UV}/{name}.{}", if cfg!(windows) { "zip" } else { "tar.gz" });
    let (bytes, sum) = dovy_pkg::archive::fetch(&url, &cache, false)?;
    if sum != format!("sha256:{sha}") {
        dovy_pkg::archive::forget(&url, &cache);
        return Err(format!("{url} has the checksum {sum}, but dovy expects sha256:{sha}"));
    }
    if cfg!(windows) {
        unzip(&url, &bytes, &dir)?;
    } else {
        dovy_pkg::archive::unpack(&url, &bytes, &dir)?;
    }
    Ok(Some(exe))
}

/// Unpack uv's archive for Windows, a `.zip`, into `dir`, with the `tar`
/// that Windows carries, which reads them: not one of the `PATH`, as Git's
/// does not.
pub fn unzip(url: &str, bytes: &[u8], dir: &Path) -> Result<(), String> {
    let ctx = |e: String| format!("cannot unpack {url}: {e}");
    let part = dir.with_extension(format!("part{}", std::process::id()));
    std::fs::create_dir_all(&part).map_err(|e| ctx(e.to_string()))?;
    let zip = part.join("archive.zip");
    std::fs::write(&zip, bytes).map_err(|e| ctx(e.to_string()))?;
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let out = Command::new(Path::new(&windows).join("System32").join("tar.exe"))
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&part)
        .output()
        .map_err(|e| ctx(e.to_string()))?;
    let _ = std::fs::remove_file(&zip);
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&part);
        return Err(ctx(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    let _ = std::fs::remove_dir_all(dir);
    std::fs::rename(&part, dir).map_err(|e| ctx(e.to_string()))
}

/// uv with a cache of `dovy`'s own, which every project shares, and none of
/// the machine's settings.
fn uv_command(uv: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(uv);
    cmd.args(["--no-config", "--quiet", "--no-python-downloads", "--cache-dir"]);
    cmd.arg(dovy_pkg::resolve::dovy_home().join("cache").join("uv")).args(args);
    for k in [
        "VIRTUAL_ENV",
        "CONDA_PREFIX",
        "PYTHONPATH",
        "PYTHONHOME",
        "UV_INDEX_URL",
        "UV_EXTRA_INDEX_URL",
        "UV_INDEX",
        "UV_DEFAULT_INDEX",
    ] {
        cmd.env_remove(k);
    }
    cmd
}

/// A target as uv names its platform, with the wheels of `platform_tags`.
fn uv_platform(target: &str) -> Result<&'static str, String> {
    Ok(match target {
        "linux-x64" => "x86_64-manylinux_2_28",
        "linux-arm64" => "aarch64-manylinux_2_28",
        "linux-x64-musl" => "x86_64-unknown-linux-musl",
        "linux-arm64-musl" => "aarch64-unknown-linux-musl",
        "macos-arm64" => "aarch64-apple-darwin",
        "macos-x64" => "x86_64-apple-darwin",
        "windows-x64" | "windows-x64-gnu" => "x86_64-pc-windows-msvc",
        "windows-arm64" => "aarch64-pc-windows-msvc",
        "wasm32-wasi" => "wasm32-pyodide2024",
        _ => return Err(format!("Python packages are not available on {target} (12.11)")),
    })
}

/// How well a wheel fits, from the tags of its name: one for this Python
/// before the stable ABI and pure Python, then the newest system it asks
/// for, then one architecture before `universal2`.
fn wheel_rank(url: &str) -> i64 {
    let file = url.rsplit('/').next().unwrap_or(url).trim_end_matches(".whl");
    let parts: Vec<&str> = file.split('-').collect();
    let [.., python, abi, platform] = parts[..] else { return 0 };
    let number = |t: &str| t.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<i64>().unwrap_or(0);
    let class = match abi {
        "none" => 0,
        "abi3" => 1,
        _ => 2,
    };
    let python = python.split('.').map(number).max().unwrap_or(0);
    let system = |tag: &str| {
        let words: Vec<&str> = tag.split('_').collect();
        let version = match words[0] {
            "manylinux1" => 2005,
            "manylinux2010" => 2012,
            "manylinux2014" => 2017,
            _ if words.len() > 2 && !matches!(words[0], "linux" | "win") => number(words[1]) * 1000 + number(words[2]),
            _ => 0,
        };
        version * 2 + i64::from(!tag.ends_with("universal2"))
    };
    let system = platform.split('.').map(system).max().unwrap_or(0);
    class * 10_000_000_000 + python * 10_000_000 + system
}

/// What uv resolves `wanted` to for `target`, read from the `pylock.toml`
/// it writes: each package's normalized name, version, source and wheel.
#[allow(clippy::too_many_arguments)]
fn uv_resolve(
    uv: &Path,
    python: &Path,
    root: &Path,
    wanted: &[PyDep],
    target: &str,
    host: bool,
    version: &str,
    allow_source: bool,
) -> Result<Vec<Resolved>, String> {
    let dir = root.join("target").join("python");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let asked = dir.join(format!("dovy-{target}.in"));
    let text: String = wanted.iter().map(|d| format!("{}\n", d.requirement())).collect();
    std::fs::write(&asked, text).map_err(|e| format!("cannot write {}: {e}", asked.display()))?;
    // uv takes the name of a lock file from `pylock.*.toml` only.
    let lock = dir.join(format!("pylock.{target}.toml"));
    let _ = std::fs::remove_file(&lock);
    let mut cmd = uv_command(uv, &["pip", "compile", "--format", "pylock.toml", "--python-version", version]);
    cmd.arg("--python").arg(python).arg(&asked).arg("-o").arg(&lock);
    if !host {
        cmd.args(["--python-platform", uv_platform(target)?]);
    }
    if !(host && allow_source) {
        cmd.arg("--only-binary=:all:");
    }
    index_args(&mut cmd, wanted);
    run_pip(cmd, &[target.to_string()], allow_source)?;
    let text = std::fs::read_to_string(&lock).map_err(|e| format!("cannot read {}: {e}", lock.display()))?;
    let _ = std::fs::remove_file(&lock);
    let _ = std::fs::remove_file(&asked);
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", lock.display()))?;
    let mut out = Vec::new();
    for p in doc.get("packages").and_then(|p| p.as_array()).into_iter().flatten() {
        let name = py_name(p.get("name").and_then(|n| n.as_str()).unwrap_or_default());
        let ver = p.get("version").and_then(|n| n.as_str()).map(str::to_string);
        // uv lists every wheel that fits and installs the best of them.
        let mut best: Option<(&toml::Value, i64)> = None;
        for w in p.get("wheels").and_then(|w| w.as_array()).into_iter().flatten() {
            let rank = wheel_rank(w.get("url").or_else(|| w.get("path")).and_then(|u| u.as_str()).unwrap_or_default());
            if best.is_none_or(|(_, r)| rank > r) {
                best = Some((w, rank));
            }
        }
        // `archive`: a wheel asked for by its URL.
        let file = best.map(|(w, _)| w).or_else(|| p.get("sdist")).or_else(|| p.get("archive"));
        let file = file.ok_or_else(|| format!("uv found no file of the Python package {name} for {target}"))?;
        let sha256 = file
            .get("hashes")
            .and_then(|h| h.get("sha256"))
            .and_then(|h| h.as_str())
            .ok_or_else(|| format!("uv gave no sha256 hash for the Python package {name}"))?
            .to_string();
        let url = file.get("url").or_else(|| file.get("path")).and_then(|u| u.as_str()).unwrap_or_default();
        let (from, file) = url.rsplit_once('/').unwrap_or(("", url));
        // A local index is named as the manifest names it.
        let local = wanted.iter().filter_map(|d| d.index.as_deref()).find(|i| {
            i.strip_prefix("file://")
                .is_some_and(|i| from.trim_start_matches("file://").ends_with(i.trim_end_matches('/')))
        });
        let source = match local {
            Some(i) => i.trim_end_matches('/').to_string(),
            None if url.starts_with("https://files.pythonhosted.org/") => "pypi".to_string(),
            None => from.to_string(),
        };
        let artifact = dovy_pkg::lock::Artifact { target: target.to_string(), file: file.to_string(), sha256 };
        out.push((name, ver, source, artifact));
    }
    Ok(out)
}

/// Runs pip or uv; a failure names the packages that have no wheel for the
/// targets, with the two fixes (12.11, *Clear failure*).
fn run_pip(mut cmd: Command, targets: &[String], allow_source: bool) -> Result<(), String> {
    let uses_uv = cmd.get_args().next().is_some_and(|a| a == "--no-config");
    let tool = if uses_uv { "uv" } else { "pip" };
    let out = cmd.output().map_err(|e| format!("cannot run {tool}: {e}"))?;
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
    if err.contains("No solution found") {
        return Err(format!(
            "[python-dependencies] cannot be resolved for {}:\n{}\n\
             fix: restrict the package with `targets = [...]` in [python-dependencies] and the code that uses it with @When, \
             or choose another `index`",
            targets.join(", "),
            err.trim()
        ));
    }
    let hint = if allow_source {
        ""
    } else {
        "\n(only wheels are installed; `[python] allow-source = true` lets it build source distributions)"
    };
    Err(format!("{tool} could not install [python-dependencies]:\n{}{hint}", err.trim()))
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
        let name = py_name(item["metadata"]["name"].as_str().unwrap_or_default());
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
    uv: Option<&Path>,
    python: &Path,
    env: &Path,
    wanted: &[PyDep],
    allow_source: bool,
    chosen: &[Chosen],
) -> Result<(), String> {
    make_venv(python, env)?;
    let env_python = env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    let mut cmd = match uv {
        Some(uv) => {
            let mut c = uv_command(uv, &["pip", "install"]);
            c.arg("--python").arg(&env_python);
            c
        }
        None => {
            let mut c = Command::new(&env_python);
            c.args(["-m", "pip", "install"]).args(QUIET);
            c
        }
    };
    if !allow_source {
        cmd.arg("--only-binary=:all:");
    }
    index_args(&mut cmd, wanted);
    requirements_file(&mut cmd, env, chosen)?;
    run_pip(cmd, &[crate::targets::host_name().to_string()], allow_source)
}

/// A release build ships the project's own Python modules (`python/`) and
/// the packages of `[python-dependencies]` next to the executable, in
/// `lib/python`, where the program looks first, so the machine it runs on
/// needs only the interpreter (chapter 12.11).
pub fn ship(unit: &Unit, exe: &Path) -> Result<(), String> {
    let own = unit.root.as_ref().map(|r| r.join("python")).filter(|p| p.is_dir());
    if !used(unit) || (unit.python_env.is_none() && own.is_none()) {
        return Ok(());
    }
    let to = exe.parent().unwrap_or(Path::new(".")).join("lib").join("python");
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(|e| format!("cannot remove {}: {e}", to.display()))?;
    }
    // The project's own modules, `python/` beside `src/`, ship with them.
    if let Some(own) = &own {
        copy_dir(own, &to)?;
    }
    let Some(site) = &unit.python_env else { return Ok(()) };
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
    let home = unit
        .python_home
        .as_ref()
        .map(|p| p.prefix.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$"))
        .unwrap_or_default();
    if !used(unit) {
        return;
    }
    // The project's own Python modules (`python/` beside `src/`), then the
    // environment of `[python-dependencies]`.
    let own = unit.root.as_ref().map(|r| r.join("python")).filter(|p| p.is_dir());
    let paths = own
        .iter()
        .map(PathBuf::as_path)
        .chain(site)
        .map(|s| {
            let text = s.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
            format!("\"{text}\"")
        })
        .collect::<Vec<_>>()
        .join(", ");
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
    let mut dirs = crate::pystubs::dirs(unit.root.as_deref(), site);
    let imported = crate::pystubs::imported(&texts);
    if let (Some(root), Some(site)) = (unit.root.as_deref(), site) {
        let left: Vec<&String> = imported.iter().filter(|m| crate::pystubs::unread(m, &dirs, site)).collect();
        let python = unit.python_home.as_ref().map_or_else(|| PathBuf::from(interpreter()), Pinned::python);
        // Before the environment, the last of `dirs`.
        let made = crate::pystubs::from_sources(root, site, &python, &left);
        dirs.splice(dirs.len() - 1..dirs.len() - 1, made);
    }
    let stubs: Vec<(String, PathBuf)> =
        imported.iter().filter_map(|m| crate::pystubs::find(m, &dirs).map(|p| (m.clone(), p))).collect();
    let untyped = crate::pystubs::untyped(&imported, &stubs, site);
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
            "// Generated by `dovy`: where the program's Python packages are (chapter 12.11).\n\ninternal fun environment(): List<String> = [{paths}]\n\n// Whether the program is an extension module, which Python loads (15.3).\ninternal fun isExtension(): Bool = {}\n\n// The pinned interpreter in dovy's cache, or empty (12.11).\ninternal fun pythonHome(): String = \"{home}\"\n{untyped}",
            unit.python_module.is_some()
        ),
        package,
        generated: true,
        script: false,
    });
}

// --- Extension modules, `[lib] type = "python"` (chapter 15.3) ---

/// A type as an exported signature writes it.
#[derive(Debug, Clone, PartialEq)]
enum PyTy {
    Named(String, Vec<PyTy>),
    Nullable(Box<PyTy>),
    Other(String),
}

impl PyTy {
    fn of(node: &dovy_syntax::SyntaxNode) -> PyTy {
        use dovy_syntax::SyntaxKind::*;
        match node.kind() {
            NULLABLE_TYPE => match node.children().next() {
                Some(inner) => PyTy::Nullable(Box::new(PyTy::of(&inner))),
                None => PyTy::Other(node.text().to_string()),
            },
            PATH_TYPE => {
                let name = node.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string()).unwrap_or_default();
                let args = node
                    .children()
                    .find(|n| n.kind() == TYPE_ARGS)
                    .map(|a| a.children().filter(|n| n.kind() != ANNOTATION).map(|t| PyTy::of(&t)).collect())
                    .unwrap_or_default();
                PyTy::Named(name.split_whitespace().collect(), args)
            }
            _ => PyTy::Other(node.text().to_string()),
        }
    }

    fn show(&self) -> String {
        match self {
            PyTy::Named(n, args) if args.is_empty() => n.clone(),
            PyTy::Named(n, args) => format!("{n}<{}>", args.iter().map(PyTy::show).collect::<Vec<_>>().join(", ")),
            PyTy::Nullable(t) => format!("{}?", t.show()),
            PyTy::Other(t) => t.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }
}

/// An exported function or value: its Dovy name, its Python name, and its
/// parameters or fields.
#[derive(Debug, Clone)]
struct Exported {
    name: String,
    python: String,
    params: Vec<(String, PyTy)>,
    /// Which parameters have a default value.
    optional: Vec<bool>,
    ret: Option<PyTy>,
}

/// The most parameters with defaults an exported function can have: the
/// glue calls it once for each combination Python can pass.
const MAX_OPTIONAL: usize = 6;

/// The `@Export` functions and values of the module's own files.
fn exported(files: &[&crate::project::File]) -> Result<(Vec<Exported>, Vec<Exported>), String> {
    use dovy_syntax::SyntaxKind::*;
    let mut funs = Vec::new();
    let mut values = Vec::new();
    for f in files {
        let parse = dovy_syntax::parse(&f.text);
        for decl in parse.syntax().children() {
            let export = decl
                .children()
                .filter(|n| n.kind() == ANNOTATION)
                .find(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Export"));
            let Some(export) = export else { continue };
            let name = decl.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()).unwrap_or_default();
            let python = export
                .descendants_with_tokens()
                .find(|t| t.kind() == STR_TEXT)
                .map(|t| t.to_string())
                .unwrap_or_else(|| name.clone());
            let typed = |n: &dovy_syntax::SyntaxNode| -> Option<(String, PyTy)> {
                let pname = n.children().find(|c| c.kind() == NAME)?.text().to_string();
                let ty = n.children().find(|c| c.kind() != NAME && c.kind() != ANNOTATION && c.kind() != LITERAL)?;
                Some((pname, PyTy::of(&ty)))
            };
            match decl.kind() {
                FUN_DECL => {
                    let mut params = Vec::new();
                    let mut optional = Vec::new();
                    if let Some(list) = decl.children().find(|n| n.kind() == PARAM_LIST) {
                        for p in list.children().filter(|n| n.kind() == PARAM) {
                            optional.push(p.children_with_tokens().any(|t| t.kind() == EQ));
                            params.push(typed(&p).ok_or_else(|| {
                                format!(
                                    "{}: the exported function `{name}` needs a written type for each parameter",
                                    f.display
                                )
                            })?);
                        }
                    }
                    let ret = decl
                        .children()
                        .find(|n| n.kind() == RET_TYPE)
                        .and_then(|r| r.children().next())
                        .map(|t| PyTy::of(&t));
                    if optional.iter().filter(|o| **o).count() > MAX_OPTIONAL {
                        return Err(format!(
                            "{}: the exported function `{name}` has more than {MAX_OPTIONAL} parameters with defaults",
                            f.display
                        ));
                    }
                    funs.push(Exported { name, python, params, optional, ret });
                }
                VALUE_DECL => {
                    let mut params = Vec::new();
                    if let Some(header) = decl.children().find(|n| n.kind() == HEADER) {
                        for p in header.children().filter(|n| n.kind() == FIELD) {
                            params.push(typed(&p).ok_or_else(|| {
                                format!(
                                    "{}: the exported value `{name}` needs a written type for each field",
                                    f.display
                                )
                            })?);
                        }
                    }
                    let optional = vec![false; params.len()];
                    values.push(Exported { name, python, params, optional, ret: None });
                }
                _ => {
                    return Err(format!(
                        "{}: `@Export` in a Python extension module goes on functions and values (chapter 15.3)",
                        f.display
                    ));
                }
            }
        }
    }
    Ok((funs, values))
}

/// What a project of kind `python` adds to its own files: the glue in
/// Dovy, the module's C code, and the Python name of the module.
#[derive(Debug, Clone)]
pub struct Extension {
    pub c: String,
}

/// The module's Dovy glue (a file of the root package) and its C code.
pub fn add_extension(unit: &mut Unit) -> Result<Extension, String> {
    let module = unit.name.clone();
    let own: Vec<&crate::project::File> =
        unit.files.iter().zip(&unit.file_scope).filter(|(f, s)| **s == 0 && !f.generated).map(|(f, _)| f).collect();
    let package = own.iter().find(|f| f.path.ends_with("lib.dovy")).map(|f| f.package.clone()).unwrap_or_default();
    let (funs, values) = exported(&own)?;
    if funs.is_empty() && values.is_empty() {
        eprintln!("warning: the Python module `{module}` exports nothing; mark what Python calls `@Export`");
    }
    let value_names: Vec<&str> = values.iter().map(|v| v.name.as_str()).collect();
    let mut dovy = format!(
        "// Generated by `dovy`: the Python module `{module}` (chapter 15.3). Do not edit.\n\nimport python\nimport python.{{PyError}}\n\n"
    );
    // Values: Dovy to Python, and back.
    for v in &values {
        let n = &v.name;
        let p = &v.python;
        dovy.push_str(&format!("fun __pyOut_{n}(x: {n}): Result<dyn, PyError> {{\n    var args: List<dyn> = []\n"));
        for (f, t) in &v.params {
            dovy.push_str(&format!("    args.add({})\n", out_expr(t, &format!("x.{f}"), &value_names)));
        }
        dovy.push_str(&format!("    return python.__construct(\"{module}\", \"{p}\", args)\n}}\n\n"));
        dovy.push_str(&format!("fun __pyIn_{n}(x: dyn): {n}? {{\n"));
        for (f, t) in &v.params {
            dovy.push_str(&format!(
                "    let d_{f} = match python.__field(x, \"{p}\", \"{f}\") {{\n        Ok(d) -> d\n        Err(e) -> return null\n    }}\n"
            ));
            dovy.push_str(&format!("    let {f} = {}\n", in_expr(t, &format!("d_{f}"), &value_names, "return null")));
        }
        let fields: Vec<&str> = v.params.iter().map(|(f, _)| f.as_str()).collect();
        dovy.push_str(&format!("    return {n}({})\n}}\n\n", fields.join(", ")));
        dovy.push_str(&format!(
            "fun __pyOutList_{n}(xs: List<{n}>): Result<dyn, PyError> {{\n    var out: List<dyn> = []\n    for x in xs {{\n        out.add(__pyOut_{n}(x)?)\n    }}\n    let d: dyn = out\n    return Ok(d)\n}}\n\n"
        ));
        dovy.push_str(&format!(
            "fun __pyInList_{n}(x: dyn): List<{n}>? {{\n    let items = (x as? List<dyn>) ?? return null\n    var out: List<{n}> = []\n    for i in items {{\n        out.add(__pyIn_{n}(i) ?? return null)\n    }}\n    return out\n}}\n\n"
        ));
    }
    // Functions: the body that converts and calls, and the wrapper C calls.
    let mut c_decls = String::new();
    let mut c_methods = String::new();
    for (i, f) in funs.iter().enumerate() {
        let n = &f.name;
        dovy.push_str(&format!("fun __pyCall_{i}(__args: List<dyn>): Result<dyn, PyError> {{\n"));
        let convert = |k: usize, p: &str, t: &PyTy| {
            let err = format!("return Err(python.__argumentError(\"{}\", \"{p}\", \"{}\"))", f.python, t.show());
            format!("let {p} = {}\n", in_expr(t, &format!("__args[{k}]"), &value_names, &err))
        };
        let optional: Vec<usize> = (0..f.params.len()).filter(|k| f.optional[*k]).collect();
        for (k, (p, t)) in f.params.iter().enumerate() {
            if f.optional[k] {
                dovy.push_str(&format!("    let __has_{k} = not python.__isMissing(__args[{k}])\n"));
            } else {
                dovy.push_str(&format!("    {}", convert(k, p, t)));
            }
        }
        // One call for each set of defaulted parameters Python passed, the
        // others left to their defaults: arguments after a skipped one go
        // by name.
        for set in (0..1usize << optional.len()).rev() {
            let present = |k: usize| optional.iter().position(|o| *o == k).is_none_or(|j| set & (1 << j) != 0);
            let mut by_name = false;
            let mut args = Vec::new();
            for (k, (p, _)) in f.params.iter().enumerate() {
                if !present(k) {
                    by_name = true;
                } else if by_name {
                    args.push(format!("{p} = {p}"));
                } else {
                    args.push(p.clone());
                }
            }
            let call = format!("{n}({})", args.join(", "));
            let last = set == 0;
            let indent = if last { "    " } else { "        " };
            if !last {
                let conds: Vec<String> = optional
                    .iter()
                    .enumerate()
                    .map(|(j, k)| if set & (1 << j) != 0 { format!("__has_{k}") } else { format!("not __has_{k}") })
                    .collect();
                dovy.push_str(&format!("    if {} {{\n", conds.join(" and ")));
            }
            for (j, k) in optional.iter().enumerate() {
                if set & (1 << j) != 0 {
                    let (p, t) = &f.params[*k];
                    dovy.push_str(&format!("{indent}{}", convert(*k, p, t)));
                }
            }
            dovy.push_str(&call_tail(&f.ret, &call, &value_names, indent));
            if !last {
                dovy.push_str("    }\n");
            }
        }
        dovy.push_str("}\n\n");
        let names: Vec<String> = f.params.iter().map(|(p, _)| format!("\"{p}\"")).collect();
        let defaults: Vec<String> = optional.iter().map(|k| format!("\"{}\"", f.params[*k].0)).collect();
        let symbol = format!("dovy_py_{}_{i}", c_ident(&module));
        dovy.push_str(&format!(
            "@Export(\"{symbol}\")\nfun __py_{i}(args: Ptr<Unit>, kwargs: Ptr<Unit>?): Ptr<Unit>? =\n    python.__exportCall(args, kwargs, \"{}\", [{}], [{}], {{ a -> __pyCall_{i}(a) }})\n\n",
            f.python,
            names.join(", "),
            defaults.join(", ")
        ));
        c_decls.push_str(&format!(
            "extern PyObject *{symbol}(PyObject *args, PyObject *kwargs);\nstatic PyObject *w_{i}(PyObject *self, PyObject *args, PyObject *kwargs) {{\n    (void)self;\n    return dovy_call({symbol}, args, kwargs);\n}}\n\n"
        ));
        c_methods.push_str(&format!(
            "    {{\"{}\", (PyCFunction)(void (*)(void))w_{i}, METH_VARARGS | METH_KEYWORDS, NULL}},\n",
            f.python
        ));
    }
    unit.files.push(crate::project::File {
        display: format!("<python>/{module}.dovy"),
        path: PathBuf::from(format!("<python>/{module}.dovy")),
        text: dovy,
        package,
        generated: true,
        script: false,
    });
    unit.file_scope.push(0);
    let classes = class_source(&values);
    let c = format!(
        r#"/* The Python module `{module}`, generated by dovy from its `@Export` functions and values. */
#define PY_SSIZE_T_CLEAN
#include <Python.h>

typedef PyObject *(*dovy_fn)(PyObject *, PyObject *);

/* The Dovy function runs on a fiber, with the GIL given back; it answers
   (0, value), or (1, exception), which is raised here, on the caller's
   thread, where Python keeps its exceptions. */
static PyObject *dovy_call(dovy_fn f, PyObject *args, PyObject *kwargs) {{
    PyObject *r;
    Py_BEGIN_ALLOW_THREADS
    r = f(args, kwargs);
    Py_END_ALLOW_THREADS
    if (r == NULL) {{
        PyErr_SetString(PyExc_SystemError, "the Dovy function gave no answer");
        return NULL;
    }}
    long status = PyLong_AsLong(PyTuple_GetItem(r, 0));
    PyObject *v = PyTuple_GetItem(r, 1);
    Py_INCREF(v);
    Py_DECREF(r);
    if (status == 0) {{
        return v;
    }}
    if (PyExceptionInstance_Check(v)) {{
        PyErr_SetObject((PyObject *)Py_TYPE(v), v);
    }} else {{
        PyErr_SetString(PyExc_RuntimeError, "the Dovy function failed");
    }}
    Py_DECREF(v);
    return NULL;
}}

{c_decls}static PyMethodDef methods[] = {{
{c_methods}    {{NULL, NULL, 0, NULL}}
}};

static struct PyModuleDef module = {{PyModuleDef_HEAD_INIT, "{module}", NULL, -1, methods}};

static const char *classes = {classes};

PyMODINIT_FUNC PyInit_{module}(void) {{
    PyObject *m = PyModule_Create(&module);
    if (m == NULL) {{
        return NULL;
    }}
    PyObject *d = PyModule_GetDict(m);
    PyObject *r = PyRun_String(classes, Py_file_input, d, d);
    if (r == NULL) {{
        Py_DECREF(m);
        return NULL;
    }}
    Py_DECREF(r);
    return m;
}}
"#
    );
    Ok(Extension { c })
}

/// The end of an exported function's glue: the call, and its answer as
/// `dyn` or as the Python error of its `Err`.
fn call_tail(ret: &Option<PyTy>, call: &str, values: &[&str], indent: &str) -> String {
    let none = "let none: dyn = null\n{i}return Ok(none)\n";
    let body = match ret {
        None => format!("{call}\n{{i}}{none}"),
        Some(PyTy::Named(r, targs)) if r == "Result" => {
            let head = format!(
                "let v = match {call} {{\n{{i}}    Ok(x) -> x\n{{i}}    Err(e) -> return Err(python.__errorOf(e))\n{{i}}}}\n"
            );
            match targs.first() {
                Some(PyTy::Named(u, a)) if u == "Unit" && a.is_empty() => format!("{head}{{i}}{none}"),
                Some(t) => format!("{head}{{i}}let d: dyn = {}\n{{i}}return Ok(d)\n", out_expr(t, "v", values)),
                None => format!("{head}{{i}}{none}"),
            }
        }
        Some(PyTy::Named(u, a)) if u == "Unit" && a.is_empty() => format!("{call}\n{{i}}{none}"),
        Some(t) => format!("let v = {call}\n{{i}}let d: dyn = {}\n{{i}}return Ok(d)\n", out_expr(t, "v", values)),
    };
    format!("{indent}{}", body.replace("{i}", indent))
}

/// A name as a C identifier.
fn c_ident(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// Dovy code that converts the `dyn` `expr`, from Python, to `ty`, or runs
/// `fail` (a `return`) when it is not one.
fn in_expr(ty: &PyTy, expr: &str, values: &[&str], fail: &str) -> String {
    match ty {
        PyTy::Nullable(inner) => {
            format!("if python.__isNone({expr}) {{ null }} else {{ {} }}", in_expr(inner, expr, values, fail))
        }
        PyTy::Named(n, args) if args.is_empty() && values.contains(&n.as_str()) => {
            format!("__pyIn_{n}({expr}) ?? {fail}")
        }
        PyTy::Named(l, args)
            if l == "List"
                && args.len() == 1
                && matches!(&args[0], PyTy::Named(n, a) if a.is_empty() && values.contains(&n.as_str())) =>
        {
            let PyTy::Named(n, _) = &args[0] else { unreachable!() };
            format!("__pyInList_{n}({expr}) ?? {fail}")
        }
        PyTy::Named(n, args) if args.is_empty() && n == "f64" => format!("python.__float({expr}) ?? {fail}"),
        t => format!("({expr} as? {}) ?? {fail}", t.show()),
    }
}

/// Dovy code that converts `expr` of `ty` to what goes back to Python, as
/// `dyn`.
fn out_expr(ty: &PyTy, expr: &str, values: &[&str]) -> String {
    match ty {
        PyTy::Named(n, args) if args.is_empty() && values.contains(&n.as_str()) => format!("__pyOut_{n}({expr})?"),
        PyTy::Named(l, args)
            if l == "List"
                && args.len() == 1
                && matches!(&args[0], PyTy::Named(n, a) if a.is_empty() && values.contains(&n.as_str())) =>
        {
            let PyTy::Named(n, _) = &args[0] else { unreachable!() };
            format!("__pyOutList_{n}({expr})?")
        }
        PyTy::Nullable(inner) if matches!(&**inner, PyTy::Named(n, a) if a.is_empty() && values.contains(&n.as_str())) =>
        {
            let PyTy::Named(n, _) = &**inner else { unreachable!() };
            format!("python.__orNone({expr}, {{ x -> __pyOut_{n}(x) }})?")
        }
        _ => expr.to_string(),
    }
}

/// The Python classes of the exported values, as a C string literal: each
/// immutable, compared and hashed by its fields.
fn class_source(values: &[Exported]) -> String {
    let mut py = String::new();
    for v in values {
        let fields: Vec<&str> = v.params.iter().map(|(f, _)| f.as_str()).collect();
        let tuple = |o: &str| {
            if fields.is_empty() {
                "()".to_string()
            } else {
                format!("({},)", fields.iter().map(|f| format!("{o}.{f}")).collect::<Vec<_>>().join(", "))
            }
        };
        let names = if fields.is_empty() {
            "()".to_string()
        } else {
            format!("({},)", fields.iter().map(|f| format!("'{f}'")).collect::<Vec<_>>().join(", "))
        };
        let p = &v.python;
        py.push_str(&format!("class {p}:\n    __slots__ = {names}\n    __match_args__ = {names}\n"));
        let params: String = fields.iter().map(|f| format!(", {f}")).collect();
        py.push_str(&format!("    def __init__(self{params}):\n"));
        for f in &fields {
            py.push_str(&format!("        object.__setattr__(self, '{f}', {f})\n"));
        }
        if fields.is_empty() {
            py.push_str("        pass\n");
        }
        py.push_str(&format!(
            "    def __setattr__(self, name, value):\n        raise AttributeError('{p} is a value: its fields do not change')\n"
        ));
        py.push_str(&format!(
            "    def __eq__(self, other):\n        return type(other) is type(self) and {} == {}\n",
            tuple("self"),
            tuple("other")
        ));
        py.push_str(&format!("    def __hash__(self):\n        return hash({})\n", tuple("self")));
        let shown: Vec<String> = fields.iter().map(|f| format!("{f}={{self.{f}!r}}")).collect();
        py.push_str(&format!("    def __repr__(self):\n        return f'{p}({})'\n\n", shown.join(", ")));
    }
    let mut c = String::from("\"\"");
    for line in py.lines() {
        let escaped = line.replace('\\', "\\\\").replace('"', "\\\"");
        c.push_str(&format!("\n    \"{escaped}\\n\""));
    }
    c
}

/// Build the extension module: the C code compiled against the Python
/// headers and linked with the Dovy object and runtime into
/// `<name><EXT_SUFFIX>`, which exports only `PyInit_<name>`. Python
/// itself is not linked: the interpreter that imports the module has it.
pub fn build_extension(
    pin: Option<&Pinned>,
    ext: &Extension,
    object: &Path,
    runtime: &Path,
    name: &str,
    out: &Path,
    libs: &[String],
) -> Result<Vec<PathBuf>, String> {
    let target = crate::targets::name_of(crate::targets::current()).to_string();
    let (suffix, include) = if crate::targets::cross() {
        // Another target: the headers of the pinned interpreter downloaded
        // for it, and the suffix its Python imports.
        let Some(p) = pin else {
            return Err(format!(
                "a Python extension module for {target} needs that target's Python headers: pin the interpreter \
                 with `[python] version` in dovy.toml, and dovy downloads its build for {target}"
            ));
        };
        if target.starts_with("windows") {
            return Err(
                "a Python extension module for Windows is built on Windows, where the MSVC tools link it against \
                 the interpreter's import library"
                    .into(),
            );
        }
        let suffix = ext_suffix(&target, &p.minor)
            .ok_or_else(|| format!("dovy builds no Python extension modules for {target}"))?;
        (suffix, p.prefix.join("include").join(format!("python{}", p.minor)).display().to_string())
    } else {
        let python = pin.map_or_else(|| PathBuf::from(interpreter()), Pinned::python);
        if cfg!(windows) {
            return build_extension_msvc(&python, ext, object, runtime, name, out, libs);
        }
        let info = python_output(
            &python,
            &[
                "-c",
                "import sysconfig; print(sysconfig.get_config_var('EXT_SUFFIX')); print(sysconfig.get_paths()['include'])",
            ],
        )
        .map_err(|e| format!("a Python extension module needs Python: {e}"))?;
        let mut lines = info.lines();
        let suffix = lines.next().unwrap_or(".so").trim().to_string();
        let include = lines.next().unwrap_or_default().trim().to_string();
        (suffix, include)
    };
    std::fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let c_file = out.join(format!("{name}-python.c"));
    std::fs::write(&c_file, &ext.c).map_err(|e| format!("cannot write {}: {e}", c_file.display()))?;
    let module = out.join(format!("{name}{suffix}"));
    let tc = crate::toolchain::current()?;
    let mut cmd = tc.linker();
    cmd.arg("-shared").arg("-fPIC").arg(format!("-I{include}")).arg(&c_file);
    if target.starts_with("macos") {
        let list = out.join(format!("{name}.exports"));
        std::fs::write(&list, format!("_PyInit_{name}\n")).map_err(|e| e.to_string())?;
        cmd.arg("-Wl,-undefined,dynamic_lookup")
            .arg(format!("-Wl,-exported_symbols_list,{}", list.display()))
            .arg("-Wl,-dead_strip");
    } else {
        let list = out.join(format!("{name}.exports"));
        std::fs::write(&list, format!("{{\n  global: PyInit_{name};\n  local: *;\n}};\n"))
            .map_err(|e| e.to_string())?;
        cmd.arg(format!("-Wl,--version-script={}", list.display())).arg("-Wl,--gc-sections");
    }
    cmd.arg(object).args(crate::link::others(object)).arg(runtime).arg("-o").arg(&module).args(libs);
    let shown = format!("{cmd:?}");
    let done =
        cmd.output().map_err(|e| format!("linking the Python module failed: cannot run the C compiler ({e})"))?;
    if !done.status.success() {
        return Err(format!(
            "linking the Python module failed\n  command: {shown}\n{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        ));
    }
    Ok(vec![module])
}

/// The `EXT_SUFFIX` CPython `minor` (`3.13`) imports extension modules
/// with on `target`, for modules built on another machine; free-threaded
/// builds are not pinned, so the ABI tag has no `t`.
fn ext_suffix(target: &str, minor: &str) -> Option<String> {
    let tag = minor.replace('.', "");
    Some(match target {
        "linux-x64" => format!(".cpython-{tag}-x86_64-linux-gnu.so"),
        "linux-arm64" => format!(".cpython-{tag}-aarch64-linux-gnu.so"),
        "macos-x64" | "macos-arm64" => format!(".cpython-{tag}-darwin.so"),
        _ => return None,
    })
}

/// The module on Windows: the C code compiled with `cl.exe`, and a DLL
/// named `<name><EXT_SUFFIX>` (`fasttext.cp313-win_amd64.pyd`) linked with
/// `link.exe` against the interpreter's import library, exporting only
/// `PyInit_<name>`.
fn build_extension_msvc(
    python: &Path,
    ext: &Extension,
    object: &Path,
    runtime: &Path,
    name: &str,
    out: &Path,
    libs: &[String],
) -> Result<Vec<PathBuf>, String> {
    let info = python_output(
        python,
        &[
            "-c",
            "import os, sys, sysconfig; print(sysconfig.get_config_var('EXT_SUFFIX')); \
             print(sysconfig.get_paths()['include']); print(os.path.join(sys.base_prefix, 'libs'))",
        ],
    )
    .map_err(|e| format!("a Python extension module needs Python: {e}"))?;
    let mut lines = info.lines().map(str::trim);
    let suffix = lines.next().filter(|s| !s.is_empty()).unwrap_or(".pyd").to_string();
    let include = lines.next().unwrap_or_default().to_string();
    let libs_dir = lines.next().unwrap_or_default().to_string();
    std::fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let c_file = out.join(format!("{name}-python.c"));
    std::fs::write(&c_file, &ext.c).map_err(|e| format!("cannot write {}: {e}", c_file.display()))?;
    let triple = crate::targets::current();
    let c_object = out.join(format!("{name}-python.obj"));
    let mut cl = crate::clib::find_msvc_tool(triple, "cl.exe")?;
    cl.args(["/nologo", "/c", "/O2", "/MD"])
        .arg(format!("/I{include}"))
        .arg(&c_file)
        .arg(format!("/Fo{}", c_object.display()));
    run_tool(&mut cl, "compiling the Python module's C code")?;
    let module = out.join(format!("{name}{suffix}"));
    let mut link = match std::env::var_os("DOVY_LINKER") {
        Some(l) => Command::new(l),
        None => crate::clib::find_msvc_tool(triple, "link.exe")?,
    };
    link.args(["/NOLOGO", "/DLL", "/INCREMENTAL:NO", "/OPT:REF"])
        .arg(format!("/EXPORT:PyInit_{name}"))
        .arg(format!("/OUT:{}", module.display()))
        .arg(format!("/LIBPATH:{libs_dir}"))
        .arg(&c_object)
        .arg(object)
        .args(crate::link::others(object))
        .arg(runtime)
        .args(crate::clib::MSVC_SYSTEM_LIBS);
    for l in libs {
        if let Some(dir) = l.strip_prefix("-L") {
            link.arg(format!("/LIBPATH:{dir}"));
        } else if let Some(n) = l.strip_prefix("-l") {
            link.arg(format!("{n}.lib"));
        } else {
            link.arg(l);
        }
    }
    run_tool(&mut link, "linking the Python module")?;
    // link.exe also writes an import library and an export file.
    for extra in ["lib", "exp"] {
        let _ = std::fs::remove_file(module.with_extension(extra));
    }
    Ok(vec![module])
}

fn run_tool(cmd: &mut Command, what: &str) -> Result<(), String> {
    let shown = format!("{cmd:?}");
    let done = cmd.output().map_err(|e| format!("{what} failed: cannot run it ({e})"))?;
    if !done.status.success() {
        return Err(format!(
            "{what} failed\n  command: {shown}\n{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        ));
    }
    Ok(())
}

// --- The pinned interpreter, `[python] version` (chapter 12.11) ---

/// A relocatable CPython that `dovy` provides: where it is unpacked, and
/// its `major.minor`.
#[derive(Debug, Clone)]
pub struct Pinned {
    pub prefix: PathBuf,
    pub minor: String,
    /// The Dovy name of the target it runs on.
    pub target: String,
}

impl Pinned {
    /// Its interpreter.
    pub fn python(&self) -> PathBuf {
        if self.target.starts_with("windows") {
            self.prefix.join("python.exe")
        } else {
            self.prefix.join("bin").join("python3")
        }
    }
}

/// The interpreters `dovy` downloads by default: the relocatable builds of
/// python-build-standalone, from one release, with the newest patch of
/// each version in it. `DOVY_PYTHON_SOURCE` names another place with the
/// same files, a `file://` directory included.
const STANDALONE: &str = "https://github.com/astral-sh/python-build-standalone/releases/download/20251014";
const STANDALONE_TAG: &str = "20251014";
const STANDALONE_VERSIONS: &[&str] = &["3.13.9", "3.12.12", "3.11.14", "3.10.19", "3.9.24"];

/// The platform of a target, as the relocatable builds name it.
fn standalone_triple(target: &str) -> Option<&'static str> {
    Some(match target {
        "macos-arm64" => "aarch64-apple-darwin",
        "macos-x64" => "x86_64-apple-darwin",
        "linux-x64" => "x86_64-unknown-linux-gnu",
        "linux-arm64" => "aarch64-unknown-linux-gnu",
        "linux-x64-musl" => "x86_64-unknown-linux-musl",
        "windows-x64" | "windows-x64-gnu" => "x86_64-pc-windows-msvc",
        "windows-arm64" => "aarch64-pc-windows-msvc",
        _ => return None,
    })
}

/// The archive of `version` (`3.13` or `3.13.1`) for `triple` at `source`:
/// a `file://` directory is listed, and the newest matching patch taken;
/// another source has the default release's files.
fn standalone_file(source: &str, version: &str, triple: &str) -> Result<(String, String), String> {
    let suffix = format!("-{triple}-install_only.tar.gz");
    let parse = |name: &str| -> Option<(Vec<u32>, String)> {
        let rest = name.strip_prefix("cpython-")?.strip_suffix(&suffix)?;
        let full = rest.split('+').next()?;
        let parts: Option<Vec<u32>> = full.split('.').map(|p| p.parse().ok()).collect();
        Some((parts?, full.to_string()))
    };
    let wanted = |full: &str| full == version || full.starts_with(&format!("{version}."));
    if let Some(dir) = source.strip_prefix("file://") {
        let mut found: Vec<(Vec<u32>, String, String)> = std::fs::read_dir(dir)
            .map_err(|e| format!("cannot read {dir}: {e}"))?
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let (parts, full) = parse(&name)?;
                wanted(&full).then_some((parts, full, name))
            })
            .collect();
        found.sort();
        let (_, full, name) = found.pop().ok_or_else(|| {
            format!("{dir} has no interpreter for Python {version} on this target (cpython-{version}.*{suffix})")
        })?;
        return Ok((name, full));
    }
    let full = STANDALONE_VERSIONS.iter().find(|v| wanted(v)).ok_or_else(|| {
        format!(
            "[python] version = \"{version}\": dovy provides Python {}; write one of them, or \"system\"",
            STANDALONE_VERSIONS.iter().map(|v| v.rsplit_once('.').map_or(*v, |p| p.0)).collect::<Vec<_>>().join(", ")
        )
    })?;
    if triple == "aarch64-pc-windows-msvc" && ["3.9.", "3.10."].iter().any(|old| full.starts_with(old)) {
        return Err(format!(
            "[python] version = \"{version}\": dovy provides Python 3.11 and later for Windows on Arm; write a later one, or \"system\""
        ));
    }
    Ok((format!("cpython-{full}+{STANDALONE_TAG}{suffix}"), full.to_string()))
}

/// The interpreter `[python] version` pins for `target`, downloaded into
/// `dovy`'s cache and recorded in the lock file with one archive and its
/// hash per target, or none for `"system"`.
pub fn pinned(root: &Path, graph: &Graph, opts: &DepOptions, target: &str) -> Result<Option<Pinned>, String> {
    let Some(version) = graph.packages[0].manifest.python.version.clone() else { return Ok(None) };
    // The interpreter is downloaded and unpacked once, in the cache.
    let _cache = crate::cachelock::hold();
    let triple = standalone_triple(target)
        .ok_or_else(|| format!("[python] version = \"{version}\": dovy provides no interpreter for {target}"))?;
    let source = std::env::var("DOVY_PYTHON_SOURCE").unwrap_or_else(|_| STANDALONE.to_string());
    let source = source.trim_end_matches('/').to_string();
    let old = crate::lockfile::read(root).unwrap_or_default();
    let mut foreign = dovy_pkg::lock::parse_foreign(&old)?;
    let at = foreign.iter().position(|f| f.kind == "interpreter" && f.name == "cpython");
    let matches =
        |f: &Foreign| f.version.as_deref().is_some_and(|v| v == version || v.starts_with(&format!("{version}.")));
    let update =
        opts.update.as_ref().is_some_and(|n| n.is_empty() || n.iter().any(|x| x == "python" || x == "cpython"));
    let locked = at.map(|i| &foreign[i]).filter(|f| matches(f) && !update).and_then(|f| {
        f.artifact(target)
            .map(|a| (f.source.clone(), a.file.clone(), a.sha256.clone(), f.version.clone().unwrap_or_default()))
    });
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    let (file, full) = match &locked {
        Some((src, file, sha, full)) => {
            let url = format!("{src}/{file}");
            let (_, sum) = dovy_pkg::archive::fetch(&url, &cache, opts.offline)?;
            if sum != format!("sha256:{sha}") {
                dovy_pkg::archive::forget(&url, &cache);
                return Err(format!(
                    "{url} has the checksum {sum}, but dovy.lock requires sha256:{sha}; the interpreter changed"
                ));
            }
            (file.clone(), full.clone())
        }
        None => {
            if opts.offline {
                return Err(format!(
                    "the Python {version} interpreter for {target} is not in dovy.lock, and fetching it needs the network; run without --offline"
                ));
            }
            let (file, full) = standalone_file(&source, &version, triple)?;
            let url = format!("{source}/{file}");
            let (_, sum) = dovy_pkg::archive::fetch(&url, &cache, false)?;
            let sha = sum.trim_start_matches("sha256:").to_string();
            let artifact = dovy_pkg::lock::Artifact { target: target.to_string(), file: file.clone(), sha256: sha };
            match at {
                Some(i) if foreign[i].version.as_deref() == Some(full.as_str()) && foreign[i].source == source => {
                    foreign[i].artifacts.retain(|a| a.target != target);
                    foreign[i].artifacts.push(artifact);
                }
                _ => {
                    foreign.retain(|f| !(f.kind == "interpreter" && f.name == "cpython"));
                    foreign.push(Foreign {
                        kind: "interpreter".into(),
                        name: "cpython".into(),
                        source: source.clone(),
                        version: Some(full.clone()),
                        artifacts: vec![artifact],
                        ..Default::default()
                    });
                }
            }
            let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
            if new != old {
                crate::lockfile::write(root, &new)?;
            }
            (file, full)
        }
    };
    let prefix = cache.join("python").join(file.trim_end_matches(".tar.gz"));
    let marker = prefix.join(".dovy-unpacked");
    if !marker.exists() {
        let url = format!("{}/{file}", locked.as_ref().map_or(source.as_str(), |l| l.0.as_str()));
        let (bytes, _) = dovy_pkg::archive::fetch(&url, &cache, opts.offline)?;
        if prefix.exists() {
            std::fs::remove_dir_all(&prefix).map_err(|e| format!("cannot remove {}: {e}", prefix.display()))?;
        }
        dovy_pkg::archive::unpack(&url, &bytes, &prefix)?;
        std::fs::write(&marker, &full).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    }
    let minor = full.split('.').take(2).collect::<Vec<_>>().join(".");
    if target.starts_with("macos") {
        name_by_rpath(&prefix, &minor)?;
    }
    Ok(Some(Pinned { prefix, minor, target: target.to_string() }))
}

/// The standalone builds name their library for macOS by a path of the
/// machine that built it (`/install/lib`), which a program linked with it
/// would look for: it is named by `@rpath` once, in the cache.
fn name_by_rpath(prefix: &Path, minor: &str) -> Result<(), String> {
    let file = format!("libpython{minor}.dylib");
    let (lib, marker) = (prefix.join("lib").join(&file), prefix.join(".dovy-rpath"));
    let tool = Path::new("/usr/bin/install_name_tool");
    if marker.exists() || !lib.is_file() || !tool.exists() {
        return Ok(());
    }
    run_tool(Command::new(tool).arg("-id").arg(format!("@rpath/{file}")).arg(&lib), "naming the Python library")?;
    // The change breaks the signature that macOS asks for.
    run_tool(Command::new("/usr/bin/codesign").args(["-f", "-s", "-"]).arg(&lib), "signing the Python library")?;
    std::fs::write(&marker, "").map_err(|e| format!("cannot write {}: {e}", marker.display()))
}

/// The linker flags of a pinned interpreter: its shared library, found at
/// run time next to the executable, where a release build ships it
/// (`lib/cpython`), or in `dovy`'s cache.
pub fn pinned_link_flags(p: &Pinned) -> Vec<String> {
    let lib = p.prefix.join("lib");
    if p.target.starts_with("windows") {
        return vec![format!("-L{}", p.prefix.join("libs").display()), format!("-lpython{}", p.minor.replace('.', ""))];
    }
    let here = if p.target.starts_with("macos") { "@executable_path" } else { "$ORIGIN" };
    vec![
        format!("-L{}", lib.display()),
        format!("-lpython{}", p.minor),
        format!("-Wl,-rpath,{here}/lib/cpython/lib"),
        format!("-Wl,-rpath,{}", lib.display()),
    ]
}

/// A release build ships the pinned interpreter next to the executable,
/// in `lib/cpython`, without its headers and its own tests.
pub fn ship_interpreter(p: &Pinned, exe: &Path) -> Result<(), String> {
    let dir = exe.parent().unwrap_or(Path::new("."));
    let to = dir.join("lib").join("cpython");
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(|e| format!("cannot remove {}: {e}", to.display()))?;
    }
    copy_tree(&p.prefix, &to, &|rel: &Path| {
        let s = rel.to_string_lossy().replace('\\', "/");
        s == "include"
            || s == "share"
            || s.starts_with(".dovy-")
            || s.ends_with("/test")
            || s.ends_with("/idlelib")
            || s.ends_with("/tkinter")
            || s.ends_with("__pycache__")
    })?;
    // Windows finds a DLL next to the executable.
    if p.target.starts_with("windows") {
        for name in [format!("python{}.dll", p.minor.replace('.', "")), "python3.dll".to_string()] {
            let from = p.prefix.join(&name);
            if from.exists() {
                std::fs::copy(&from, dir.join(&name)).map_err(|e| format!("cannot copy {}: {e}", from.display()))?;
            }
        }
    }
    Ok(())
}

/// Copy `from` to `to`, following links, leaving out what `skip` says (by
/// the path relative to `from`).
fn copy_tree(from: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<(), String> {
    fn walk(base: &Path, dir: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<(), String> {
        std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
        for entry in std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?.flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(base).unwrap_or(&path);
            if skip(rel) {
                continue;
            }
            let target = to.join(entry.file_name());
            if path.is_dir() {
                walk(base, &path, &target, skip)?;
            } else if path.exists() {
                std::fs::copy(&path, &target).map_err(|e| format!("cannot copy {}: {e}", path.display()))?;
            }
        }
        Ok(())
    }
    walk(from, from, to, skip)
}

#[cfg(test)]
mod tests {
    use super::wheel_rank;

    #[test]
    fn the_best_wheel_ranks_first() {
        for (better, worse) in [
            ("a-1-cp313-cp313-macosx_26_0_arm64.whl", "a-1-cp313-cp313-macosx_11_0_arm64.whl"),
            ("a-1-cp313-cp313-macosx_11_0_arm64.whl", "a-1-cp313-cp313-macosx_10_13_universal2.whl"),
            ("a-1-cp313-cp313-macosx_11_0_arm64.whl", "a-1-cp313-cp313-macosx_11_0_universal2.whl"),
            (
                "a-1-cp313-cp313-manylinux_2_28_x86_64.whl",
                "a-1-cp313-cp313-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
            ),
            ("a-1-cp313-cp313-manylinux2014_x86_64.whl", "a-1-cp313-cp313-linux_x86_64.whl"),
            ("a-1-cp313-cp313-win_amd64.whl", "a-1-cp310-abi3-win_amd64.whl"),
            ("a-1-cp310-abi3-win_amd64.whl", "a-1-cp39-abi3-win_amd64.whl"),
            ("https://host/x/a-1-cp39-abi3-win_amd64.whl", "a-1-py2.py3-none-any.whl"),
        ] {
            assert!(wheel_rank(better) > wheel_rank(worse), "{better} {worse}");
        }
    }
}
