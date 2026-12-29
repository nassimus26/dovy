// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Finding what to build: a project described by `dovy.toml`, or a single
//! `.dovy` file (chapter 12).

use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct File {
    /// The path shown in diagnostics, relative to where `dovy` runs when
    /// possible.
    pub display: String,
    /// The absolute path, for debug information.
    pub path: PathBuf,
    pub text: String,
    /// Its package: the dotted path of its directory under `src/`, `""`
    /// for `src/` itself (chapter 12.1).
    pub package: String,
    /// Written by `dovy`, like the bindings of `import c`: its warnings are
    /// not shown.
    pub generated: bool,
    /// A file outside any project, which may be a script (chapter 18.7):
    /// without `fun main`, its statements at the top are the program.
    pub script: bool,
}

#[derive(Clone)]
pub struct Unit {
    /// Whether the test runner records tests, with the `perf` package
    /// (19.14), which no file has to import for that.
    pub recorded: bool,
    /// The package name, used for symbols and the executable's name.
    pub name: String,
    /// The files of the root package, `src/*.dovy`.
    pub files: Vec<File>,
    /// Where build output goes.
    pub out_dir: PathBuf,
    /// The executable's path.
    pub executable: PathBuf,
    /// The project of each file, in `scopes`: the root project, then each
    /// dependency (chapter 12.4).
    pub file_scope: Vec<usize>,
    pub scopes: Vec<dovy_hir::ProjectScope>,
    /// The project's directory; none for a single file.
    pub root: Option<PathBuf>,
    /// The C libraries of `[c-dependencies]`.
    pub c_libs: crate::cimport::CLibs,
    /// A C library, `[lib] type = "c"` (chapter 15.2): built from
    /// `src/lib.dovy`, with no `fun main`.
    pub library: bool,
    /// A Python extension module, `[lib] type = "python"` (chapter 15.3):
    /// a library whose `@Export`s Python imports; its C code.
    pub python_module: Option<crate::python::Extension>,
    /// A Java library, `[lib] type = "java"` (chapter 15.5): its Java
    /// sources and Maven coordinates.
    pub java_lib: Option<crate::java::JavaLib>,
    /// The modules `import js` names (chapter 23.5).
    pub js: crate::jsimport::Modules,
    /// The Java libraries it runs with (15.5).
    pub java: crate::javaimport::Java,
    /// What makes the program a component (chapter 23.5).
    pub wit: crate::witimport::Component,
    /// The interpreter `[python] version` pins for the target (12.11).
    pub python_home: Option<crate::python::Pinned>,
    /// `[profile.dev] deps = "release"`: dev builds compile dependencies
    /// and the standard library with LLVM (chapter 21.8).
    pub release_deps: bool,
    /// `[target.NAME] runner` of the manifest (19.12).
    pub runners: Vec<(String, Vec<String>)>,
    /// `[test.recursive-comparison]` of the manifest (19.3).
    pub compared: String,
    /// `[test] timeout` and `grace` of the manifest, in nanoseconds (19.12).
    pub test_timeout: i64,
    /// `[bench]`.
    pub bench_forks: u32,
    pub bench_regress: Option<String>,
    pub test_grace: i64,
    /// `[target.NAME]` of the microcontroller built for (23.8).
    pub board: dovy_pkg::manifest::Board,
    /// `[profile.release] size-budget`, in bytes.
    pub size_budget: Option<u64>,
    /// `[build] embed-sbom`: the bill of materials inside the executable.
    pub embed_sbom: bool,
    /// The files of `migrations/`, in the order they apply: the schema
    /// repositories are checked against (chapter 24.6).
    pub migrations: Vec<(String, String)>,
    /// The `site-packages` of `[python-dependencies]` (chapter 12.11).
    pub python_env: Option<PathBuf>,
    /// The packages of the build, by scope: what the bill of materials
    /// lists (chapter 18.12).
    pub packages: Vec<crate::sbom::Package>,
    /// A package without `src/main.dovy`, which a build checks and does
    /// not link: a library of Dovy code for other projects (12.5).
    pub package_only: bool,
    /// The folder of scripts the file is of (31.7).
    pub script: Option<crate::script_folder::Folder>,
}

impl File {
    pub fn parse(&self) -> dovy_syntax::Parse {
        if self.script { dovy_syntax::parse_snippet(&self.text) } else { dovy_syntax::parse(&self.text) }
    }
}

impl Unit {
    /// Every file parsed, as [`File::parse`].
    pub fn parses(&self) -> Vec<dovy_syntax::Parse> {
        dovy_hir::parse_files(&self.files.iter().map(|f| (f.text.as_str(), f.script)).collect::<Vec<_>>())
    }

    /// The text of file `i` as the scans for imports read it: without
    /// what `@When` leaves out of every build with the features of the
    /// file's package (12.7).
    pub fn scan_text(&self, i: usize) -> std::borrow::Cow<'_, str> {
        let text = &self.files[i].text;
        // The first project's are the build's, a single file's too.
        let features = match self.file_scope.get(i).filter(|s| **s > 0).and_then(|s| self.scopes.get(*s)) {
            Some(scope) => scope.features.clone(),
            None => dovy_hir::facts::features(),
        };
        match dovy_hir::when::settled(text, &features) {
            Some(left) => std::borrow::Cow::Owned(left),
            None => std::borrow::Cow::Borrowed(text),
        }
    }

    /// File `i` parsed from [`Unit::scan_text`].
    pub fn scan_parse(&self, i: usize) -> dovy_syntax::Parse {
        let text = self.scan_text(i);
        if self.files[i].script { dovy_syntax::parse_snippet(&text) } else { dovy_syntax::parse(&text) }
    }
}

/// How dependencies are resolved for this command.
#[derive(Debug, Clone, Default)]
pub struct DepOptions {
    /// `--offline`: only the cache and `vendor/`.
    pub offline: bool,
    /// `dovy update [names]`.
    pub update: Option<Vec<String>>,
    /// Include `[dev-dependencies]`, for `dovy test`.
    pub dev: bool,
    /// `dovy test --profiles`: every test is recorded (19.14).
    pub profile: bool,
}

