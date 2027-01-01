// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Every source file of the repository starts with the copyright and
//! licence header.

use std::path::{Path, PathBuf};

const LINES: [&str; 2] = ["Copyright (c) 2026 Nassim MOUALEK", "SPDX-License-Identifier: MIT OR Apache-2.0"];

fn comment(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()? {
        "rs" | "dovy" => Some("//"),
        "toml" | "yml" | "yaml" => Some("#"),
        _ => None,
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != ".git" {
                walk(&path, out);
            }
        } else if comment(&path).is_some() {
            out.push(path);
        }
    }
}

#[test]
fn every_source_file_has_the_header() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = Vec::new();
    for dir in ["src/compiler-rs", "tests", ".github"] {
        walk(&root.join(dir), &mut files);
    }
    for f in ["Cargo.toml", "rustfmt.toml"] {
        files.push(root.join(f));
    }
    let missing: Vec<String> = files
        .iter()
        .filter(|f| {
            let c = comment(f).unwrap();
            let text = std::fs::read_to_string(f).unwrap();
            // A script may start with `#!`, before the header.
            let mut lines = text.lines().skip(usize::from(text.starts_with("#!")));
            !LINES.iter().all(|l| lines.next().map(str::trim_end) == Some(&format!("{c} {l}")))
        })
        .map(|f| f.strip_prefix(&root).unwrap_or(f).display().to_string())
        .collect();
    assert!(
        missing.is_empty(),
        "these files do not start with the header\n  {} {}\n  {} {}\n:\n{}",
        "//",
        LINES[0],
        "//",
        LINES[1],
        missing.join("\n")
    );
}
