// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The original beside a migrated declaration (chapters 16.8 and 18.5).
//!
//! `dovy migrate` starts each file it writes with
//! ``// Translated by `dovy migrate` from NAME`` and puts before each part
//! its source map, `// FILE:FIRST-LAST`: the original's path from the
//! project's directory and the lines the part translates. A marker governs
//! the lines after it, up to the next one.

use std::path::{Path, PathBuf};

const HEADER: &str = "// Translated by `dovy migrate`";

/// Where a migrated part came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Original {
    /// The original file, as found on disk; the path as written when it
    /// is not there.
    pub path: PathBuf,
    /// Whether `path` exists.
    pub found: bool,
    /// The lines of the original, from 1, both included.
    pub first: usize,
    pub last: usize,
    /// The marker's line in the Dovy file, from 0.
    pub marker: usize,
}

/// A source-map comment: the path and the lines.
fn marker(line: &str) -> Option<(&str, usize, usize)> {
    let rest = line.trim().strip_prefix("// ")?;
    let (path, lines) = rest.rsplit_once(':')?;
    let (first, last) = lines.split_once('-')?;
    let (first, last) = (first.parse().ok()?, last.parse().ok()?);
    if path.is_empty() || path.contains("  ") || first == 0 || last < first {
        return None;
    }
    Some((path, first, last))
}

/// The original of the part around `line` (from 0) of the Dovy file at
/// `path`, whose text is `text`; `None` outside a migrated file or before
/// its first part.
pub fn original_at(path: &Path, text: &str, line: usize) -> Option<Original> {
    let lines: Vec<&str> = text.lines().collect();
    if !lines.iter().find(|l| !l.trim().is_empty())?.starts_with(HEADER) {
        return None;
    }
    let (at, (written, first, last)) =
        (0..=line.min(lines.len().checked_sub(1)?)).rev().find_map(|i| marker(lines[i]).map(|m| (i, m)))?;
    let (path, found) = resolve(path, written);
    Some(Original { path, found, first, last, marker: at })
}

/// The original's path, from the project's directory (the nearest with a
/// `dovy.toml`), then from the file's own directory.
fn resolve(file: &Path, written: &str) -> (PathBuf, bool) {
    let written_path = Path::new(written);
    if written_path.is_absolute() {
        return (written_path.to_path_buf(), written_path.is_file());
    }
    let dir = file.parent().unwrap_or(Path::new("."));
    let root = dir.ancestors().find(|d| d.join("dovy.toml").is_file());
    for base in root.into_iter().chain([dir]) {
        let candidate = base.join(written_path);
        if candidate.is_file() {
            return (std::fs::canonicalize(&candidate).unwrap_or(candidate), true);
        }
    }
    (root.unwrap_or(dir).join(written_path), false)
}

/// The language of an original, for a Markdown code block and editors.
pub fn language(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "py" | "pyi" => "python",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "php" => "php",
        "rs" => "rust",
        "ts" => "typescript",
        "js" | "mjs" => "javascript",
        "go" => "go",
        "cs" => "csharp",
        _ => "",
    }
}

/// The original's lines `first..=last`, when the file can be read.
pub fn code(o: &Original) -> Option<String> {
    let text = std::fs::read_to_string(&o.path).ok()?;
    let lines: Vec<&str> = text.lines().skip(o.first - 1).take(o.last + 1 - o.first).collect();
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_and_the_part_they_govern() {
        assert_eq!(marker("// ../app/shop.py:3-10"), Some(("../app/shop.py", 3, 10)));
        assert_eq!(marker("// C:/x/shop.py:1-1"), Some(("C:/x/shop.py", 1, 1)));
        assert_eq!(marker("// see foo:bar"), None);
        assert_eq!(marker("// shop.py:4-2"), None);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("out");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("dovy.toml"), "").unwrap();
        std::fs::write(dir.path().join("shop.py"), "a = 1\ndef f():\n    return 2\n").unwrap();
        let file = root.join("src/main.dovy");
        let text = "// Translated by `dovy migrate` from shop.py; each part names its original lines.\n\n\
                    // ../shop.py:2-3\nfun f(): Int = 2\n\n// ../shop.py:1-1\nlet a = 1\n";
        assert_eq!(original_at(&file, text, 1), None);
        let o = original_at(&file, text, 3).unwrap();
        assert!(o.found);
        assert_eq!((o.first, o.last, o.marker), (2, 3, 2));
        assert_eq!(code(&o).unwrap(), "def f():\n    return 2");
        assert_eq!(original_at(&file, text, 6).unwrap().first, 1);
        assert_eq!(original_at(&file, "fun f() {}\n// ../shop.py:1-1\n", 1), None);
        assert_eq!(language(&o.path), "python");
    }
}
