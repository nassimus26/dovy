// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Where a project's pins are kept: its own `dovy.lock` (chapter 12.4),
//! or for a member of a workspace the one lock file at the workspace's
//! root (chapter 12.6).
//!
//! The workspace's file lists the packages of every member's graph once,
//! with local paths written from the workspace's root, and each foreign
//! artifact (a C library, a Python package) with the member it was pinned
//! for. What reads and writes pins works on a project's view of it:
//! [`read`] gives the file as the project would have it alone, and
//! [`write`] puts the project's foreign artifacts back among the others'.
//! The packages are written by `project::graph`.

use dovy_pkg::lock::{self, Foreign};
use std::path::{Path, PathBuf};

/// The root of the workspace the project at `root` belongs to, and the
/// project's path from it ("" for the workspace's own package).
pub fn workspace_of(root: &Path) -> Option<(PathBuf, String)> {
    let ws = dovy_pkg::workspace::root_of(root)?;
    let member = dovy_pkg::resolve::relative_path(&ws, root);
    Some((ws, if member == "." { String::new() } else { member }))
}

/// The lock file of the project at `root`.
pub fn path(root: &Path) -> PathBuf {
    workspace_of(root).map_or_else(|| root.to_path_buf(), |(ws, _)| ws).join("dovy.lock")
}

/// The lock file as the project at `root` sees it, or none yet.
pub fn read(root: &Path) -> Option<String> {
    let Some((ws, member)) = workspace_of(root) else {
        return std::fs::read_to_string(root.join("dovy.lock")).ok();
    };
    let text = std::fs::read_to_string(ws.join("dovy.lock")).ok()?;
    // A file that does not parse is given as it is, for the reader to
    // report.
    Some(view(&text, &ws, root, &member).unwrap_or(text))
}

fn view(text: &str, ws: &Path, root: &Path, member: &str) -> Result<String, String> {
    let mut packages = lock::parse(text)?;
    for p in &mut packages {
        if let Some(rel) = p.source.strip_prefix("path+") {
            p.source = format!("path+{}", dovy_pkg::resolve::relative_path(root, &ws.join(rel)));
        }
    }
    let foreign: Vec<Foreign> = lock::parse_foreign(text)?
        .into_iter()
        .filter(|f| f.member == member)
        .map(|f| Foreign { member: String::new(), ..f })
        .collect();
    Ok(lock::write_all(&packages, &foreign))
}

/// Keep the foreign artifacts of `new`, a lock file as the project at
/// `root` sees it. In a workspace they replace the project's among the
/// others', and the packages stay as the workspace has them.
pub fn write(root: &Path, new: &str) -> Result<(), String> {
    let Some((ws, member)) = workspace_of(root) else {
        return std::fs::write(root.join("dovy.lock"), new).map_err(|e| format!("cannot write dovy.lock: {e}"));
    };
    // Members built at once write the same file.
    let _held = crate::cachelock::hold();
    let path = ws.join("dovy.lock");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut foreign: Vec<Foreign> = lock::parse_foreign(&old)?.into_iter().filter(|f| f.member != member).collect();
    foreign.extend(lock::parse_foreign(new)?.into_iter().map(|f| Foreign { member: member.clone(), ..f }));
    let text = lock::write_all(&lock::parse(&old)?, &foreign);
    if text != old { replace(&path, &text) } else { Ok(()) }
}

/// Put `text` at `path` whole: written beside and renamed, so that a
/// reader never finds half a file.
pub fn replace(path: &Path, text: &str) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!("{name}.tmp{}", std::process::id()));
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {e}", path.display())
    })
}
