// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy test --changed` (chapter 19.12): the tests that the uncommitted
//! changes of the Git repository can affect.
//!
//! A test is affected when a changed Dovy file is in its package or in a
//! package its package imports, directly or through other packages. Any
//! other changed file of the project (its manifest, its lock file, data it
//! embeds, a `.proto` file) affects every test, except Markdown files and
//! what is under `target/`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use crate::Failure;
use crate::project;

/// What the uncommitted changes affect.
pub(crate) struct Changed {
    /// For each file of the unit, whether its tests are affected.
    pub affected: Vec<bool>,
    /// The line that tells the user what was found.
    pub note: String,
}

/// `path` without `.` and `..`, read without the disk.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// The path two names of one file share: the real path where the file
/// exists, as the paths of a unit's dependencies are.
fn key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| lexical(path))
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = std::process::Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// The files with uncommitted changes, new files and the two names of a
/// renamed one included, as absolute paths.
fn changed_files(root: &Path) -> Result<Vec<PathBuf>, Failure> {
    let no_repository = || -> Failure {
        format!(
            "`dovy test --changed` reads the uncommitted changes from Git, and {} is not in a Git repository",
            root.display()
        )
        .into()
    };
    let up = git(root, &["rev-parse", "--show-cdup"]).ok_or_else(no_repository)?;
    let top = root.join(String::from_utf8_lossy(&up).trim_end_matches(['\n', '\r']));
    let status = git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"]).ok_or_else(no_repository)?;
    let mut out = Vec::new();
    let mut entries = status.split(|b| *b == 0).filter(|e| !e.is_empty());
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        out.push(lexical(&top.join(String::from_utf8_lossy(&entry[3..]).as_ref())));
        // A rename or a copy is followed by the name it came from.
        if (matches!(entry[0], b'R' | b'C') || matches!(entry[1], b'R' | b'C'))
            && let Some(from) = entries.next()
        {
            out.push(lexical(&top.join(String::from_utf8_lossy(from).as_ref())));
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// The packages an import of `path` in a file of `scope` may name: the
/// path or a start of it (`orders` for `orders.Order`), in the file's
/// project, by the project's own name, or in a dependency by its key.
fn candidates(path: &str, scope: Option<&dovy_hir::ProjectScope>) -> Vec<String> {
    let join = |prefix: &str, rest: &str| match (prefix.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_string(),
        (_, true) => prefix.to_string(),
        _ => format!("{prefix}.{rest}"),
    };
    let segments: Vec<&str> = path.split('.').collect();
    let mut out = Vec::new();
    for n in 1..=segments.len() {
        let start = segments[..n].join(".");
        let rest = segments[1..n].join(".");
        if let Some(scope) = scope {
            out.push(join(&scope.prefix, &start));
            if !scope.name.is_empty() && segments[0] == scope.name {
                out.push(join(&scope.prefix, &rest));
            }
            for (_, global) in scope.deps.iter().filter(|(k, _)| k == segments[0]) {
                out.push(join(global, &rest));
            }
        }
        out.push(start);
    }
    out
}

/// What the uncommitted changes affect in `unit`, the project at `root`.
pub(crate) fn changed(unit: &project::Unit, root: &Path) -> Result<Changed, Failure> {
    let files = changed_files(root)?;
    let by_path: HashMap<PathBuf, usize> = unit.files.iter().enumerate().map(|(i, f)| (key(&f.path), i)).collect();
    let root_key = key(root);
    let target = root_key.join("target");
    let mut touched: BTreeSet<&str> = BTreeSet::new();
    let mut sources = 0;
    let mut whole: Option<String> = None;
    for path in &files {
        let k = key(path);
        if let Some(i) = by_path.get(&k) {
            touched.insert(unit.files[*i].package.as_str());
            sources += 1;
        } else if k.starts_with(&root_key)
            && !k.starts_with(&target)
            && k.extension().is_none_or(|e| e != "md")
            && whole.is_none()
        {
            let shown = k.strip_prefix(&root_key).unwrap_or(&k);
            whole = Some(shown.to_string_lossy().replace('\\', "/"));
        }
    }
    if let Some(path) = whole {
        return Ok(Changed {
            affected: vec![true; unit.files.len()],
            note: format!("--changed: {path} changed, which may affect every test"),
        });
    }

    // What each package imports.
    let mut packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
    packages.sort_unstable();
    packages.dedup();
    let number: HashMap<&str, usize> = packages.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    let mut imports: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); packages.len()];
    for (i, f) in unit.files.iter().enumerate() {
        let scope = unit.file_scope.get(i).and_then(|s| unit.scopes.get(*s));
        for path in crate::stdlib::imported(&f.text) {
            for name in candidates(path, scope) {
                if let Some(p) = number.get(name.as_str()) {
                    imports[number[f.package.as_str()]].insert(*p);
                }
            }
        }
    }
    // The packages that reach a changed one.
    let mut reaches: Vec<bool> = packages.iter().map(|p| touched.contains(p)).collect();
    loop {
        let mut grew = false;
        for p in 0..packages.len() {
            if !reaches[p] && imports[p].iter().any(|q| reaches[*q]) {
                reaches[p] = true;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let affected = unit.files.iter().map(|f| reaches[number[f.package.as_str()]]).collect();
    let note = match sources {
        0 => "--changed: no uncommitted change in the files of the build".to_string(),
        1 => "--changed: 1 changed file in the build".to_string(),
        n => format!("--changed: {n} changed files in the build"),
    };
    Ok(Changed { affected, note })
}
