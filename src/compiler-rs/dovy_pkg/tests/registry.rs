// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The registry: packages named by a bare version, found through an index
//! repository made with `git`.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::registry::{self, Entry};
use dovy_pkg::version::Version;
use dovy_pkg::{lock, manifest, resolve};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn file_url(dir: &Path) -> String {
    let p = dir.display().to_string().replace('\\', "/");
    if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }
}

/// A library repository with one tagged commit per version; returns its
/// URL and, per version, the entry the registry would hold.
fn library(root: &Path, name: &str, versions: &[&str]) -> (String, Vec<Entry>) {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    let url = file_url(&dir);
    let mut entries = Vec::new();
    for v in versions {
        std::fs::write(dir.join("dovy.toml"), format!("[package]\nname = \"{name}\"\nversion = \"{v}\"\n")).unwrap();
        std::fs::write(dir.join("src/lib.dovy"), format!("pub fun version(): String = \"{v}\"\n")).unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", v]);
        git(&dir, &["tag", &format!("v{v}")]);
        let commit = git(&dir, &["rev-parse", "HEAD"]);
        let checksum = resolve::checksum(&resolve::read_tree(&dir).unwrap());
        entries.push(Entry {
            name: name.into(),
            version: Version::parse(v).unwrap(),
            repository: url.clone(),
            dir: String::new(),
            tag: format!("v{v}"),
            commit,
            checksum,
            description: format!("The {name} library"),
            keywords: vec![],
            license: None,
            yanked: false,
        });
    }
    (url, entries)
}

/// An index repository holding `entries`.
fn index(root: &Path, entries: &[Entry]) -> String {
    let dir = root.join("index");
    if !dir.join(".git").is_dir() {
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
    }
    for e in entries {
        let path = dir.join(registry::entry_path(&e.name, &e.version));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, registry::write_entry(e)).unwrap();
    }
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "--allow-empty", "-m", "publish"]);
    file_url(&dir)
}

struct Project {
    dir: PathBuf,
    cache: PathBuf,
}

impl Project {
    /// A project under `root`; `root` is also `DOVY_HOME`, whose
    /// `config.toml` names the default registry's index.
    fn new(root: &Path, index: &str, deps: &str) -> Project {
        std::fs::write(root.join("config.toml"), format!("[registries]\ndovy = \"{index}\"\n")).unwrap();
        let dir = root.join("app");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dovy.toml"), format!("[package]\nname = \"app\"\n\n[dependencies]\n{deps}")).unwrap();
        Project { dir, cache: root.join("cache") }
    }

    fn resolve(&self, opts: impl FnOnce(&mut resolve::Options)) -> Result<resolve::Graph, String> {
        let text = std::fs::read_to_string(self.dir.join("dovy.toml")).unwrap();
        let m = manifest::parse(&text, &self.dir)?;
        let locked = match std::fs::read_to_string(self.dir.join("dovy.lock")) {
            Ok(t) => lock::parse(&t)?,
            Err(_) => Vec::new(),
        };
        let mut o = resolve::Options { cache: self.cache.clone(), ..Default::default() };
        opts(&mut o);
        let g = resolve::resolve(&self.dir, &m, &locked, &o)?;
        std::fs::write(self.dir.join("dovy.lock"), lock::write(&g.lock)).unwrap();
        Ok(g)
    }
}

fn versions(g: &resolve::Graph) -> Vec<String> {
    let mut v: Vec<String> = g.packages[1..]
        .iter()
        .map(|p| format!("{}@{}", p.name, p.locked.as_ref().unwrap().version.clone().unwrap_or_default()))
        .collect();
    v.sort();
    v
}

#[test]
fn a_bare_version_comes_from_the_registry() {
    let tmp = tempfile::tempdir().unwrap();
    let (url, entries) = library(tmp.path(), "json", &["1.0.0", "1.1.0", "1.2.0"]);
    // 1.2.0 is tagged but not published: it is not chosen.
    let idx = index(tmp.path(), &entries[..2]);
    let p = Project::new(tmp.path(), &idx, "json = \"1\"\n");
    let g = p.resolve(|_| {}).unwrap();
    assert_eq!(versions(&g), ["json@1.1.0"]);
    // The lock file records the repository, as for the Git form.
    let lock = std::fs::read_to_string(p.dir.join("dovy.lock")).unwrap();
    assert!(lock.contains(&format!("\"git+{url}\"")), "{lock}");
    // Offline, from the cache.
    assert_eq!(versions(&p.resolve(|o| o.offline = true).unwrap()), ["json@1.1.0"]);
    // Published later, chosen by `dovy update`.
    index(tmp.path(), &entries[2..]);
    assert_eq!(versions(&p.resolve(|_| {}).unwrap()), ["json@1.1.0"]);
    assert_eq!(versions(&p.resolve(|o| o.update = Some(vec![])).unwrap()), ["json@1.2.0"]);
}

