// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolution against local repositories made with `git`.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::{lock, manifest, resolve};

fn git(dir: &Path, args: &[&str]) {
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
}

/// A repository `name` under `root` with one commit per release: each
/// writes `dovy.toml` (version and the given dependencies) and is tagged.
fn repo(root: &Path, name: &str, releases: &[(&str, &str)]) -> String {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    for (version, deps) in releases {
        std::fs::write(
            dir.join("dovy.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\n{deps}"),
        )
        .unwrap();
        std::fs::write(dir.join("src/lib.dovy"), format!("pub fun version(): String = \"{version}\"\n")).unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", version]);
        git(&dir, &["tag", &format!("v{version}")]);
    }
    file_url(&dir)
}

struct Project {
    dir: PathBuf,
    cache: PathBuf,
}

impl Project {
    fn new(root: &Path, deps: &str) -> Project {
        let dir = root.join("app");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dovy.toml"), format!("[package]\nname = \"app\"\n\n[dependencies]\n{deps}")).unwrap();
        Project { dir, cache: root.join("products/cache") }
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
fn picks_the_newest_matching_version_and_keeps_it_locked() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = repo(tmp.path(), "lib", &[("1.0.0", ""), ("1.1.0", ""), ("2.0.0", "")]);
    let p = Project::new(tmp.path(), &format!("lib = \"{lib}@1\"\n"));
    let g = p.resolve(|_| {}).unwrap();
    assert_eq!(versions(&g), ["lib@1.1.0"]);
    assert!(g.packages[1].root.join("src/lib.dovy").is_file());

    // A newer 1.x appears: the lock keeps 1.1.0 until `dovy update`.
    let dir = tmp.path().join("lib");
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"lib\"\nversion = \"1.2.0\"\n").unwrap();
    git(&dir, &["commit", "-qam", "1.2"]);
    git(&dir, &["tag", "v1.2.0"]);
    assert_eq!(versions(&p.resolve(|_| {}).unwrap()), ["lib@1.1.0"]);
    // Offline works from the cache alone.
    assert_eq!(versions(&p.resolve(|o| o.offline = true).unwrap()), ["lib@1.1.0"]);
    assert_eq!(versions(&p.resolve(|o| o.update = Some(vec![])).unwrap()), ["lib@1.2.0"]);
}

#[test]
fn backtracks_to_find_a_solution() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = repo(tmp.path(), "lib", &[("1.0.0", ""), ("1.1.0", "")]);
    // `a` 2.0 needs lib 1.1 or newer; `a` 1.0 is fine with 1.0.
    let a = repo(
        tmp.path(),
        "a",
        &[("1.0.0", &format!("lib = \"{lib}@1\"\n")), ("2.0.0", &format!("lib = \"{lib}@~1.1\"\n"))],
    );
    let p = Project::new(tmp.path(), &format!("a = \"{a}@>=1.0, <3\"\nlib = \"{lib}@=1.0.0\"\n"));
    let g = p.resolve(|_| {}).unwrap();
    assert_eq!(versions(&g), ["a@1.0.0", "lib@1.0.0"]);
}

#[test]
fn explains_a_conflict_as_a_chain() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = repo(tmp.path(), "lib", &[("1.0.0", ""), ("1.1.0", "")]);
    let a = repo(tmp.path(), "a", &[("1.0.0", &format!("lib = \"{lib}@~1.1\"\n"))]);
    let p = Project::new(tmp.path(), &format!("a = \"{a}@1\"\nlib = \"{lib}@=1.0.0\"\n"));
    let e = p.resolve(|_| {}).unwrap_err();
    assert!(e.contains("`app` needs `lib` =1.0.0"), "{e}");
    assert!(e.contains("`a` needs `lib` ~1.1"), "{e}");
    assert!(e.contains("no version of `lib` satisfies them all"), "{e}");
}

#[test]
fn a_moved_tag_stops_the_build() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = repo(tmp.path(), "lib", &[("1.0.0", "")]);
    let p = Project::new(tmp.path(), &format!("lib = \"{lib}@1\"\n"));
    p.resolve(|_| {}).unwrap();
    let dir = tmp.path().join("lib");
    std::fs::write(dir.join("src/lib.dovy"), "pub fun version(): String = \"changed\"\n").unwrap();
    git(&dir, &["commit", "-qam", "retag"]);
    git(&dir, &["tag", "-f", "v1.0.0"]);
    // A fresh cache, so the source must be fetched again.
    std::fs::remove_dir_all(tmp.path().join("cache")).unwrap();
    let e = p.resolve(|_| {}).unwrap_err();
    assert!(e.contains("the tag v1.0.0") && e.contains("moved"), "{e}");
}

#[test]
fn branches_commits_paths_and_bad_tags() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = repo(tmp.path(), "lib", &[("1.0.0", ""), ("1.1.0", "")]);
    let dir = tmp.path().join("lib");
    // A tag whose manifest disagrees is ignored.
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"lib\"\nversion = \"1.1.0\"\n").unwrap();
    std::fs::write(dir.join("src/lib.dovy"), "// next\n").unwrap();
    git(&dir, &["commit", "-qam", "wrong"]);
    git(&dir, &["tag", "v1.5.0"]);
    let head =
        String::from_utf8(Command::new("git").args(["rev-parse", "HEAD~1"]).current_dir(&dir).output().unwrap().stdout)
            .unwrap();
    let local = tmp.path().join("local");
    std::fs::create_dir_all(local.join("src")).unwrap();
    std::fs::write(local.join("dovy.toml"), "[package]\nname = \"local\"\nversion = \"0.1.0\"\n").unwrap();
    let p = Project::new(
        tmp.path(),
        &format!(
            "lib = \"{lib}@1\"\nfollow = {{ git = \"{lib}\", branch = \"main\" }}\npinned = {{ git = \"{lib}\", rev = \"{}\" }}\nlocal = {{ path = \"../local\" }}\n",
            &head.trim()[..8]
        ),
    );
    let g = p.resolve(|_| {}).unwrap();
    assert!(g.warnings.iter().any(|w| w.contains("v1.5.0") && w.contains("ignored")), "{:?}", g.warnings);
    let by = |n: &str| g.packages.iter().find(|p| p.name == n).unwrap().locked.clone().unwrap();
    assert_eq!(by("lib").version.as_deref(), Some("1.1.0"));
    assert_eq!(by("follow").branch.as_deref(), Some("main"));
    assert_eq!(by("pinned").commit.as_deref(), Some(head.trim()));
    // Relative to the project, so the lock file is the same everywhere.
    assert_eq!(by("local").source, "path+../local");
    let text = std::fs::read_to_string(p.dir.join("dovy.lock")).unwrap();
    assert!(text.contains("checksum = \"sha256:"), "{text}");
}

#[test]
fn libraries_may_not_depend_on_each_other_in_a_cycle() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, dep) in [("a", "b"), ("b", "a")] {
        let dir = tmp.path().join(name);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("dovy.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{dep} = {{ path = \"../{dep}\" }}\n"),
        )
        .unwrap();
    }
    let p = Project::new(tmp.path(), "a = { path = \"../a\" }\n");
    let err = p.resolve(|_| {}).unwrap_err();
    assert!(err.contains("in a cycle: a → b → a"), "{err}");
}

/// A `file://` URL for a local repository, on every platform.
fn file_url(dir: &Path) -> String {
    let p = dir.display().to_string().replace('\\', "/");
    if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }
}
