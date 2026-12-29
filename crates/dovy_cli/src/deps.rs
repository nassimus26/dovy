// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The dependency commands (chapter 12.4, *Commands*): `add`, `remove`,
//! `update`, `outdated`, `tree`, `why`, `fetch`, `vendor` and `cache clean`.

use std::path::Path;

use dovy_pkg::features::Built;
use dovy_pkg::manifest::{Select, Source};
use dovy_pkg::resolve::Graph;
use dovy_pkg::version::Version;

use crate::project::{self, DepOptions};

/// How `dovy add` selects what to build.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct AddArgs {
    /// The repository, with an optional version requirement:
    /// `github.com/acme/orm@0.9`, or `--path ../utils`.
    pub repo: Option<String>,
    /// The name the code imports it by; the repository's name by default.
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long, conflicts_with_all = ["rev", "tag"])]
    pub branch: Option<String>,
    #[arg(long, conflicts_with = "tag")]
    pub rev: Option<String>,
    #[arg(long)]
    pub tag: Option<String>,
    /// The package's directory in the repository.
    #[arg(long)]
    pub dir: Option<String>,
    /// For a package of the registry (`dovy add json`): a registry other
    /// than the default one.
    #[arg(long, conflicts_with_all = ["branch", "rev", "tag", "dir", "path"])]
    pub registry: Option<String>,
    /// A local package instead of a repository.
    #[arg(long, conflicts_with_all = ["repo", "branch", "rev", "tag", "dir"])]
    pub path: Option<String>,
    /// Add it to `[dev-dependencies]`, for tests only.
    #[arg(long)]
    pub dev: bool,
    #[arg(long, value_delimiter = ',')]
    pub features: Vec<String>,
    /// Add it as an optional dependency: part of a build only when a
    /// feature enables it (chapter 12.7).
    #[arg(long, conflicts_with = "dev")]
    pub optional: bool,
    /// A Go module, for `import go` (chapter 15.11): `dovy add --go
    /// github.com/google/uuid[@v1.6.0]`, or `--go --path go/mylib` for a
    /// local one. It goes into `[go-dependencies]`.
    #[arg(long, conflicts_with_all = ["branch", "rev", "tag", "dir", "registry", "dev", "optional", "name"])]
    pub go: bool,
    /// A Rust crate, for `import rust` (chapter 15.4): `dovy add --rust
    /// serde_json[@1.0]` (or `dovy add rust:serde_json`), `--git URL` with
    /// `--tag`, `--branch` or `--rev`, or `--rust --path crates/mylib`. It
    /// goes into `[rust-dependencies]`.
    #[arg(long, conflicts_with_all = ["go", "dir", "registry", "dev", "optional", "name"])]
    pub rust: bool,
    /// For `--rust`, `--python` and `--c`: from a Git repository.
    #[arg(long, conflicts_with = "path")]
    pub git: Option<String>,
    /// For `--rust`: without the crate's default features.
    #[arg(long, requires = "rust")]
    pub no_default_features: bool,
    /// A Python package, for `import py` (chapter 15.3): `dovy add --python
    /// pandas[@2.2]` (or `dovy add py:pandas`), with `--extras` and
    /// `--index`, or `--git URL` with `--tag`, `--branch` or `--rev`. It
    /// goes into `[python-dependencies]`, resolved, locked and installed
    /// at once.
    #[arg(long, conflicts_with_all = ["go", "rust", "path", "dir", "registry", "dev", "optional", "name", "features"])]
    pub python: bool,
    /// For `--python`: the package's optional parts, `--extras sql,excel`.
    #[arg(long, value_delimiter = ',')]
    pub extras: Vec<String>,
    /// For `--python`: an index other than PyPI.
    #[arg(long)]
    pub index: Option<String>,
    /// For `--python`: `import py` binds Dovy's own typed package for it,
    /// such as `python.numpy`.
    #[arg(long)]
    pub typed: bool,
    /// For `--python`: the Python package even where a library of Dovy's
    /// own replaces it (chapter 15.10): `native = false`.
    #[arg(long)]
    pub no_native: bool,
    /// A C library, for `import c` (chapter 15.2): `dovy add --c sqlite3`
    /// (or `dovy add c:sqlite3`) for an installed one, `--vcpkg`, Conan's
    /// `zstd/1.5.6`, or `--git URL` for one that `dovy` builds. It goes
    /// into `[c-dependencies]`.
    #[arg(long, conflicts_with_all = ["go", "rust", "python", "path", "dir", "registry", "dev", "optional", "name", "features", "extras", "index", "typed", "no_native"])]
    pub c: bool,
    /// A package of npm, for `import js` in a page (chapter 23.5): `dovy
    /// add --js chart.js[@4]` (or `dovy add js:chart.js`), with the package
    /// of its types when it has none itself, or a local one, `--js
    /// --path js/lib`. It goes into `[js-dependencies]`, locked at once.
    #[arg(long, conflicts_with_all = ["go", "rust", "python", "c", "dir", "registry", "dev", "optional", "name", "features"])]
    pub js: bool,
    /// A package of Maven's, for `import java` (chapter 15.5): `dovy add
    /// --java org.apache.pdfbox:pdfbox[:3.0.3]`, or a jar, `--java --path
    /// libs/geo.jar`. It goes into `[java-dependencies]`, locked at once.
    #[arg(long, conflicts_with_all = ["go", "rust", "python", "c", "js", "dir", "registry", "dev", "optional", "features"])]
    pub java: bool,
    /// For `--c`: the vcpkg port of that name.
    #[arg(long, conflicts_with = "git")]
    pub vcpkg: bool,
    /// For `--c`: the header to import, when it is not named as the library.
    #[arg(long)]
    pub header: Option<String>,
}