/// The project root above `path`: the nearest directory with `dovy.toml`
/// that describes a package, not only a workspace (12.6).
pub fn find_root(path: &Path) -> Result<PathBuf, String> {
    std::fs::metadata(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let start = absolute(path);
    Ok(start
        .ancestors()
        .find(|dir| dir.join("dovy.toml").is_file() && !dovy_pkg::workspace::is_virtual(dir))
        .ok_or_else(|| {
            if let Some(ws) = start.ancestors().find(|d| dovy_pkg::workspace::is_virtual(d)) {
                return format!(
                    "{} is in the workspace {}, outside its members; build them with `dovy build`, `--group <name>` or `-p <member>` (chapter 12.6)",
                    path.display(),
                    ws.display()
                );
            }
            format!(
                "no dovy.toml in {} or above it; create a project with `dovy new <name>`, or pass a .dovy file",
                path.display()
            )
        })?
        .to_path_buf())
}

/// `[package] dovy` (chapter 12.3): the project names the toolchain
/// versions it builds with, and this `dovy` must be one of them.
pub fn check_toolchain(manifest: &dovy_pkg::manifest::Manifest) -> Result<(), String> {
    let Some(req) = &manifest.dovy else { return Ok(()) };
    let this = dovy_pkg::version::Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate's version parses");
    if req.matches(&this) {
        return Ok(());
    }
    Err(format!(
        "this project builds with dovy {req} (`[package] dovy` in dovy.toml), and this is dovy {}; \
         install one with `curl -fsSL https://dovy.cc/install.sh | sh -s -- --version VERSION`, \
         or let the editor's plugin download it",
        env!("CARGO_PKG_VERSION")
    ))
}

/// Read the manifest and resolve the dependency graph against the lock
/// file, writing the lock file when it changes. Warnings are printed.
pub fn graph(root: &Path, opts: &DepOptions) -> Result<dovy_pkg::resolve::Graph, String> {
    let text = std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    if dovy_pkg::workspace::is_virtual(root) {
        return Err(format!(
            "{} is a workspace without a package of its own; build its members with `dovy build`, `--group <name>` or `-p <member>` (chapter 12.6)",
            root.display()
        ));
    }
    let manifest = dovy_pkg::manifest::parse(&text, root)?;
    for d in manifest.dependencies.iter().chain(&manifest.dev_dependencies) {
        if root.join("src").join(&d.key).is_dir() {
            return Err(format!(
                "the dependency `{}` has the name of the package src/{}; rename the key in dovy.toml or the directory",
                d.key, d.key
            ));
        }
    }
    match crate::lockfile::workspace_of(root) {
        Some((ws, _)) => workspace_graph(root, &manifest, &ws, opts, false),
        None => graph_of(root, &manifest, &root.join("dovy.lock"), opts),
    }
}

/// The graph of `manifest`, whose paths start at `root`, resolved against
/// the pins `locked`, and the pins of the whole graph.
///
/// The lock pins the whole graph, for builds and for tests (12.4). A
/// build leaves the dev-dependencies out of what it compiles, and locks
/// them all the same: the graph is resolved with them for the lock, and
/// where that cannot be done (offline, say) their entries are kept as
/// they are. `dovy test` keeps the lock's other entries when `keep` says
/// so: a project's own lock file, not a workspace's, where they are the
/// other members'.
fn pinned_graph(
    root: &Path,
    manifest: &dovy_pkg::manifest::Manifest,
    locked: &[dovy_pkg::lock::Locked],
    opts: &DepOptions,
    keep: bool,
) -> Result<(dovy_pkg::resolve::Graph, Vec<dovy_pkg::lock::Locked>), String> {
    let ropts = dovy_pkg::resolve::Options {
        cache: dovy_pkg::resolve::dovy_home().join("cache"),
        offline: opts.offline,
        update: opts.update.clone(),
        dev: opts.dev,
    };
    let g = dovy_pkg::resolve::resolve(root, manifest, locked, &ropts)?;
    let mut lock = g.lock.clone();
    let whole = if !opts.dev && !manifest.dev_dependencies.is_empty() {
        let with_dev = dovy_pkg::resolve::Options { dev: true, ..ropts.clone() };
        dovy_pkg::resolve::resolve(root, manifest, locked, &with_dev).ok()
    } else {
        None
    };
    match whole {
        Some(w) => lock = w.lock,
        None if (opts.dev && keep) || (!opts.dev && !manifest.dev_dependencies.is_empty()) => {
            for l in locked {
                if !lock.iter().any(|x| x.source == l.source && x.version == l.version) {
                    lock.push(l.clone());
                }
            }
        }
        None => {}
    }
    Ok((g, lock))
}

/// The graph of `manifest`, whose paths start at `root`, resolved and
/// locked in the file at `lock_path`: a project's `dovy.lock`, or the
/// lock file beside a script that declares dependencies (18.7).
fn graph_of(
    root: &Path,
    manifest: &dovy_pkg::manifest::Manifest,
    lock_path: &Path,
    opts: &DepOptions,
) -> Result<dovy_pkg::resolve::Graph, String> {
    let lock_name = lock_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    check_toolchain(manifest)?;
    // Resolving dependencies may download into the cache every project
    // shares; a project without any shares nothing and waits for no one.
    let alone = manifest.dependencies.is_empty() && manifest.dev_dependencies.is_empty();
    let _cache = (!alone).then(crate::cachelock::hold);
    let old = std::fs::read_to_string(lock_path).ok();
    let locked = match &old {
        Some(t) => dovy_pkg::lock::parse(t)?,
        None => Vec::new(),
    };
    // The C libraries `dovy` builds are locked by `load`; kept as they are.
    let foreign = match &old {
        Some(t) => dovy_pkg::lock::parse_foreign(t)?,
        None => Vec::new(),
    };
    let (g, lock) = pinned_graph(root, manifest, &locked, opts, true)?;
    for w in &g.warnings {
        eprintln!("warning: {w}");
    }
    let new = dovy_pkg::lock::write_all(&lock, &foreign);
    let wanted = if opts.dev { !lock.is_empty() } else { !manifest.dependencies.is_empty() || old.is_some() };
    if wanted && old.as_deref() != Some(new.as_str()) {
        std::fs::write(lock_path, new).map_err(|e| format!("cannot write {lock_name}: {e}"))?;
    }
    Ok(g)
}

/// Before several members of a workspace are worked on at once: write
/// the workspace's lock file if it has none yet, so that this is done,
/// and said, once and before what the members print. A member that
/// cannot be resolved reports it when its turn comes.
pub fn settle_workspace(members: &[PathBuf], opts: &DepOptions) {
    let Some(first) = members.first() else { return };
    let Some((ws, _)) = crate::lockfile::workspace_of(first) else { return };
    if ws.join("dovy.lock").exists() {
        return;
    }
    let manifest = std::fs::read_to_string(first.join("dovy.toml"))
        .map_err(|e| e.to_string())
        .and_then(|text| dovy_pkg::manifest::parse(&text, first));
    if let Ok(manifest) = manifest {
        let _ = workspace_graph(first, &manifest, &ws, opts, true);
    }
}

/// `pins` of the project at `root`, with local paths written from `ws`.
fn from_workspace(pins: Vec<dovy_pkg::lock::Locked>, root: &Path, ws: &Path) -> Vec<dovy_pkg::lock::Locked> {
    let rebase = |mut l: dovy_pkg::lock::Locked| {
        if let Some(rel) = l.source.strip_prefix("path+") {
            l.source = format!("path+{}", dovy_pkg::resolve::relative_path(ws, &root.join(rel)));
        }
        l
    };
    pins.into_iter().map(rebase).collect()
}

/// The projects of the workspace at `ws`: its members, and its own
/// package when it has one.
fn workspace_projects(ws: &Path) -> Vec<PathBuf> {
    let mut all = dovy_pkg::workspace::find(ws).ok().flatten().and_then(|w| w.members().ok()).unwrap_or_default();
    if !dovy_pkg::workspace::is_virtual(ws) && !all.iter().any(|m| m == ws) {
        all.insert(0, ws.to_path_buf());
    }
    all
}

/// The graph of a member of the workspace at `ws`, locked in the
/// workspace's one `dovy.lock` (12.6).
///
/// The file holds the pins of every member's graph, so the members agree
/// on the version of what they share. A member is resolved against it;
/// when that changes nothing and no manifest of the workspace is newer
/// than the file, the file is current. Otherwise every member is resolved
/// and the file rewritten with what they need and nothing else. A member
/// that cannot be resolved now (offline, say) keeps the entries there.
fn workspace_graph(
    root: &Path,
    manifest: &dovy_pkg::manifest::Manifest,
    ws: &Path,
    opts: &DepOptions,
    quiet: bool,
) -> Result<dovy_pkg::resolve::Graph, String> {
    use dovy_pkg::lock::Locked;
    check_toolchain(manifest)?;
    let lock_path = ws.join("dovy.lock");
    let projects = workspace_projects(ws);
    // Whether a manifest of the workspace is newer than the lock file.
    let edited = || {
        let written = std::fs::metadata(&lock_path).and_then(|m| m.modified()).ok();
        projects.iter().chain([&ws.to_path_buf()]).any(|p| {
            let at = std::fs::metadata(p.join("dovy.toml")).and_then(|m| m.modified()).ok();
            written.is_none_or(|w| at.is_some_and(|at| at > w))
        })
    };
    // Members built at once read and write the same file, and resolving
    // may download into the cache every project shares. A member without
    // dependencies, in a workspace whose lock file is current, shares
    // nothing and waits for no one.
    let alone = manifest.dependencies.is_empty() && manifest.dev_dependencies.is_empty();
    let _cache = (!alone || edited()).then(crate::cachelock::hold);
    let old = std::fs::read_to_string(&lock_path).ok();
    let (locked, foreign) = match &old {
        Some(t) => (dovy_pkg::lock::parse(t)?, dovy_pkg::lock::parse_foreign(t)?),
        None => (Vec::new(), Vec::new()),
    };
    // Local paths are records: the resolver reads the pins of what is
    // fetched. Before the workspace has a lock file, a member's own
    // `dovy.lock` of earlier versions of `dovy` gives its pins.
    let fetched =
        |pins: &[Locked]| -> Vec<Locked> { pins.iter().filter(|l| !l.source.starts_with("path+")).cloned().collect() };
    let own = |project: &Path| -> Vec<Locked> {
        if old.is_some() || project == ws {
            return Vec::new();
        }
        let text = std::fs::read_to_string(project.join("dovy.lock")).unwrap_or_default();
        fetched(&dovy_pkg::lock::parse(&text).unwrap_or_default())
    };
    // What was pinned before, by the file or by any member's own: a
    // member is resolved against all of it, so that the result is the
    // same whichever member is built first.
    let mut pinned = fetched(&locked);
    for project in &projects {
        pinned.extend(own(project));
    }
    let (g, mine) = pinned_graph(root, manifest, &pinned, opts, false)?;
    for w in g.warnings.iter().filter(|_| !quiet) {
        eprintln!("warning: {w}");
    }
    let mine = from_workspace(mine, root, ws);
    if !edited() && opts.update.is_none() && mine.iter().all(|m| locked.contains(m)) {
        return Ok(g);
    }
    // Every other member, resolved against the pins `first` before the
    // file's, so that what the members share moves together: their pins,
    // and whether every one could be resolved.
    let others = |first: &[Locked]| -> (Vec<Locked>, bool) {
        let mut pins = Vec::new();
        let mut whole = true;
        for project in projects.iter().filter(|p| p.as_path() != root) {
            let theirs = std::fs::read_to_string(project.join("dovy.toml"))
                .map_err(|e| e.to_string())
                .and_then(|text| dovy_pkg::manifest::parse(&text, project))
                .and_then(|m| {
                    let mut preferred = first.to_vec();
                    preferred.extend(pinned.iter().cloned());
                    let how = DepOptions { update: None, dev: true, offline: opts.offline, profile: false };
                    pinned_graph(project, &m, &preferred, &how, false)
                });
            match theirs {
                Ok((_, theirs)) => pins.extend(from_workspace(theirs, project, ws)),
                Err(_) => whole = false,
            }
        }
        (pins, whole)
    };
    let (theirs, whole) = others(&fetched(&mine));
    let mut g = g;
    let mut all = mine;
    all.extend(theirs);
    // Where members came to different versions of one package, as when
    // they are first resolved each alone, one version that every one of
    // them accepts is taken by all: a version pinned before rather than a
    // new one, and the newest of those. Requirements that no single
    // version meets keep a version each.
    let versions = |pins: &[Locked], id: &str| -> Vec<Locked> {
        let mut found: Vec<Locked> = pins.iter().filter(|l| l.id().is_some_and(|(i, _)| i == id)).cloned().collect();
        found.sort_by(|a, b| {
            let parsed = |l: &Locked| l.version.as_deref().and_then(dovy_pkg::version::Version::parse);
            let before = |l: &Locked| {
                pinned.iter().any(|p| (&p.source, &p.version, &p.commit) == (&l.source, &l.version, &l.commit))
            };
            before(b).cmp(&before(a)).then_with(|| parsed(b).cmp(&parsed(a))).then_with(|| b.commit.cmp(&a.commit))
        });
        found.dedup_by(|a, b| (&a.version, &a.commit) == (&b.version, &b.commit));
        found
    };
    let mut ids: Vec<String> = all.iter().filter_map(|l| l.id().map(|(i, _)| i)).collect();
    ids.sort();
    ids.dedup();
    for id in &ids {
        let found = versions(&all, id);
        if found.len() < 2 {
            continue;
        }
        for candidate in found.into_iter().take(4) {
            let mut first = vec![candidate];
            first.extend(fetched(&all).into_iter().filter(|l| l.id().is_none_or(|(i, _)| &i != id)));
            let how = DepOptions { update: None, ..opts.clone() };
            let Ok((again, mine)) = pinned_graph(root, manifest, &first, &how, false) else { continue };
            let (theirs, every) = others(&first);
            let mut tried = from_workspace(mine, root, ws);
            tried.extend(theirs);
            if every && versions(&tried, id).len() == 1 {
                (g, all) = (again, tried);
                break;
            }
        }
    }
    if !whole {
        all.extend(locked.iter().cloned());
    }
    all.sort_by(|a, b| (&a.name, &a.source, &a.version).cmp(&(&b.name, &b.source, &b.version)));
    all.dedup();
    let new = dovy_pkg::lock::write_all(&all, &foreign);
    if old.as_deref() == Some(new.as_str()) {
        // Current after all: newer than the manifests from now on.
        if let Ok(f) = std::fs::File::options().append(true).open(&lock_path) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
    } else if !all.is_empty() || old.is_some() {
        crate::lockfile::replace(&lock_path, &new)?;
        let left: Vec<String> = projects
            .iter()
            .filter(|p| old.is_none() && p.as_path() != ws && p.join("dovy.lock").is_file())
            .map(|p| dovy_pkg::resolve::relative_path(ws, &p.join("dovy.lock")))
            .collect();
        if !left.is_empty() {
            eprintln!(
                "note: the workspace now keeps one lock file, {}; its members' own are no longer read and can be removed: {}",
                lock_path.display(),
                left.join(", ")
            );
        }
    }
    Ok(g)
}

pub fn exe_name(name: &str, triple: &str) -> String {
    if triple.contains("windows") {
        format!("{name}.exe")
    } else if triple.starts_with("wasm32") {
        format!("{name}.wasm")
    } else {
        name.to_string()
    }
}

/// A path relative to the working directory is shown with `/` on every
/// system, so that `dovy`'s output (diagnostics, test and coverage
/// reports) reads the same on Windows as the documentation shows it; an
/// absolute path keeps the system's form.
pub(crate) fn display(path: &Path) -> String {
    let plain = |p: &Path| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"));
    let cwd = std::env::current_dir().ok();
    // The working directory may be written with Windows' short names
    // (`RUNNER~1`), and the project's root with the long ones.
    let long = || Some(plain(&cwd.as_ref()?.canonicalize().ok()?));
    let within = cwd.as_deref().and_then(|c| path.strip_prefix(c).ok()).map(Path::to_path_buf);
    let within = within.or_else(|| {
        if cfg!(windows) && path.is_absolute() {
            Some(plain(path).strip_prefix(long()?).ok()?.to_path_buf())
        } else {
            None
        }
    });
    match within {
        Some(rel) if rel.is_relative() => {
            rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
        }
        _ if path.is_relative() => {
            path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
        }
        // Without the `\\?\` of Windows' verbatim paths.
        _ => path.display().to_string().trim_start_matches(r"\\?\").to_string(),
    }
}

/// The absolute path, with `.` and `..` removed but symbolic links kept,
/// so it matches the path editors and debuggers were given (on macOS,
/// `/var/...` rather than `/private/var/...`).
pub fn absolute(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// The folder of a build for another target than the host: the target's
/// name.
fn cross_dir(triple: &str) -> Option<&str> {
    (triple != crate::targets::host_triple()).then(|| crate::targets::name_of(triple))
}

/// Find the project or file to build. `path` may be a `.dovy` file, a
/// directory inside a project, or nothing (the current directory).
pub fn load(path: Option<&Path>, triple: &str, single_file_out: &Path, deps: &DepOptions) -> Result<Unit, String> {
    let path = path.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    if path.extension().is_some_and(|e| e == "dovy") {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let stem = path.file_stem().unwrap().to_string_lossy();
        let name = package_name(&stem);
        // A build for another target goes into a folder named after it.
        let (exe_dir, out_dir) = match cross_dir(triple) {
            Some(t) => (single_file_out.join(t), single_file_out.join(".dovy-build").join(t)),
            None => (single_file_out.to_path_buf(), single_file_out.join(".dovy-build")),
        };
        let mut unit = Unit {
            executable: exe_dir.join(exe_name(&name, triple)),
            out_dir,
            name,
            files: vec![File {
                display: display(&path),
                path: absolute(&path),
                text,
                package: String::new(),
                generated: false,
                // Its statements at the top, if any, make it a script.
                script: true,
            }],
            file_scope: Vec::new(),
            scopes: Vec::new(),
            root: None,
            c_libs: Default::default(),
            library: false,
            release_deps: false,
            runners: Vec::new(),
            compared: String::new(),
            test_timeout: dovy_pkg::manifest::TEST_TIMEOUT,
            recorded: false,
            bench_forks: 0,
            bench_regress: None,
            test_grace: dovy_pkg::manifest::TEST_GRACE,
            board: Default::default(),
            size_budget: None,
            embed_sbom: false,
            migrations: Vec::new(),
            python_env: None,
            python_module: None,
            java_lib: None,
            js: Default::default(),
            java: Default::default(),
            wit: Default::default(),
            python_home: None,
            packages: Vec::new(),
            package_only: false,
            script: None,
        };
        crate::script_folder::add(&mut unit, &path)?;
        add_script_dependencies(&mut unit, &path, triple, deps)?;
        crate::cimport::add_bindings(&mut unit)?;
        crate::cppbridge::add_bindings(&mut unit)?;
        crate::gobridge::add_bindings(&mut unit)?;
        crate::jsimport::add_bindings(&mut unit)?;
        crate::javaimport::add_bindings(&mut unit)?;
        crate::witimport::add_bindings(&mut unit)?;
        crate::rustbridge::add_bindings(&mut unit)?;
        crate::openapi::add_bindings(&mut unit)?;
        crate::proto::add_bindings(&mut unit)?;
        crate::stdlib::add(&mut unit);
        crate::python::add_environment(&mut unit, None);
        return Ok(unit);
    }
    let root = find_root(&path)?;
    let graph = graph(&root, deps)?;
    dovy_hir::inject::set_default_profile(graph.packages[0].manifest.inject_profile.clone());
    dovy_hir::switches::set_switches(crate::config::switches(&root)?);
    let (asked, no_default) = dovy_hir::facts::asked();
    let Taken { whole, graph, features, off } = taken(graph, &asked, no_default)?;
    dovy_hir::facts::set_features(features[0].clone());
    let board = crate::board::of(&graph, triple)?;
    dovy_hir::facts::set_runtime(graph.packages[0].manifest.runtime.clone(), !deps.dev);
    dovy_codegen::set_recorder(graph.packages[0].manifest.recorder);
    let name = package_name(&graph.packages[0].manifest.name);

    let src = root.join("src");
    let library = match graph.packages[0].manifest.lib_type.as_deref() {
        None => false,
        Some("c") | Some("python") | Some("java") => true,
        Some(other) => {
            return Err(format!(
                "[lib] type = \"{other}\" is not supported yet; this compiler builds applications, C libraries (`type = \"c\"`), Python modules (`type = \"python\"`) and Java libraries (`type = \"java\"`)"
            ));
        }
    };
    let python_module = graph.packages[0].manifest.lib_type.as_deref() == Some("python");
    if library && !src.join("lib.dovy").is_file() {
        let kind = if python_module {
            "a Python module (`[lib] type = \"python\"`)"
        } else if graph.packages[0].manifest.lib_type.as_deref() == Some("java") {
            "a Java library (`[lib] type = \"java\"`)"
        } else {
            "a C library (`[lib] type = \"c\"`)"
        };
        return Err(format!("{} has no src/lib.dovy; {kind} is built from it", root.display()));
    }
    let package_only = !library && !src.join("main.dovy").is_file();
    if package_only && !has_sources(&src) {
        return Err(format!(
            "{} has no src/main.dovy, where an application starts at `fun main`, and no other source to check as a package",
            root.display()
        ));
    }
    let mut files = Vec::new();
    let mut file_scope = Vec::new();
    let mut scopes = Vec::new();
    for (i, p) in graph.packages.iter().enumerate() {
        let mut found = sources_in(&p.root.join("src"), &p.name, i == 0 && deps.dev)?;
        // Integration tests and benchmarks: every file under `tests/`
        // and `benches/`, in the root package (chapter 19.1).
        if i == 0 && deps.dev {
            for dir in ["tests", "benches"] {
                found.extend(sources_in(&p.root.join(dir), &p.name, true)?.into_iter().map(|mut f| {
                    f.package = p.name.clone();
                    f
                }));
            }
        }
        file_scope.extend(std::iter::repeat_n(i, found.len()));
        files.extend(found);
        let deps = p.deps.iter().map(|(k, d)| (k.clone(), graph.packages[*d].name.clone())).collect();
        scopes.push(dovy_hir::ProjectScope {
            prefix: p.name.clone(),
            deps,
            name: package_name(&p.manifest.name),
            migrated: p.manifest.migrated,
            python_module: i == 0 && p.manifest.lib_type.as_deref() == Some("python"),
            java_module: i == 0 && p.manifest.lib_type.as_deref() == Some("java"),
            features: features[i].clone(),
            known_features: Some(dovy_pkg::features::declared(&p.manifest)),
            off: off[i].clone(),
            modules: p.manifest.modules.clone(),
            unproved: match p.manifest.unproved {
                dovy_pkg::manifest::Lint::Allow => None,
                lint => Some(lint == dovy_pkg::manifest::Lint::Deny),
            },
            native: crate::python::native_choices(&graph, i),
        });
    }
    module_names(&graph.packages[0].manifest.modules, &files, &file_scope)?;
    let out_dir = match cross_dir(triple) {
        Some(t) => root.join("target").join(t).join("dev"),
        None => root.join("target").join("dev"),
    };
    // The C libraries of the packages of the build; those of an optional
    // dependency left out keep their pins. Python's are resolved for the
    // whole graph together, and the lock file is the same for every
    // choice of features.
    let c_libs = c_libraries_locked(&Pins::Project(&root), &graph, &left_out(&whole, &graph), triple, deps)?;
    let migrations = migrations(&root)?;
    // Dovy's own libraries may serve every Python package of the program:
    // nothing of Python's is installed then (15.10).
    let served = crate::python::replaced(&whole)? && crate::stdlib::without_python(&files, &file_scope, &scopes);
    let (python, python_home) = if served {
        (None, None)
    } else {
        (
            crate::python::environment(&root, &whole, triple, deps)?,
            crate::python::pinned(&root, &whole, deps, crate::targets::name_of(triple))?,
        )
    };
    let recorded = deps.dev && (deps.profile || files.iter().any(|f| f.text.contains("@Profile")));
    let mut unit = Unit {
        executable: out_dir.join(exe_name(&name, triple)),
        name,
        files,
        out_dir,
        file_scope,
        scopes,
        root: Some(root),
        c_libs,
        library,
        release_deps: graph.packages[0].manifest.release_deps,
        runners: graph.packages[0].manifest.runners.clone(),
        compared: graph.packages[0].manifest.compared.clone(),
        test_timeout: graph.packages[0].manifest.test_timeout,
        recorded,
        bench_forks: graph.packages[0].manifest.bench_forks,
        bench_regress: graph.packages[0].manifest.bench_regress.clone(),
        test_grace: graph.packages[0].manifest.test_grace,
        board,
        size_budget: graph.packages[0].manifest.size_budget,
        embed_sbom: graph.packages[0].manifest.embed_sbom,
        migrations,
        python_env: None,
        python_module: None,
        java_lib: None,
        js: Default::default(),
        java: Default::default(),
        wit: Default::default(),
        python_home,
        packages: graph
            .packages
            .iter()
            .map(|p| {
                let locked = p.locked.as_ref();
                crate::sbom::Package {
                    name: p.manifest.name.clone(),
                    version: locked
                        .and_then(|l| l.version.clone())
                        .or_else(|| p.manifest.version.as_ref().map(|v| v.to_string())),
                    source: locked.map(|l| l.source.clone()),
                    commit: locked.and_then(|l| l.commit.clone()),
                    checksum: locked.and_then(|l| l.checksum.clone()),
                    license: p.manifest.license.clone(),
                }
            })
            .collect(),
        package_only,
        script: None,
    };
    if python_module {
        unit.python_module = Some(crate::python::add_extension(&mut unit)?);
    }
    let top = &graph.packages[0].manifest;
    if let Some(config) = &top.lib_java {
        let version = top.version.as_ref().map_or_else(|| "0.1.0".to_string(), |v| v.to_string());
        unit.java_lib = Some(crate::java::add_glue(&mut unit, top, config, &version)?);
    }
    crate::cimport::add_bindings(&mut unit)?;
    crate::cppbridge::add_bindings(&mut unit)?;
    crate::gobridge::add_bindings(&mut unit)?;
    crate::jsimport::add_bindings(&mut unit)?;
    crate::javaimport::add_bindings(&mut unit)?;
    crate::witimport::add_bindings(&mut unit)?;
    crate::rustbridge::add_bindings(&mut unit)?;
    crate::openapi::add_bindings(&mut unit)?;
    crate::proto::add_bindings(&mut unit)?;
    crate::stdlib::add(&mut unit);
    crate::python::add_environment(&mut unit, python.as_deref());
    unit.python_env = python;
    Ok(unit)
}

/// What a build takes of a resolved graph (12.7).
struct Taken {
    /// The graph as resolved and locked.
    whole: dovy_pkg::resolve::Graph,
    /// Its packages that are part of the build: without the optional
    /// dependencies no feature enables, and what only they bring.
    graph: dovy_pkg::resolve::Graph,
    /// The features of each package of `graph`.
    features: Vec<Vec<String>>,
    /// The optional dependencies each package of `graph` goes without.
    off: Vec<Vec<String>>,
}

fn taken(whole: dovy_pkg::resolve::Graph, asked: &[String], no_default: bool) -> Result<Taken, String> {
    let built = dovy_pkg::features::of_graph(&whole, asked, no_default)?;
    let (graph, kept) = dovy_pkg::features::pruned(&whole, &built);
    // The experimental features a package may use travel with its own, under
    // a name none of those has.
    let features = kept
        .iter()
        .map(|p| {
            let used = &whole.packages[*p].manifest.experimental;
            let used = used.iter().map(|f| format!("{}{f}", dovy_hir::EXPERIMENTAL));
            built.features[*p].iter().cloned().chain(used).collect()
        })
        .collect();
    let off = kept.iter().map(|p| built.off[*p].clone()).collect();
    Ok(Taken { whole, graph, features, off })
}

/// The lock file of the script at `path`: beside it, with `.lock` after
/// its whole name (`tool.dovy.lock`).
pub fn script_lock(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    path.with_file_name(name)
}

/// The dependencies the single file of `unit` declares in the comments
/// at its top (`//! dep: http = "2.1"`, chapter 18.7): resolved as a
/// project's are, with paths starting at the file's directory, locked in
/// `FILE.dovy.lock` beside it, and their packages added to the unit under
/// the names the file imports. Dependencies on Python packages are a
/// project's.
fn add_script_dependencies(unit: &mut Unit, path: &Path, triple: &str, deps: &DepOptions) -> Result<(), String> {
    let shown = unit.files[0].display.clone();
    let lines = dovy_pkg::manifest::script_dependencies(&unit.files[0].text).map_err(|e| format!("{shown}: {e}"))?;
    if lines.is_empty() {
        return Ok(());
    }
    let script = absolute(path);
    let dir = script.parent().map(Path::to_path_buf).unwrap_or_default();
    let manifest =
        dovy_pkg::manifest::script_manifest(&unit.name, &lines, &dir).map_err(|e| format!("{shown}: {e}"))?;
    let lock_path = script_lock(&script);
    // A script is what runs: its dependencies' own tests are not built.
    let opts = DepOptions { dev: false, ..deps.clone() };
    let graph = graph_of(&dir, &manifest, &lock_path, &opts).map_err(|e| format!("{shown}: {e}"))?;
    if let Some(p) = graph.packages.iter().find(|p| !p.manifest.python_dependencies.is_empty()) {
        return Err(format!(
            "{shown}: the dependency `{}` needs Python packages, which a project provides ([python-dependencies] in dovy.toml); make the script a project with `dovy new`",
            p.manifest.name
        ));
    }
    // The file itself has the features the command line names; its
    // dependencies those it asks of them.
    let Taken { whole, graph, features, off } = taken(graph, &[], false).map_err(|e| format!("{shown}: {e}"))?;
    unit.file_scope = vec![0];
    for (i, p) in graph.packages.iter().enumerate() {
        if i > 0 {
            let found = sources_in(&p.root.join("src"), &p.name, false)?;
            unit.file_scope.extend(std::iter::repeat_n(i, found.len()));
            unit.files.extend(found);
        }
        let deps = p.deps.iter().map(|(k, d)| (k.clone(), graph.packages[*d].name.clone())).collect();
        unit.scopes.push(dovy_hir::ProjectScope {
            prefix: p.name.clone(),
            deps,
            name: package_name(&p.manifest.name),
            migrated: p.manifest.migrated,
            python_module: false,
            java_module: false,
            features: features[i].clone(),
            // The file itself has the features the command line names.
            known_features: (i > 0).then(|| dovy_pkg::features::declared(&p.manifest)),
            off: off[i].clone(),
            modules: p.manifest.modules.clone(),
            // Nor does a single file have a manifest that sets lints.
            unproved: None,
            native: crate::python::native_choices(&graph, i),
        });
    }
    unit.c_libs = c_libraries_locked(&Pins::File(&lock_path), &graph, &left_out(&whole, &graph), triple, &opts)?;
    unit.packages = graph
        .packages
        .iter()
        .map(|p| {
            let locked = p.locked.as_ref();
            crate::sbom::Package {
                name: p.manifest.name.clone(),
                version: locked
                    .and_then(|l| l.version.clone())
                    .or_else(|| p.manifest.version.as_ref().map(|v| v.to_string())),
                source: locked.map(|l| l.source.clone()),
                commit: locked.and_then(|l| l.commit.clone()),
                checksum: locked.and_then(|l| l.checksum.clone()),
                license: p.manifest.license.clone(),
            }
        })
        .collect();
    Ok(())
}

/// Each name in `[modules]` (chapter 12.3) is a package of the project, so
/// that a misspelt one is not a rule that never holds.
fn module_names(modules: &[(String, Vec<String>)], files: &[File], file_scope: &[usize]) -> Result<(), String> {
    let known = |name: &str| {
        files.iter().zip(file_scope).any(|(f, s)| {
            *s == 0 && (f.package == name || f.package.strip_prefix(name).is_some_and(|r| r.starts_with('.')))
        })
    };
    for (module, list) in modules {
        for name in std::iter::once(module).chain(list) {
            if name.is_empty() || !known(name) {
                return Err(format!("[modules] names `{name}`, and the project has no such package under src/"));
            }
        }
    }
    Ok(())
}

/// Whether `dir` holds a `.dovy` file, at any depth.
fn has_sources(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let p = e.path();
        if p.is_dir() { has_sources(&p) } else { p.extension().is_some_and(|x| x == "dovy") }
    })
}

/// The `.sql` files of `migrations/` under `root`, sorted by name, as
/// `sql.Database.migrate` applies them.
pub fn migrations(root: &Path) -> Result<Vec<(String, String)>, String> {
    let dir = root.join("migrations");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
            Ok((format!("migrations/{}", p.file_name().unwrap().to_string_lossy()), text))
        })
        .collect()
}