/// Two packages of one repository, each in a folder and with versions of its
/// own: the versions of the first one read are not taken for the other's.
#[test]
fn packages_of_one_repository_have_versions_of_their_own() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("many");
    let url = file_url(&dir);
    for (name, v) in [("geo", "0.1.0"), ("ui", "0.4.0")] {
        std::fs::create_dir_all(dir.join(name).join("src")).unwrap();
        std::fs::write(dir.join(name).join("dovy.toml"), format!("[package]\nname = \"{name}\"\nversion = \"{v}\"\n"))
            .unwrap();
        std::fs::write(dir.join(name).join("src/lib.dovy"), "pub fun one(): Int = 1\n").unwrap();
    }
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "both"]);
    let commit = git(&dir, &["rev-parse", "HEAD"]);
    let entries: Vec<Entry> = [("geo", "0.1.0"), ("ui", "0.4.0")]
        .map(|(name, v)| {
            let tag = format!("{name}/v{v}");
            git(&dir, &["tag", &tag]);
            Entry {
                name: name.into(),
                version: Version::parse(v).unwrap(),
                repository: url.clone(),
                dir: name.into(),
                tag,
                commit: commit.clone(),
                checksum: resolve::checksum(&resolve::read_tree(&dir.join(name)).unwrap()),
                description: String::new(),
                keywords: vec![],
                license: None,
                yanked: false,
            }
        })
        .into();
    let idx = index(tmp.path(), &entries);
    let p = Project::new(tmp.path(), &idx, "geo = \"0.1\"\nui = \"0.4\"\n");
    let g = p.resolve(|_| {}).unwrap();
    assert_eq!(versions(&g), ["geo@0.1.0", "ui@0.4.0"]);
}

#[test]
fn yanked_and_moved_versions_are_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, mut entries) = library(tmp.path(), "json", &["1.0.0", "1.1.0", "1.2.0"]);
    entries[2].yanked = true;
    // The index recorded another commit for 1.1.0: its tag moved.
    entries[1].commit = "0".repeat(40);
    let idx = index(tmp.path(), &entries);
    let p = Project::new(tmp.path(), &idx, "json = \"1\"\n");
    let g = p.resolve(|_| {}).unwrap();
    assert_eq!(versions(&g), ["json@1.0.0"]);
    assert!(g.warnings.iter().any(|w| w.contains("1.1.0") && w.contains("now points to")), "{:?}", g.warnings);
}

#[test]
fn a_checksum_that_disagrees_with_the_registry_stops_the_build() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, mut entries) = library(tmp.path(), "json", &["1.0.0"]);
    entries[0].checksum = format!("sha256:{}", "ab".repeat(32));
    let idx = index(tmp.path(), &entries);
    let p = Project::new(tmp.path(), &idx, "json = \"1\"\n");
    let e = p.resolve(|_| {}).unwrap_err();
    assert!(e.contains("does not match the registry"), "{e}");
}

#[test]
fn named_registries_and_missing_packages() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, entries) = library(tmp.path(), "json", &["1.0.0"]);
    let idx = index(tmp.path(), &entries);
    // A registry the manifest declares, and a package under another key.
    let p = Project::new(
        tmp.path(),
        "github.com/nobody/unused",
        &format!(
            "serde = {{ registry = \"acme\", package = \"json\", version = \"1\" }}\n\n[registries]\nacme = \"{idx}\"\n"
        ),
    );
    assert_eq!(versions(&p.resolve(|_| {}).unwrap()), ["serde@1.0.0"]);

    let p = Project::new(tmp.path(), &idx, "xml = \"1\"\n");
    let e = p.resolve(|_| {}).unwrap_err();
    assert!(e.contains("`xml` is not in the registry"), "{e}");
}

#[test]
fn the_index_lists_and_searches_packages() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, a) = library(tmp.path(), "json", &["1.0.0", "1.1.0"]);
    let (_, b) = library(tmp.path(), "yaml", &["0.3.0"]);
    let idx = index(tmp.path(), &[a, b].concat());
    let i = registry::Index::fetch(&idx, &tmp.path().join("cache")).unwrap();
    let packages = i.packages().unwrap();
    assert_eq!(packages.len(), 2);
    let hits = registry::search(&packages, "library");
    assert_eq!(
        hits.iter().map(|e| format!("{}@{}", e.name, e.version)).collect::<Vec<_>>(),
        ["json@1.1.0", "yaml@0.3.0"]
    );
    assert_eq!(i.versions("json").unwrap().len(), 2);
    assert!(i.versions("toml").unwrap().is_empty());
}