fn root() -> Result<std::path::PathBuf, String> {
    project::find_root(Path::new("."))
}

fn read_doc(root: &Path) -> Result<toml_edit::DocumentMut, String> {
    let text = std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))
}

fn write_doc(root: &Path, doc: &toml_edit::DocumentMut) -> Result<(), String> {
    std::fs::write(root.join("dovy.toml"), doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))
}

/// The default key of a repository: its last path segment, as an
/// identifier.
fn default_key(repo: &str) -> String {
    let last = repo.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or(repo);
    let last = last.strip_suffix(".git").unwrap_or(last).to_ascii_lowercase();
    let key: String = last.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if key.starts_with(|c: char| c.is_ascii_digit()) { format!("_{key}") } else { key }
}

/// The last part of a repository's URL, most often its package's name.
fn repo_name(url: &str) -> Option<&str> {
    url.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next()
}

/// `dovy add`: write the dependency into the manifest, resolve, and lock.
pub fn add(args: &AddArgs, offline: bool) -> Result<(), String> {
    let of = |flag: bool, prefix: &str| flag || args.repo.as_deref().is_some_and(|r| r.starts_with(prefix));
    if args.git.is_some() && !of(args.rust, "rust:") && !of(args.python, "py:") && !of(args.c, "c:") {
        return Err(
            "--git goes with --rust, --python or --c; name a repository of Dovy's as `dovy add github.com/owner/repo`"
                .into(),
        );
    }
    if of(args.python, "py:")
        && args.git.is_none()
        && (args.tag.is_some() || args.branch.is_some() || args.rev.is_some())
    {
        return Err("--tag, --branch and --rev go with --git for a Python package; a version is `NAME@2.0`".into());
    }
    if of(args.c, "c:") {
        let spec = args.repo.as_deref().or_else(|| repo_name(args.git.as_deref()?));
        let a = crate::cadd::AddC {
            spec: spec.map(|s| s.strip_prefix("c:").unwrap_or(s)).unwrap_or_default().to_string(),
            vcpkg: args.vcpkg,
            git: args.git.clone(),
            tag: args.tag.clone(),
            branch: args.branch.clone(),
            rev: args.rev.clone(),
            header: args.header.clone(),
        };
        if a.git.is_none() && (a.tag.is_some() || a.branch.is_some() || a.rev.is_some()) {
            return Err("--tag, --branch and --rev go with --git for a C library".into());
        }
        eprintln!("{}", crate::cadd::add(&root()?, &a, offline)?);
        return Ok(());
    }
    if args.vcpkg || args.header.is_some() {
        return Err("--vcpkg and --header describe a C library; add it with --c".into());
    }
    if of(args.js, "js:") {
        let root = root()?;
        let mut doc = read_doc(&root)?;
        let spec = args.repo.as_deref().map(|r| r.strip_prefix("js:").unwrap_or(r));
        if spec.is_none() && args.path.is_none() {
            return Err("name a package of npm, such as `dovy add --js chart.js`".into());
        }
        let said = crate::jsimport::add(&root, &mut doc, spec.unwrap_or_default(), args.path.as_deref())?;
        let before = read_doc(&root)?;
        write_doc(&root, &doc)?;
        if let Err(e) = js_resolved(&root, None) {
            write_doc(&root, &before)?;
            return Err(e);
        }
        said.iter().for_each(|s| eprintln!("{s}"));
        return Ok(());
    }
    if of(args.java, "java:") {
        return add_java(args);
    }
    if args.go {
        return add_go(args, offline);
    }
    if args.rust || args.repo.as_deref().is_some_and(|r| r.starts_with("rust:")) {
        let a = crate::rustbridge::AddRust {
            spec: args.repo.as_deref().map(|r| r.strip_prefix("rust:").unwrap_or(r).to_string()),
            path: args.path.clone(),
            git: args.git.clone(),
            tag: args.tag.clone(),
            branch: args.branch.clone(),
            rev: args.rev.clone(),
            features: args.features.clone(),
            no_default_features: args.no_default_features,
        };
        eprintln!("{}", crate::rustbridge::add_rust(&root()?, &a, offline)?);
        return Ok(());
    }
    if args.python || args.repo.as_deref().is_some_and(|r| r.starts_with("py:")) {
        // A repository given alone is most often named as its package.
        let named = args.git.as_deref().and_then(repo_name);
        let spec = args.repo.as_deref().or(named).ok_or("name a Python package, such as `dovy add --python pandas`")?;
        let a = crate::python::AddPython {
            spec: spec.strip_prefix("py:").unwrap_or(spec).to_string(),
            extras: args.extras.clone(),
            index: args.index.clone(),
            git: args.git.clone(),
            tag: args.tag.clone(),
            branch: args.branch.clone(),
            rev: args.rev.clone(),
            typed: args.typed,
            no_native: args.no_native,
        };
        eprintln!("{}", crate::python::add(&root()?, &a, offline)?);
        return Ok(());
    }
    if !args.extras.is_empty() || args.index.is_some() || args.typed || args.no_native {
        return Err("--extras, --index, --typed and --no-native describe a Python package; add it with --python".into());
    }
    let root = root()?;
    let mut doc = read_doc(&root)?;
    let section = if args.dev { "dev-dependencies" } else { "dependencies" };
    let (key, value): (String, toml_edit::Item) = if let Some(p) = &args.path {
        let key = args.name.clone().unwrap_or_else(|| default_key(p));
        let mut t = toml_edit::InlineTable::new();
        t.insert("path", p.as_str().into());
        if !args.features.is_empty() {
            let mut a = toml_edit::Array::new();
            for f in &args.features {
                a.push(f.as_str());
            }
            t.insert("features", a.into());
        }
        if args.optional {
            t.insert("optional", true.into());
        }
        (key, toml_edit::value(t))
    } else if let Some(name) = args.repo.as_deref().filter(|r| !r.contains('/') && !r.contains(':')) {
        registry_dep(args, name, offline)?
    } else {
        let repo = args
            .repo
            .as_deref()
            .ok_or("name a package or a repository, such as `dovy add json` or `dovy add github.com/acme/orm@0.9`, or give --path")?;
        let (url, req) = match repo.rsplit_once('@') {
            Some((u, r)) if u.contains('/') => (u, Some(r)),
            _ => (repo, None),
        };
        let key = args.name.clone().unwrap_or_else(|| default_key(url));
        let fixed = [("branch", &args.branch), ("rev", &args.rev), ("tag", &args.tag)];
        let pick = fixed.iter().find_map(|(k, v)| v.as_ref().map(|v| (*k, v.clone())));
        if pick.is_some() && req.is_some() {
            return Err("give a version requirement or --branch, --rev or --tag, not both".into());
        }
        let req = match (req, &pick) {
            (Some(r), _) => Some(r.to_string()),
            (None, Some(_)) => None,
            // None given: the newest version, written into the manifest.
            (None, None) => {
                if offline {
                    return Err("finding the newest version needs the network; give a requirement".into());
                }
                let (fetch_url, _) = dovy_pkg::manifest::normalize_url(url)?;
                let cache = dovy_pkg::resolve::dovy_home().join("cache");
                let dir = args.dir.clone().unwrap_or_default();
                let newest = dovy_pkg::git::list_refs(&fetch_url, &cache)?
                    .iter()
                    .filter_map(|r| Version::from_tag(r.name.strip_prefix("refs/tags/")?, &dir))
                    .filter(|v| !v.is_pre())
                    .max()
                    .ok_or_else(|| format!("{url} has no version tags; add it with --branch, --rev or --tag"))?;
                Some(format!("{}.{}", newest.major, newest.minor))
            }
        };
        let simple = args.dir.is_none() && pick.is_none() && args.features.is_empty() && !args.optional;
        if simple {
            (key, toml_edit::value(format!("{url}@{}", req.unwrap_or_default())))
        } else {
            let mut t = toml_edit::InlineTable::new();
            t.insert("git", url.into());
            if let Some(r) = req {
                t.insert("version", r.into());
            }
            if let Some((k, v)) = pick {
                t.insert(k, v.into());
            }
            if let Some(d) = &args.dir {
                t.insert("dir", d.as_str().into());
            }
            if !args.features.is_empty() {
                let mut a = toml_edit::Array::new();
                for f in &args.features {
                    a.push(f.as_str());
                }
                t.insert("features", a.into());
            }
            if args.optional {
                t.insert("optional", true.into());
            }
            (key, toml_edit::value(t))
        }
    };
    // The key is checked as the manifest parser checks it.
    let check: toml::Table = format!("{key} = {}", value.to_string().trim()).parse().map_err(|e| format!("{e}"))?;
    dovy_pkg::manifest::parse_dep(&key, &check[&key], &root)?;
    let table = doc
        .entry(section)
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or_else(|| format!("[{section}] in dovy.toml is not a table"))?;
    if table.contains_key(&key) {
        return Err(format!("`{key}` is already a dependency; remove it first, or pick another name with --name"));
    }
    table.insert(&key, value);
    let backup = std::fs::read_to_string(root.join("dovy.toml")).unwrap_or_default();
    write_doc(&root, &doc)?;
    match project::graph(&root, &DepOptions { offline, dev: args.dev, ..Default::default() }) {
        Ok(g) => {
            let shown = g
                .packages
                .iter()
                .find(|p| p.name == key)
                .and_then(|p| p.locked.as_ref())
                .map(|l| l.version.clone().or(l.commit.clone()).unwrap_or_default())
                .unwrap_or_default();
            eprintln!("Added {key} {shown}");
            Ok(())
        }
        Err(e) => {
            // Leave the manifest as it was.
            let _ = std::fs::write(root.join("dovy.toml"), backup);
            Err(e)
        }
    }
}