/// The C libraries of every package's `[c-dependencies]`: the installed
/// ones found, the others built (chapter 12.11) and pinned in the lock
/// file, which is written when they change.
pub fn c_libraries(
    root: &Path,
    graph: &dovy_pkg::resolve::Graph,
    triple: &str,
    deps: &DepOptions,
) -> Result<crate::cimport::CLibs, String> {
    c_libraries_locked(&Pins::Project(root), graph, &[], triple, deps)
}

/// The keys of the C libraries that the packages of `whole` which are not
/// in `used` declare: those of the optional dependencies a build leaves
/// out (12.7).
fn left_out(whole: &dovy_pkg::resolve::Graph, used: &dovy_pkg::resolve::Graph) -> Vec<String> {
    whole
        .packages
        .iter()
        .filter(|p| !used.packages.iter().any(|u| u.root == p.root))
        .flat_map(|p| p.manifest.c_dependencies.iter().map(|d| d.key.clone()))
        .collect()
}

/// Where the foreign artifacts of a build are pinned.
enum Pins<'a> {
    /// In the lock file of the project at this root.
    Project(&'a Path),
    /// In this file: the lock file beside a script.
    File(&'a Path),
}

impl Pins<'_> {
    fn read(&self) -> String {
        match self {
            Pins::Project(root) => crate::lockfile::read(root).unwrap_or_default(),
            Pins::File(path) => std::fs::read_to_string(path).unwrap_or_default(),
        }
    }

    fn write(&self, text: &str) -> Result<(), String> {
        match self {
            Pins::Project(root) => crate::lockfile::write(root, text),
            Pins::File(path) => std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display())),
        }
    }
}

