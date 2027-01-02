// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `--pgo prod.dovyrec`: a release build that follows recordings of `dovy
//! profile cpu` (chapters 20.9 and 27.3).

use std::path::{Path, PathBuf};

/// Under this share of matched samples, in percent, the build warns.
const FEW: u64 = 50;

/// The recordings that the values of `--pgo` name, files or directories of
/// `.dovyrec` files; `None` when the option names something else, of which
/// there can be only one.
pub fn recordings(values: &[String], cwd: &Path) -> Result<Option<Vec<PathBuf>>, String> {
    let mut files = Vec::new();
    let mut others = false;
    for value in values {
        let path = cwd.join(value);
        if path.is_dir() {
            let of = |ending: &str| {
                let entries = std::fs::read_dir(&path).map(|e| e.flatten().map(|e| e.path())).into_iter().flatten();
                entries.filter(|p| p.extension().is_some_and(|x| x == ending)).collect::<Vec<PathBuf>>()
            };
            let mut found = of("dovyrec");
            found.sort();
            // What `--pgo record` left is exact where samples are not.
            if of("profraw").is_empty() && !found.is_empty() {
                files.append(&mut found);
                continue;
            }
        } else if is_recording(&path) {
            files.push(path);
            continue;
        }
        others = true;
    }
    if values.len() > 1 && others {
        return Err(
            "`--pgo` is given more than once: only recordings of `dovy profile cpu` (`.dovyrec`) are merged so"
                .to_string(),
        );
    }
    Ok((!others).then_some(files))
}

/// Whether the file `path` is a recording, by its name or how it starts.
fn is_recording(path: &Path) -> bool {
    use std::io::Read as _;
    if path.extension().is_some_and(|x| x == "dovyrec") {
        return true;
    }
    let mut head = [0; 8];
    let read = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head));
    read.is_ok() && (&head == b"dovyrec " || head.starts_with(b"flight "))
}

/// The profile of `program` that `files` give together, having said how much of them it still is.
pub fn sampled(program: &dovy_mir::Program, files: &[PathBuf]) -> Result<dovy_codegen_llvm::Mapped, String> {
    let mut all = dovy_codegen_llvm::Recording::default();
    for file in files {
        let bytes = std::fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        all.add(&String::from_utf8_lossy(&bytes), &file.display().to_string()).map_err(|e| e.to_string())?;
    }
    let mapped = dovy_codegen_llvm::map(program, &all);
    let share = mapped.matched * 100 / mapped.samples.max(1);
    let from = if files.len() == 1 { "1 recording".to_string() } else { format!("{} recordings", files.len()) };
    if mapped.matched == 0 {
        return Err(format!(
            "none of the {} samples of {from} are of functions and lines of this program: is it a recording of another one?",
            mapped.samples
        ));
    }
    eprintln!("pgo: {share}% of the samples matched ({} of {}, {from})", mapped.matched, mapped.samples);
    if share < FEW {
        eprintln!(
            "warning: the sources have changed much since the recording, or it is of another program; the rest is optimized without a profile: record it again with `dovy profile cpu`"
        );
    }
    Ok(mapped)
}
