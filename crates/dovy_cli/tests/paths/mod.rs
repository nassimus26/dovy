// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The whole path of a file that exists, links followed, written as a
//! person writes it: Windows gives it as `\\?\C:\...`, a form whose
//! names cannot be joined with `/`, which no one types.

use std::path::{Path, PathBuf};

pub fn real(path: &Path) -> PathBuf {
    let path = path.canonicalize().unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(plain) if !plain.starts_with("UNC") => PathBuf::from(plain),
        _ => path,
    }
}