/// `c_libraries`, with the lock file named: a script's is beside it.
fn c_libraries_locked(
    pins: &Pins<'_>,
    graph: &dovy_pkg::resolve::Graph,
    left_out: &[String],
    triple: &str,
    deps: &DepOptions,
) -> Result<crate::cimport::CLibs, String> {
    // A library declared for other targets only is left out (12.11).
    let target = crate::targets::name_of(triple);
    let c_deps: Vec<_> = graph
        .packages
        .iter()
        .flat_map(|p| p.manifest.c_dependencies.iter().filter(|d| d.for_target(target)).cloned())
        .collect();
    let mut c_libs = crate::cimport::system_libs(&c_deps)?;
    if c_deps.iter().all(|d| matches!(d.source, dovy_pkg::manifest::CSource::System(_))) {
        return Ok(c_libs);
    }
    let old = pins.read();
    let built = crate::cbuild::build(
        &c_deps,
        &dovy_pkg::lock::parse_foreign(&old)?,
        triple,
        deps.offline,
        deps.update.as_deref(),
    )?;
    c_libs.cflags.splice(0..0, built.libs.cflags);
    c_libs.link.splice(0..0, built.libs.link);
    // Entries of other kinds (Python packages) stay as they are, and so
    // do the pins of the libraries this build leaves out, for other targets
    // among them.
    let elsewhere: Vec<&str> = graph
        .packages
        .iter()
        .flat_map(|p| p.manifest.c_dependencies.iter().filter(|d| !d.for_target(target)).map(|d| d.key.as_str()))
        .collect();
    let left_out = |name: &str| left_out.iter().any(|l| l == name) || elsewhere.contains(&name);
    let mut foreign = built.lock;
    let kept: Vec<_> = dovy_pkg::lock::parse_foreign(&old)?
        .into_iter()
        .filter(|f| f.kind != "c" || (left_out(&f.name) && !foreign.iter().any(|b| b.name == f.name)))
        .collect();
    foreign.extend(kept);
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
    if new != old {
        pins.write(&new)?;
    }
    Ok(c_libs)
}

