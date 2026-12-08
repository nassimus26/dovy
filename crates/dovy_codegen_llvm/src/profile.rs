// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Profiles for profile-guided optimization (chapter 27.3). An
//! instrumented program writes a raw profile (`.profraw`) each time it
//! runs; `llvm-profdata` merges raw profiles into the one file
//! (`.profdata`) the optimizer reads. The merge must be done by the
//! `llvm-profdata` of the same LLVM as the `clang` that instrumented the
//! code, since the raw format changes between versions.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_codegen::Error;

/// The `llvm-profdata` that goes with the backend's `clang`:
/// `DOVY_PROFDATA`, the one beside `clang`, `xcrun llvm-profdata` on
/// macOS, then `llvm-profdata-N` for clang N, then `llvm-profdata`.
fn find_profdata() -> Result<Vec<String>, Error> {
    if let Some(tool) = std::env::var_os("DOVY_PROFDATA") {
        return Ok(vec![tool.to_string_lossy().into_owned()]);
    }
    let (clang, major) = super::asm::find_clang_version()?;
    let mut candidates: Vec<Vec<String>> = Vec::new();
    let beside = |dir: &Path| dir.join("llvm-profdata").to_string_lossy().into_owned();
    if let Some(dir) = clang.parent().filter(|d| !d.as_os_str().is_empty()) {
        candidates.push(vec![beside(dir)]);
    } else if let Some(path) = std::env::var_os("PATH") {
        // `clang` on the PATH: the directory it is found in, through links.
        for dir in std::env::split_paths(&path) {
            let found = dir.join(&clang);
            if found.is_file() {
                let real = std::fs::canonicalize(&found).unwrap_or(found);
                if let Some(d) = real.parent() {
                    candidates.push(vec![beside(d)]);
                }
                break;
            }
        }
    }
    if cfg!(target_os = "macos") {
        candidates.push(vec!["xcrun".into(), "llvm-profdata".into()]);
    }
    if let Some(v) = major {
        candidates.push(vec![format!("llvm-profdata-{v}")]);
    }
    candidates.push(vec!["llvm-profdata".into()]);
    for c in candidates {
        let ok = Command::new(&c[0]).args(&c[1..]).arg("--version").output().is_ok_and(|o| o.status.success());
        if ok {
            return Ok(c);
        }
    }
    Err(Error(
        "profile-guided builds need `llvm-profdata` from the same LLVM as clang; install it, or set DOVY_PROFDATA"
            .into(),
    ))
}

/// The raw profiles `path` names: a `.profraw` file, or every one in a
/// directory.
fn raw_profiles(path: &Path) -> Result<Vec<PathBuf>, Error> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let entries = std::fs::read_dir(path).map_err(|e| Error(format!("cannot read {}: {e}", path.display())))?;
    let mut raw: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "profraw"))
        .collect();
    raw.sort();
    if raw.is_empty() {
        return Err(Error(format!(
            "{} holds no profile: run the program built with `--pgo record` first, then build with `--pgo {}`",
            path.display(),
            path.display()
        )));
    }
    Ok(raw)
}

/// The profile to optimize with, from what `--pgo` names: a merged
/// `.profdata` as it is, or raw profiles (a `.profraw`, or a directory of
/// them) merged into `merged`.
pub fn merge_profiles(path: &Path, merged: &Path) -> Result<PathBuf, Error> {
    if !path.exists() {
        return Err(Error(format!("no profile at {}", path.display())));
    }
    if path.is_file() && path.extension().is_none_or(|x| x != "profraw") {
        return Ok(path.to_path_buf());
    }
    let raw = raw_profiles(path)?;
    let tool = find_profdata()?;
    let out = Command::new(&tool[0])
        .args(&tool[1..])
        .arg("merge")
        .arg("-o")
        .arg(merged)
        .args(&raw)
        .output()
        .map_err(|e| Error(format!("cannot run {}: {e}", tool.join(" "))))?;
    if !out.status.success() {
        return Err(Error(format!(
            "merging the profile failed ({}):\n{}",
            tool.join(" "),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(merged.to_path_buf())
}
