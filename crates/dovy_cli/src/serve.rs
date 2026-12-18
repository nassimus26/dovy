// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy serve` (chapter 31.11): serves a folder of `.dovy` pages next to
//! HTML and CSS, as shared hosting serves PHP. The server is `dovy-serve`,
//! a Dovy program (`hosting/serve`) shipped beside `dovy`; this command
//! finds it and runs it with the same arguments.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

const NAME: &str = if cfg!(windows) { "dovy-serve.exe" } else { "dovy-serve" };

/// Where `dovy-serve` is: `DOVY_SERVE`, beside this `dovy`, or on `PATH`.
fn find() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DOVY_SERVE") {
        return Some(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        let beside = exe.with_file_name(NAME);
        if beside.is_file() {
            return Some(beside);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(NAME)).find(|p| p.is_file())
}

pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(server) = find() else {
        return Err(format!(
            "`dovy serve` runs `{NAME}`, which is not beside `dovy` nor on PATH: it ships in the release archives, \
             or build it with `dovy build --release hosting/serve -o {NAME}` (or set DOVY_SERVE to its path)"
        ));
    };
    let status =
        Command::new(&server).args(args).status().map_err(|e| format!("cannot run {}: {e}", server.display()))?;
    Ok(ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8))
}