/// Every `.dovy` file under `src`, with its package: `src/main.dovy`
/// first, then the root package's other files, then each sub-package in
/// order of its path. `*_test.dovy` files are included only for tests.
pub fn sources_in(src: &Path, prefix: &str, tests: bool) -> Result<Vec<File>, String> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    if !src.is_dir() {
        return Ok(Vec::new());
    }
    walk(src, prefix, tests, &mut found)?;
    found.sort_by(|(pa, a), (pb, b)| {
        let main = |p: &str, f: &PathBuf| !(p == prefix && f.file_name() == Some("main.dovy".as_ref()));
        (main(pa, a), pa, a).cmp(&(main(pb, b), pb, b))
    });
    let mut files = Vec::new();
    for (package, p) in found {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        files.push(File { display: display(&p), path: absolute(&p), text, package, generated: false, script: false });
    }
    Ok(files)
}

fn walk(dir: &Path, package: &str, tests: bool, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if name.starts_with('.') {
                continue;
            }
            if !is_package_name(&name) {
                // A directory with no Dovy source below it holds data
                // (`src/EN/strings.txt`), not a package.
                if !has_sources(&path) {
                    continue;
                }
                return Err(format!(
                    "{} cannot be a package: a package's directory is named like an identifier, in lowercase and not starting with `__` (`orders`, `order_items`); only a directory holding no `.dovy` file may be named otherwise",
                    path.display()
                ));
            }
            let sub = if package.is_empty() { name } else { format!("{package}.{name}") };
            walk(&path, &sub, tests, out)?;
        } else if path.extension().is_some_and(|e| e == "dovy") {
            // `*_test.dovy` files are compiled only by `dovy test`.
            if !tests && path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("_test")) {
                continue;
            }
            out.push((package.to_string(), path));
        }
    }
    Ok(())
}