/// The manifest entry of `dovy add <name>[@requirement]`, a package of
/// the registry: the newest published version's line when no requirement
/// is given.
fn registry_dep(args: &AddArgs, spec: &str, offline: bool) -> Result<(String, toml_edit::Item), String> {
    if args.branch.is_some() || args.rev.is_some() || args.tag.is_some() || args.dir.is_some() {
        return Err("--branch, --rev, --tag and --dir select from a repository; name it, like `dovy add github.com/acme/orm --branch main`".into());
    }
    let (package, req) = match spec.split_once('@') {
        Some((p, r)) => (p, Some(r.to_string())),
        None => (spec, None),
    };
    let index = crate::publish::open_index(args.registry.as_deref(), offline)?;
    let versions = index.versions(package)?;
    if versions.is_empty() {
        return Err(format!(
            "`{package}` is not in the registry {}; find packages with `dovy search`, or add a repository: `dovy add github.com/owner/{package}`",
            index.url
        ));
    }
    let req = match req {
        Some(r) => {
            let parsed = dovy_pkg::version::Req::parse(&r)?;
            if !versions.iter().any(|e| !e.yanked && parsed.matches(&e.version)) {
                return Err(format!(
                    "no published version of `{package}` matches {r} (the newest is {})",
                    versions[0].version
                ));
            }
            r
        }
        None => {
            let newest = versions.iter().find(|e| !e.yanked && !e.version.is_pre()).ok_or_else(|| {
                format!("`{package}` has only yanked or pre-release versions; ask for one with `{package}@<version>`")
            })?;
            format!("{}.{}", newest.version.major, newest.version.minor)
        }
    };
    let key = args.name.clone().unwrap_or_else(|| package.to_string());
    if args.registry.is_none() && key == package && args.features.is_empty() && !args.optional {
        return Ok((key, toml_edit::value(req)));
    }
    let mut t = toml_edit::InlineTable::new();
    t.insert("version", req.as_str().into());
    if let Some(r) = &args.registry {
        t.insert("registry", r.as_str().into());
    }
    if key != package {
        t.insert("package", package.into());
    }
    if !args.features.is_empty() {
        let mut a = toml_edit::Array::new();
        for f in &args.features {
            a.push(f.as_str());
        }
        t.insert("features", a.into());
    }
    if args.optional {
        t.insert("optional", true.into());
    }
    Ok((key, toml_edit::value(t)))
}

