// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The Git client against a local repository made with `git`.

use std::path::Path;
use std::process::Command;

pub fn git(dir: &Path, args: &[&str]) {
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

#[test]
fn lists_tags_and_fetches_one_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("lib");
    std::fs::create_dir_all(repo.join("src/sub")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("dovy.toml"), "[package]\nname = \"lib\"\nversion = \"1.0.0\"\n").unwrap();
    std::fs::write(repo.join("src/lib.dovy"), "pub fun one(): Int = 1\n").unwrap();
    std::fs::write(repo.join("src/sub/x.dovy"), "pub fun x(): Int = 2\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    git(&repo, &["tag", "v1.0.0"]);
    std::fs::write(repo.join("dovy.toml"), "[package]\nname = \"lib\"\nversion = \"1.1.0\"\n").unwrap();
    git(&repo, &["commit", "-q", "-am", "two"]);
    git(&repo, &["tag", "-a", "v1.1.0", "-m", "annotated"]);

    let cache = tmp.path().join("cache");
    let url = file_url(&repo);
    let refs = dovy_pkg::git::list_refs(&url, &cache).unwrap();
    let names: Vec<&str> = refs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["refs/heads/main", "refs/tags/v1.0.0", "refs/tags/v1.1.0"]);
    // An annotated tag is peeled to its commit.
    let main = refs[0].commit.clone();
    assert_eq!(refs[2].commit, main);

    let c = dovy_pkg::git::fetch(&url, "refs/tags/v1.0.0", &cache).unwrap();
    assert_eq!(c, refs[1].commit);
    let manifest = dovy_pkg::git::read_file(&url, &c, "dovy.toml", &cache).unwrap().unwrap();
    assert!(String::from_utf8(manifest).unwrap().contains("1.0.0"));
    let files = dovy_pkg::git::files(&url, &c, "src", &cache).unwrap();
    let paths: Vec<String> = files.iter().map(|(p, _)| p.to_string_lossy().replace('\\', "/")).collect();
    assert_eq!(paths, ["lib.dovy", "sub/x.dovy"]);

    // A commit by its hash.
    let c2 = dovy_pkg::git::fetch(&url, &main, &cache).unwrap();
    assert_eq!(c2, main);
    assert!(dovy_pkg::git::read_file(&url, &main, "nothing", &cache).unwrap().is_none());
}

/// A `file://` URL for a local repository, on every platform.
fn file_url(dir: &Path) -> String {
    let p = dir.display().to_string().replace('\\', "/");
    if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }
}