/// A directory name that can be a package: a lowercase identifier.
fn is_package_name(name: &str) -> bool {
    let mut chars = name.chars();
    !name.starts_with("__")
        && chars.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A package name from a file or directory name: `hello-world` → `hello_world`.
pub fn package_name(raw: &str) -> String {
    let mut name: String = raw.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    if name.chars().next().is_none_or(|c| c.is_numeric()) {
        name.insert(0, '_');
    }
    name
}

/// `dovy new <name>`: a project that prints a greeting.
pub fn create(dir: &Path) -> Result<(), String> {
    // An existing directory is fine while it holds no project and no
    // sources: an IDE's new-project wizard makes the directory first.
    if dir.exists() {
        let taken = |rel: &str| dir.join(rel).exists();
        if !dir.is_dir() || taken("dovy.toml") || taken("src") {
            return Err(format!("{} already exists", dir.display()));
        }
    }
    let raw = dir.file_name().ok_or("give the project a name")?.to_string_lossy();
    let name = package_name(&raw);
    std::fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2027\"\n");
    let main = "fun main() {\n    print(\"Hello, Dovy\")\n}\n";
    let write = |rel: &str, text: &str| std::fs::write(dir.join(rel), text).map_err(|e| e.to_string());
    write("dovy.toml", &manifest)?;
    write("src/main.dovy", main)?;
    write(".gitignore", "/target/\n")?;
    Ok(())
}