/// `dovy add --go`: the module of the package named, at the version asked
/// for or its newest, written into `[go-dependencies]`; the bridge's
/// checksums are recorded by the next build.
fn add_go(args: &AddArgs, offline: bool) -> Result<(), String> {
    let root = root()?;
    let mut doc = read_doc(&root)?;
    let (key, value, shown) = if let Some(p) = &args.path {
        let dir = root.join(p);
        let text = std::fs::read_to_string(dir.join("go.mod"))
            .map_err(|_| format!("{p} has no go.mod; create one there with `go mod init <module path>`"))?;
        let module = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("module ").map(|m| m.trim().trim_matches('"').to_string()))
            .ok_or_else(|| format!("{p}/go.mod names no module"))?;
        let mut t = toml_edit::InlineTable::new();
        t.insert("path", p.as_str().into());
        (module, toml_edit::value(t), p.clone())
    } else {
        let spec = args
            .repo
            .as_deref()
            .ok_or("name a Go package, such as `dovy add --go github.com/google/uuid`, or give --path")?;
        let (path, version) = match spec.split_once('@') {
            Some((p, v)) => (p, Some(v)),
            None => (spec, None),
        };
        if !path.split('/').next().unwrap_or("").contains('.') {
            return Err(format!(
                "\"{path}\" is in Go's standard library, which needs no dependency: `import go \"{path}\"`"
            ));
        }
        if offline && version.is_none() {
            return Err("finding the newest version needs the network; give one, like `@v1.6.0`".into());
        }
        let (module, version) = go_module_of(path, version.unwrap_or("latest"))?;
        (module, toml_edit::value(version.clone()), version)
    };
    let table = doc
        .entry("go-dependencies")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or("[go-dependencies] in dovy.toml is not a table")?;
    if table.contains_key(&key) {
        return Err(format!("`{key}` is already a Go dependency; remove it first with `dovy remove --go {key}`"));
    }
    table.insert(&key, value);
    write_doc(&root, &doc)?;
    eprintln!("Added go {key} {shown}");
    eprintln!(
        "  use  import go \"{}\"",
        args.repo.as_deref().map_or(key.as_str(), |r| r.split('@').next().unwrap_or(r))
    );
    Ok(())
}

