// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The files annotations emit with `emitResource(path, text)` (chapter
//! 13.9): written to `<output>.resources/<package>/<path>`, beside what
//! the build made. The list of them, in the same directory, tells the next
//! build which files are the compiler's own: only those are removed when
//! they are emitted no more.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dovy_hir::Resource;

const LIST: &str = ".dovy-emitted";

thread_local! {
    /// What the last program checked emitted.
    static CHECKED: RefCell<Vec<Resource>> = const { RefCell::new(Vec::new()) };
    /// The files the last build wrote, or found as it had written them.
    static WRITTEN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

pub fn checked(resources: &[Resource]) {
    CHECKED.with(|c| *c.borrow_mut() = resources.to_vec());
}

/// The files of the last build, to list with its outputs.
pub fn written() -> Vec<PathBuf> {
    WRITTEN.with(|w| w.borrow().clone())
}

fn dir_of(output: &Path) -> PathBuf {
    let mut dir = output.as_os_str().to_owned();
    dir.push(".resources");
    PathBuf::from(dir)
}

/// The paths in the list of `dir`: none when there is no list. A line that
/// leaves the directory is not one the compiler wrote.
fn listed(dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join(LIST)).unwrap_or_default();
    text.lines().filter(|l| l.split('/').all(|p| !p.is_empty() && p != "." && p != "..")).map(String::from).collect()
}

/// Whether every file emitted for `output` is still there: with the
/// output, what an unchanged build has nothing to do for.
pub fn kept(output: &Path) -> bool {
    let dir = dir_of(output);
    let files: Vec<PathBuf> = listed(&dir).iter().map(|p| dir.join(p)).collect();
    let all = files.iter().all(|f| f.is_file());
    WRITTEN.with(|w| *w.borrow_mut() = if all { files } else { Vec::new() });
    all
}

/// Write what the program just checked emitted, for `output`.
pub fn write(output: &Path) -> Result<(), String> {
    let resources = CHECKED.with(|c| c.borrow().clone());
    let dir = dir_of(output);
    let paths: Vec<String> = resources
        .iter()
        .map(|r| if r.package.is_empty() { r.path.clone() } else { format!("{}/{}", r.package, r.path) })
        .collect();
    for old in listed(&dir) {
        if !paths.contains(&old) {
            let _ = std::fs::remove_file(dir.join(old));
        }
    }
    let list = dir.join(LIST);
    if paths.is_empty() {
        if list.is_file() {
            let _ = std::fs::remove_file(&list);
        }
        WRITTEN.with(|w| w.borrow_mut().clear());
        return Ok(());
    }
    let mut files = Vec::new();
    for (path, r) in paths.iter().zip(&resources) {
        let file = dir.join(path);
        let made = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        made.and_then(|()| std::fs::write(&file, &r.text))
            .map_err(|e| format!("cannot write the emitted file {}: {e}", file.display()))?;
        files.push(file);
    }
    std::fs::write(&list, paths.join("\n") + "\n").map_err(|e| format!("cannot write {}: {e}", list.display()))?;
    WRITTEN.with(|w| *w.borrow_mut() = files);
    Ok(())
}