/// The files the unit's sources embed (`embed("path")`, chapter 13.4), by
/// each source's index and the path as written. A path is read from the
/// source's own directory, and must stay inside the package that holds
/// the source (the nearest directory above it with a `dovy.toml`, so a
/// dependency embeds its own files), or inside the project.
pub fn embeds(unit: &Unit) -> std::collections::HashMap<(usize, String), Result<Vec<u8>, String>> {
    embeds_in(unit, unit.files.iter().map(|f| f.text.as_str()))
}

/// The same for sources whose texts are `texts`, those of an editor.
pub fn embeds_in<'a>(
    unit: &Unit,
    texts: impl Iterator<Item = &'a str>,
) -> std::collections::HashMap<(usize, String), Result<Vec<u8>, String>> {
    let mut out = std::collections::HashMap::new();
    let inside = unit.root.as_ref().and_then(|r| r.canonicalize().ok());
    for (i, (f, text)) in unit.files.iter().zip(texts).enumerate() {
        if f.generated {
            continue;
        }
        for path in dovy_hir::embed::embed_paths(text) {
            let base = f.path.parent().unwrap_or(Path::new("."));
            let read = match base.join(&path).canonicalize() {
                Err(e) => Err(format!("{e}")),
                Ok(full) => {
                    // In a project, a dependency's file reads inside its
                    // own package; a single file reads beside itself.
                    let package = inside
                        .as_ref()
                        .and_then(|_| base.canonicalize().ok())
                        .and_then(|b| b.ancestors().find(|d| d.join("dovy.toml").is_file()).map(Path::to_path_buf));
                    let limit = package.or_else(|| inside.clone()).or_else(|| base.canonicalize().ok());
                    if limit.is_some_and(|l| !full.starts_with(&l)) {
                        Err("it is outside the project".to_string())
                    } else {
                        std::fs::read(&full).map_err(|e| format!("{e}"))
                    }
                }
            };
            out.insert((i, path), read);
        }
    }
    out
}
