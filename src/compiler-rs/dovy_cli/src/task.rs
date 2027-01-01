// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy task` (chapter 18.1): the commands a project names under
//! `[tasks]` in `dovy.toml`.
//!
//! - A task is a `dovy` command: `dev = "run --watch"` makes `dovy task
//!   dev` run `dovy run --watch`.
//! - The manifests from the working directory up are read, the nearest
//!   first, so a member of a workspace has its own tasks and those of
//!   the workspace. A task runs in the directory of the manifest that
//!   declares it.
//! - A task may run another (`ci = "task check-all"`); one that comes
//!   back to itself is refused.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The tasks running now, outermost first, for the tasks they start.
const CHAIN: &str = "DOVY_TASK_CHAIN";

/// A manifest's directory and its tasks.
type Declared = (PathBuf, Vec<(String, Vec<String>)>);

/// The manifests from `from` up that declare tasks, the nearest first.
fn declared(from: &Path) -> Result<Vec<Declared>, String> {
    let mut found = Vec::new();
    let mut any = false;
    for dir in from.ancestors() {
        let manifest = dir.join("dovy.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
        any = true;
        let tasks = dovy_pkg::manifest::tasks(&text).map_err(|e| format!("{}: {e}", manifest.display()))?;
        if !tasks.is_empty() {
            found.push((dir.to_path_buf(), tasks));
        }
    }
    if !any {
        return Err(format!(
            "no dovy.toml in {} or above it; tasks are declared under `[tasks]` in a project's dovy.toml",
            from.display()
        ));
    }
    Ok(found)
}

/// `dovy task`: every task with its command. `dovy task NAME [-- ARGS]`:
/// run it, with `ARGS` after its own words.
pub fn run(name: Option<&str>, args: &[String]) -> Result<ExitCode, String> {
    let here = std::env::current_dir().map_err(|e| format!("cannot tell the working directory: {e}"))?;
    let found = declared(&here)?;
    let Some(name) = name else {
        // A nearer manifest's task hides one of the same name above it.
        let mut shown: Vec<(&str, String)> = Vec::new();
        for (_, tasks) in &found {
            for (task, words) in tasks {
                if !shown.iter().any(|(n, _)| n == task) {
                    shown.push((task, words.join(" ")));
                }
            }
        }
        if shown.is_empty() {
            eprintln!("no tasks: declare them under `[tasks]` in dovy.toml, like `dev = \"run --watch\"`");
            return Ok(ExitCode::SUCCESS);
        }
        shown.sort();
        let width = shown.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
        for (task, command) in shown {
            println!("{task:width$}  dovy {command}");
        }
        return Ok(ExitCode::SUCCESS);
    };
    let Some((dir, words)) =
        found.iter().find_map(|(dir, tasks)| tasks.iter().find(|(n, _)| n == name).map(|(_, w)| (dir, w)))
    else {
        let mut names: Vec<&str> = found.iter().flat_map(|(_, tasks)| tasks.iter().map(|(n, _)| n.as_str())).collect();
        names.sort();
        names.dedup();
        return Err(if names.is_empty() {
            format!("no task `{name}`: dovy.toml declares no tasks; add `{name} = \"...\"` under `[tasks]`")
        } else {
            format!("no task `{name}`; the tasks are: {}", names.join(", "))
        });
    };
    let chain = std::env::var(CHAIN).unwrap_or_default();
    let mut running: Vec<&str> = chain.split(',').filter(|n| !n.is_empty()).collect();
    if running.contains(&name) {
        running.push(name);
        return Err(format!("the task `{name}` runs itself: {}", running.join(" → ")));
    }
    running.push(name);
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the running `dovy`: {e}"))?;
    let status = std::process::Command::new(&exe)
        .args(words)
        .args(args)
        .current_dir(dir)
        .env(CHAIN, running.join(","))
        .status()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    Ok(match status.code() {
        Some(code) => ExitCode::from(code as u8),
        None => ExitCode::from(1),
    })
}
