// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The commands that are Dovy programs of their own, shipped beside `dovy`
//! and run with the same arguments: `dovy serve` (chapter 31.11), which
//! serves a folder of `.dovy` pages as shared hosting serves PHP, is
//! `dovy-serve` (`hosting/serve`); `dovy monitor` and `dovy profile`
//! (chapters 20.6 and 20.9) are `dovy-monitor` (`tools/monitor`).

use std::path::PathBuf;
use std::process::{Command, ExitCode};

/// Where the program `name` is: the file the variable `named` gives,
/// beside this `dovy`, or on `PATH`.
fn find(name: &str, named: &str) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(named) {
        return Some(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        let beside = exe.with_file_name(name);
        if beside.is_file() {
            return Some(beside);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Where the program `name` is, whose source is `source`, for `dovy
/// command`; or what to do about it.
fn located(command: &str, name: &str, source: &str, named: &str) -> Result<PathBuf, String> {
    let name = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    find(&name, named).ok_or_else(|| {
        format!(
            "`dovy {command}` runs `{name}`, which is not beside `dovy` nor on PATH: it ships in the release archives, \
             or build it with `dovy build --release {source} -o {name}` (or set {named} to its path)"
        )
    })
}

/// The recorder of `dovy profile`, for `dovy dap`.
pub fn recorder() -> Result<PathBuf, String> {
    located("profile", "dovy-monitor", "tools/monitor", "DOVY_MONITOR")
}

/// Run the program `name`, whose source is `source`, for `dovy command`.
fn start(command: &str, name: &str, source: &str, named: &str, args: &[&str]) -> Result<ExitCode, String> {
    let program = located(command, name, source, named)?;
    let mut command = Command::new(&program);
    command.args(args);
    // It takes the place of `dovy`: a signal sent to this process is then
    // its own to answer, as `dovy profile` does by writing its recording.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = command.exec();
        Err(format!("cannot run {}: {e}", program.display()))
    }
    #[cfg(not(unix))]
    {
        // Ctrl-C reaches both: this process leaves the answer to the other.
        #[cfg(windows)]
        {
            unsafe extern "system" fn left_to_it(kind: u32) -> i32 {
                i32::from(kind <= 1)
            }
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
            }
            // SAFETY: a handler that lives as long as the program.
            unsafe { SetConsoleCtrlHandler(left_to_it, 1) };
        }
        let status = command.status().map_err(|e| format!("cannot run {}: {e}", program.display()))?;
        Ok(ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8))
    }
}

pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    start("serve", "dovy-serve", "hosting/serve", "DOVY_SERVE", &args)
}

/// `dovy monitor` and `dovy profile`, which `command` says.
pub fn monitor(command: &str, args: &[String]) -> Result<ExitCode, String> {
    let args: Vec<&str> = std::iter::once(command).chain(args.iter().map(String::as_str)).collect();
    start(command, "dovy-monitor", "tools/monitor", "DOVY_MONITOR", &args)
}

/// Draw the page of a recording, `dovy profile export`; whether
/// `dovy-monitor` is there and did.
pub fn page(recording: &std::path::Path, page: &std::path::Path) -> bool {
    let name = if cfg!(windows) { "dovy-monitor.exe" } else { "dovy-monitor" };
    let Some(program) = find(name, "DOVY_MONITOR") else { return false };
    let mut command = Command::new(program);
    command.args(["profile", "export"]).arg(recording).args(["--format", "html", "-o"]).arg(page);
    command.output().is_ok_and(|o| o.status.success())
}
