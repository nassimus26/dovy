// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy fmt` (chapter 18.3): one style, no options.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::Failure;

#[derive(clap::Args)]
pub struct FmtArgs {
    /// Files or directories; the default is the project's `src/` and
    /// `tests/`.
    pub paths: Vec<PathBuf>,
    /// Change nothing: list the files that are not formatted, and fail if
    /// there are any.
    #[arg(long)]
    pub check: bool,
}

pub fn run(args: &FmtArgs) -> Result<ExitCode, Failure> {
    let roots = if args.paths.is_empty() {
        let root = crate::project::find_root(Path::new("."))?;
        vec![root.join("src"), root.join("tests"), root.join("benches")]
    } else {
        args.paths.clone()
    };
    let mut files = Vec::new();
    for r in &roots {
        if r.is_dir() {
            collect(r, &mut files)?;
        } else if r.exists() || !args.paths.is_empty() {
            files.push(r.clone());
        }
    }
    files.sort();
    let mut unformatted = Vec::new();
    let mut errors = 0;
    for f in &files {
        let text = std::fs::read_to_string(f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        // A file outside every project may be a script, with statements
        // at its top (18.7): it is formatted as one when it is not a file
        // of declarations.
        let mut formatted = dovy_syntax::format::format(&text);
        if formatted.is_err() && crate::project::find_root(f).is_err() {
            formatted = dovy_syntax::format::format_snippet(&text);
        }
        match formatted {
            Ok(out) if out == text => {}
            Ok(out) => {
                unformatted.push(f.display().to_string());
                if !args.check {
                    std::fs::write(f, out).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
                }
            }
            Err(e) => {
                eprintln!("error: {}: {e}", f.display());
                errors += 1;
            }
        }
    }
    if args.check {
        for f in &unformatted {
            println!("{f}");
        }
        if !unformatted.is_empty() {
            eprintln!("{} file{} not formatted; run `dovy fmt`", unformatted.len(), plural(unformatted.len()));
        }
    } else if !unformatted.is_empty() {
        eprintln!("Formatted {} file{}", unformatted.len(), plural(unformatted.len()));
    }
    Ok(if errors > 0 || (args.check && !unformatted.is_empty()) { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for e in entries.filter_map(Result::ok) {
        let p = e.path();
        let hidden = e.file_name().to_string_lossy().starts_with('.');
        if p.is_dir() && !hidden {
            collect(&p, out)?;
        } else if p.extension().is_some_and(|x| x == "dovy") {
            out.push(p);
        }
    }
    Ok(())
}