/// The module that holds the Go package `path`, and its version for the
/// query `version` (`latest`, `v1.6.0`, `v1.6`), as `go list -m` resolves
/// them: the longest prefix of the path that is a module.
fn go_module_of(path: &str, version: &str) -> Result<(String, String), String> {
    let go = crate::gobridge::go_command()?;
    let tmp = std::env::temp_dir().join(format!("dovy-go-add-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let mut candidate = path.to_string();
    let mut last_err = String::new();
    loop {
        let out = std::process::Command::new(&go)
            .args(["list", "-m", "-f", "{{.Path}} {{.Version}}", &format!("{candidate}@{version}")])
            .current_dir(&tmp)
            .env("GO111MODULE", "on")
            .env("GOFLAGS", "-mod=mod")
            .output()
            .map_err(|e| format!("cannot run go: {e}"))?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut parts = text.split_whitespace();
            let _ = std::fs::remove_dir_all(&tmp);
            return match (parts.next(), parts.next()) {
                (Some(m), Some(v)) => Ok((m.to_string(), v.to_string())),
                _ => Err(format!("go list gave no version for {candidate}")),
            };
        }
        if last_err.is_empty() {
            last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        }
        match candidate.rfind('/') {
            Some(at) if candidate[..at].contains('/') => candidate.truncate(at),
            _ => break,
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Err(format!("no Go module holds \"{path}\" at {version}: {last_err}"))
}

/// `dovy remove --go <module>`.
pub fn remove_go(name: &str) -> Result<(), String> {
    let root = root()?;
    let mut doc = read_doc(&root)?;
    let found = doc.get_mut("go-dependencies").and_then(|t| t.as_table_mut()).is_some_and(|t| t.remove(name).is_some());
    if !found {
        return Err(format!("`{name}` is not a Go dependency"));
    }
    write_doc(&root, &doc)?;
    eprintln!("Removed go {name}");
    Ok(())
}

/// `dovy add --java`.
fn add_java(args: &AddArgs) -> Result<(), String> {
    let root = root()?;
    let spec = args.repo.as_deref().map(|r| r.strip_prefix("java:").unwrap_or(r));
    let (key, value) = crate::javaimport::entry(&root, spec, args.path.as_deref())?;
    let key = args.name.clone().unwrap_or(key);
    let before = read_doc(&root)?;
    let mut doc = before.clone();
    let table = doc
        .entry("java-dependencies")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or("[java-dependencies] in dovy.toml is not a table")?;
    if table.contains_key(&key) {
        return Err(format!("`{key}` is already a Java dependency; remove it first with `dovy remove --java {key}`"));
    }
    let shown = value.as_str().map_or_else(|| args.path.clone().unwrap_or_default(), str::to_string);
    table.insert(&key, value);
    write_doc(&root, &doc)?;
    let answer = crate::javaimport::install(&root, None).inspect_err(|_| {
        let _ = write_doc(&root, &before);
    })?;
    eprintln!("Added java {key} {shown}");
    let named = shown.rsplit_once(':').map_or(shown.as_str(), |(n, _)| n);
    for p in crate::javaimport::main_packages(&answer, named) {
        eprintln!("  use  import java \"{p}\"");
    }
    Ok(())
}

/// `dovy remove --java <name>`.
pub fn remove_java(name: &str) -> Result<(), String> {
    let root = root()?;
    let mut doc = read_doc(&root)?;
    let found =
        doc.get_mut("java-dependencies").and_then(|t| t.as_table_mut()).is_some_and(|t| t.remove(name).is_some());
    if !found {
        return Err(format!("`{name}` is not a Java dependency"));
    }
    write_doc(&root, &doc)?;
    crate::javaimport::install(&root, None)?;
    eprintln!("Removed java {name}");
    Ok(())
}

/// `[js-dependencies]` resolved and locked, outside a build.
fn js_resolved(root: &Path, update: Option<&[String]>) -> Result<(), String> {
    crate::jsimport::install(root, update).map(|_| ())
}

/// `dovy remove --js <name>`.
pub fn remove_js(name: &str) -> Result<(), String> {
    let root = root()?;
    let mut doc = read_doc(&root)?;
    let found = doc.get_mut("js-dependencies").and_then(|t| t.as_table_mut()).is_some_and(|t| t.remove(name).is_some());
    if !found {
        return Err(format!("`{name}` is not a JavaScript dependency"));
    }
    write_doc(&root, &doc)?;
    js_resolved(&root, None)?;
    eprintln!("Removed js {name}");
    Ok(())
}

/// `dovy remove --rust <crate>`.
pub fn remove_rust(name: &str) -> Result<(), String> {
    eprintln!("{}", crate::rustbridge::remove_rust(&root()?, name)?);
    Ok(())
}

/// `dovy remove --c <name>`.
pub fn remove_c(name: &str) -> Result<(), String> {
    eprintln!("{}", crate::cadd::remove(&root()?, name)?);
    Ok(())
}

/// `dovy remove --python <name>`.
pub fn remove_python(name: &str, offline: bool) -> Result<(), String> {
    eprintln!("{}", crate::python::remove(&root()?, name, offline)?);
    Ok(())
}

/// `dovy python [arguments]`: its exit status.
pub fn python(args: &[String], offline: bool) -> Result<i32, String> {
    crate::python::run(&root()?, args, offline)
}

/// `dovy remove <name>`.
pub fn remove(name: &str, offline: bool) -> Result<(), String> {
    let root = root()?;
    let mut doc = read_doc(&root)?;
    let mut found = false;
    for section in ["dependencies", "dev-dependencies"] {
        if let Some(t) = doc.get_mut(section).and_then(|t| t.as_table_mut())
            && t.remove(name).is_some()
        {
            found = true;
        }
    }
    if !found {
        return Err(format!("`{name}` is not a dependency"));
    }
    write_doc(&root, &doc)?;
    project::graph(&root, &DepOptions { offline, ..Default::default() })?;
    eprintln!("Removed {name}");
    Ok(())
}

/// `dovy update [names]`.
pub fn update(names: &[String], offline: bool) -> Result<(), String> {
    let root = root()?;
    let text = crate::lockfile::read(&root);
    let before = text.as_deref().map(dovy_pkg::lock::parse).transpose()?;
    let foreign_before = text.as_deref().map(dovy_pkg::lock::parse_foreign).transpose()?.unwrap_or_default();
    let opts = DepOptions { offline, update: Some(names.to_vec()), dev: false, profile: false };
    let g = project::graph(&root, &opts)?;
    // The C libraries `dovy` builds move too.
    project::c_libraries(&root, &g, crate::targets::host_triple(), &opts)?;
    crate::python::environment(&root, &g, crate::targets::host_triple(), &opts)?;
    js_resolved(&root, Some(names))?;
    crate::javaimport::install(&root, Some(names))?;
    let after = crate::lockfile::read(&root).unwrap_or_default();
    for f in dovy_pkg::lock::parse_foreign(&after)? {
        let label = |x: &dovy_pkg::lock::Foreign| {
            x.tag.clone().or(x.commit.as_ref().map(|c| c[..12.min(c.len())].to_string())).unwrap_or_default()
        };
        match foreign_before
            .iter()
            .find(|o| o.name == f.name && (o.source == f.source || f.kind == "npm" && o.kind == "npm"))
        {
            Some(o) if f.kind == "python" && o.version != f.version => eprintln!(
                "Updated Python package {} {} -> {}",
                f.name,
                o.version.as_deref().unwrap_or(""),
                f.version.as_deref().unwrap_or("")
            ),
            None if f.kind == "python" => {
                eprintln!("Added Python package {} {}", f.name, f.version.as_deref().unwrap_or(""))
            }
            _ if f.kind == "python" => {}
            Some(o) if f.kind == "interpreter" && o.version != f.version => eprintln!(
                "Updated the Python interpreter {} -> {}",
                o.version.as_deref().unwrap_or(""),
                f.version.as_deref().unwrap_or("")
            ),
            None if f.kind == "interpreter" => {
                eprintln!("Added the Python interpreter {}", f.version.as_deref().unwrap_or(""))
            }
            _ if f.kind == "interpreter" => {}
            Some(o) if f.kind == "npm" && o.version != f.version => eprintln!(
                "Updated JavaScript package {} {} -> {}",
                f.name,
                o.version.as_deref().unwrap_or(""),
                f.version.as_deref().unwrap_or("")
            ),
            None if f.kind == "npm" => {
                eprintln!("Added JavaScript package {} {}", f.name, f.version.as_deref().unwrap_or(""))
            }
            _ if f.kind == "npm" => {}
            Some(o) if f.kind == "maven" && o.version != f.version => eprintln!(
                "Updated Java package {} {} -> {}",
                f.name,
                o.version.as_deref().unwrap_or(""),
                f.version.as_deref().unwrap_or("")
            ),
            None if f.kind == "maven" => {
                eprintln!("Added Java package {} {}", f.name, f.version.as_deref().unwrap_or(""))
            }
            _ if f.kind == "maven" => {}
            Some(o) if o.commit != f.commit => eprintln!("Updated C library {} {} -> {}", f.name, label(o), label(&f)),
            None => eprintln!("Added C library {} {}", f.name, label(&f)),
            _ => {}
        }
    }
    for p in &g.packages[1..] {
        let Some(l) = &p.locked else { continue };
        let old = before.as_ref().and_then(|b| b.iter().find(|x| x.source == l.source && x.name == l.name));
        let now = l.version.clone().or(l.commit.clone()).unwrap_or_default();
        match old {
            Some(o) if o.commit != l.commit => {
                eprintln!("Updated {} {} -> {now}", p.name, o.version.clone().or(o.commit.clone()).unwrap_or_default())
            }
            None => eprintln!("Added {} {now}", p.name),
            _ => {}
        }
    }
    Ok(())
}

fn label(g: &Graph, i: usize) -> String {
    let p = &g.packages[i];
    match &p.locked {
        None => p.manifest.name.clone(),
        Some(l) => {
            let what = if let Some(v) = &l.version {
                format!("v{v}")
            } else if let Some(b) = &l.branch {
                format!("branch {b}")
            } else if let Some(c) = &l.commit {
                format!("commit {}", &c[..12.min(c.len())])
            } else {
                String::new()
            };
            let source = l.source.strip_prefix("git+").or(l.source.strip_prefix("path+")).unwrap_or(&l.source);
            format!("{} {what} ({source})", p.name).replace("  ", " ")
        }
    }
}

/// `dovy tree`.
pub fn tree(json: bool, offline: bool) -> Result<(), String> {
    let g = project::graph(&root()?, &DepOptions { offline, ..Default::default() })?;
    let (asked, no_default) = dovy_hir::facts::asked();
    // The graph is shown whatever the features: one that cannot be
    // enabled is told, and every package then counts as used.
    let built = dovy_pkg::features::of_graph(&g, &asked, no_default).unwrap_or_else(|e| {
        eprintln!("warning: {e}");
        let count = g.packages.len();
        Built { features: vec![Vec::new(); count], used: vec![true; count], off: vec![Vec::new(); count] }
    });
    if json {
        let packages: Vec<serde_json::Value> = g
            .packages
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, p)| {
                serde_json::json!({
                    "name": p.name,
                    "version": p.locked.as_ref().and_then(|l| l.version.clone()),
                    "root": p.root.to_string_lossy(),
                    "used": built.used[i],
                })
            })
            .collect();
        println!("{}", serde_json::Value::Array(packages));
        return Ok(());
    }
    // An optional dependency (12.7) says so, and whether the features
    // asked leave it out.
    fn walk(g: &Graph, built: &Built, i: usize, prefix: &str, seen: &mut Vec<usize>, out: &mut String) {
        let package = &g.packages[i];
        for (n, (key, d)) in package.deps.iter().enumerate() {
            let last = n + 1 == package.deps.len();
            let again = seen.contains(d);
            let optional = package.manifest.dependencies.iter().any(|dep| dep.optional && dep.key == *key);
            out.push_str(&format!(
                "{prefix}{}{}{}{}\n",
                if last { "└── " } else { "├── " },
                label(g, *d),
                match optional {
                    false => "",
                    true if built.used[i] && !built.off[i].contains(key) => " (optional)",
                    true => " (optional, left out)",
                },
                if again { " (*)" } else { "" }
            ));
            if !again {
                seen.push(*d);
                let next = format!("{prefix}{}", if last { "    " } else { "│   " });
                walk(g, built, *d, &next, seen, out);
            }
        }
    }
    let mut out = format!("{}\n", label(&g, 0));
    walk(&g, &built, 0, "", &mut vec![0], &mut out);
    print!("{out}");
    Ok(())
}

/// `dovy tree --native` (15.10): each Python package the project declares
/// or imports natively, the library of Dovy's own that replaces it, and
/// the names the sources take from each.
pub fn tree_native(offline: bool) -> Result<(), String> {
    use dovy_hir::native;
    use std::collections::BTreeSet;
    struct Row {
        package: String,
        /// The library and its facade.
        own: Option<(String, String)>,
        kept: bool,
        native: BTreeSet<String>,
        python: BTreeSet<String>,
        missing: BTreeSet<String>,
    }
    let row = |package: &str, own: Option<native::Native>, kept| Row {
        package: package.to_string(),
        own: own.map(|n| (n.library.to_string(), n.facade.to_string())),
        kept,
        native: BTreeSet::new(),
        python: BTreeSet::new(),
        missing: BTreeSet::new(),
    };
    let g = project::graph(&root()?, &DepOptions { offline, ..Default::default() })?;
    crate::python::replaced(&g)?;
    let mut rows: Vec<Row> = Vec::new();
    for (i, p) in g.packages.iter().enumerate() {
        let choices = crate::python::native_choices(&g, i);
        let deps: Vec<(String, String)> =
            p.deps.iter().map(|(k, d)| (k.clone(), g.packages[*d].name.clone())).collect();
        for d in &p.manifest.python_dependencies {
            let name = dovy_pkg::manifest::py_name(&d.name);
            if !rows.iter().any(|r| r.package == name) {
                let own = native::of_package(&name, &choices);
                rows.push(row(&name, own, own.is_some_and(|n| native::kept(&choices, &n))));
            }
        }
        for f in project::sources_in(&p.root.join("src"), &p.name, i == 0)? {
            for m in native::imports(&f.text) {
                let Some(n) = native::of_module(m.target, &choices) else { continue };
                let kept = native::kept(&choices, &n);
                let at = rows.iter().position(|r| r.package == n.package).unwrap_or_else(|| {
                    rows.push(row(n.package, Some(n), kept));
                    rows.len() - 1
                });
                let theirs = match p.deps.iter().find(|(k, _)| n.provided && k == n.library) {
                    Some((_, d)) => project::sources_in(&g.packages[*d].root.join("src"), &g.packages[*d].name, false)?,
                    None => Vec::new(),
                };
                let gaps = native::gaps(&f.text, &m, &crate::stdlib::facade_names(&n, &theirs, &deps));
                for name in native::used(&f.text, m.bind) {
                    let shown = if name.is_empty() { m.target } else { name }.to_string();
                    let r = &mut rows[at];
                    if kept || (gaps.contains(&name) && !native::only(&choices, &n)) {
                        r.python.insert(shown);
                    } else if gaps.contains(&name) {
                        r.missing.insert(shown);
                    } else {
                        r.native.insert(shown);
                    }
                }
            }
        }
    }
    if rows.is_empty() {
        println!("no Python packages");
    }
    for r in &rows {
        match &r.own {
            None => println!("{}: no library of Dovy's own", r.package),
            Some((library, _)) if r.kept => println!("{}: kept in Python; `{library}` would replace it", r.package),
            Some((library, facade)) => println!("{}: `{library}`, as {facade}", r.package),
        }
        for (what, names) in [("native ", &r.native), ("python ", &r.python), ("missing", &r.missing)] {
            if !names.is_empty() {
                println!("    {what}  {}", names.iter().cloned().collect::<Vec<_>>().join(", "));
            }
        }
    }
    Ok(())
}

/// `dovy why <name>`: every path from the root to the package.
pub fn why(name: &str, offline: bool) -> Result<(), String> {
    let g = project::graph(&root()?, &DepOptions { offline, ..Default::default() })?;
    let target = g
        .packages
        .iter()
        .position(|p| p.name == name)
        .ok_or_else(|| format!("`{name}` is not in the dependency graph"))?;
    let mut paths = Vec::new();
    fn search(g: &Graph, i: usize, target: usize, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if i == target {
            out.push(path.clone());
            return;
        }
        for (_, d) in &g.packages[i].deps {
            if !path.contains(d) {
                path.push(*d);
                search(g, *d, target, path, out);
                path.pop();
            }
        }
    }
    search(&g, 0, target, &mut vec![0], &mut paths);
    for p in paths {
        let names: Vec<String> = p
            .iter()
            .map(|i| if *i == 0 { g.packages[0].manifest.name.clone() } else { g.packages[*i].name.clone() })
            .collect();
        println!("{}", names.join(" -> "));
    }
    Ok(())
}

/// `dovy fetch`: everything in the lock file, into the cache.
pub fn fetch(targets: &[String], offline: bool) -> Result<(), String> {
    let root = root()?;
    let opts = DepOptions { offline, dev: true, ..Default::default() };
    let g = project::graph(&root, &opts)?;
    eprintln!("Fetched {} package{}", g.packages.len() - 1, if g.packages.len() == 2 { "" } else { "s" });
    let host = vec![crate::targets::host_name().to_string()];
    for t in if targets.is_empty() { &host } else { targets } {
        if !crate::targets::TARGETS.iter().any(|(n, _)| n == t) {
            return Err(format!("`{t}` is not a target; `dovy targets` lists them"));
        }
        if crate::python::environment_for(&root, &g, &opts, t)?.is_some() {
            eprintln!("Installed the Python packages for {t}");
        }
    }
    Ok(())
}

/// `dovy vendor`: every dependency's source into `vendor/`.
pub fn vendor(offline: bool) -> Result<(), String> {
    let root = root()?;
    let g = project::graph(&root, &DepOptions { offline, dev: true, ..Default::default() })?;
    let dirs = dovy_pkg::resolve::vendor(&g, &root)?;
    eprintln!("Vendored {} package{} into vendor/", dirs.len(), if dirs.len() == 1 { "" } else { "s" });
    // Go modules (chapter 15.11): the build writes the bridge, whose
    // modules `go mod vendor` copies, without the old copy.
    if crate::gobridge::has_go_modules(&root)? {
        let _ = std::fs::remove_dir_all(root.join("vendor").join("go"));
        let triple = crate::targets::host_triple();
        let unit = project::load(
            Some(&root),
            triple,
            Path::new(""),
            &DepOptions { offline, dev: false, ..Default::default() },
        )?;
        if let Some(said) = crate::gobridge::vendor(&unit)? {
            eprintln!("{said}");
        }
    }
    Ok(())
}

/// `dovy outdated`: for each versioned dependency, the locked version, the
/// newest its requirements allow, and the newest of all.
pub fn outdated() -> Result<(), String> {
    let root = root()?;
    let g = project::graph(&root, &DepOptions::default())?;
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    println!("{:<16} {:<10} {:<10} {:<10}", "name", "locked", "allowed", "newest");
    for p in &g.packages[1..] {
        let Some(l) = &p.locked else { continue };
        let Some(url) = l.source.strip_prefix("git+") else { continue };
        let Some(current) = l.version.as_deref() else { continue };
        let tags: Vec<Version> = dovy_pkg::git::list_refs(url, &cache)?
            .iter()
            .filter_map(|r| Version::from_tag(r.name.strip_prefix("refs/tags/")?, &l.dir))
            .filter(|v| !v.is_pre())
            .collect();
        // The requirement of the package that required it first.
        let req = g.packages.iter().flat_map(|q| q.manifest.dependencies.iter()).find_map(|d| match &d.source {
            Source::Git(gd) if gd.url == url => match &gd.select {
                Select::Version(r) => Some(r.clone()),
                _ => None,
            },
            Source::Registry(r) if d.key == p.name => Some(r.req.clone()),
            _ => None,
        });
        let allowed = tags.iter().filter(|v| req.as_ref().is_none_or(|r| r.matches(v))).max();
        let newest = tags.iter().max();
        let show = |v: Option<&Version>| v.map_or("-".to_string(), |v| v.to_string());
        println!("{:<16} {:<10} {:<10} {:<10}", p.name, current, show(allowed), show(newest));
    }
    Ok(())
}

/// `dovy cache clean`.
pub fn cache_clean() -> Result<(), String> {
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    if cache.exists() {
        make_writable(&cache);
        std::fs::remove_dir_all(&cache).map_err(|e| format!("cannot empty {}: {e}", cache.display()))?;
    }
    eprintln!("Emptied {}", cache.display());
    Ok(())
}

/// The cache's files are read-only; they must be writable to be removed
/// on Windows.
fn make_writable(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            make_writable(&p);
        } else if let Ok(m) = std::fs::metadata(&p) {
            let mut perm = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(&p, perm);
        }
    }
}
