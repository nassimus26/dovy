//! The members of a workspace built or checked at once (chapter 12.6).
//!
//! Each member is given to another `dovy` of the same command line, so a
//! member is built exactly as `dovy build <member>` builds it and nothing
//! of one build reaches another. What a member prints is held until the
//! members before it have printed theirs: the output reads the same
//! whatever finished first, and the same as with `--jobs 1`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

/// How many members to work on at once: what `--jobs` says, or one for
/// each processor, and never more than there are members.
pub fn jobs(asked: Option<usize>, members: usize) -> usize {
    asked.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get())).clamp(1, members.max(1))
}

/// Run this command once for each of `members`, `jobs` at a time, naming
/// each with `--member`; `header` is printed before what a member said.
/// Whether every member succeeded.
pub fn each(members: &[PathBuf], jobs: usize, header: impl Fn(&Path) -> Option<String>) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the running `dovy`: {e}"))?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // The members write to a pipe: they colour what this process would.
    let colour = crate::diag::coloured();
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<std::io::Result<Output>>>> = Mutex::new(members.iter().map(|_| None).collect());
    let told = Condvar::new();
    let mut ok = true;
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(member) = members.get(i) else { break };
                    let mut cmd = Command::new(&exe);
                    cmd.args(&args).arg("--member").arg(member).stdin(Stdio::null());
                    if colour {
                        cmd.env("CLICOLOR_FORCE", "1");
                    }
                    let out = cmd.output();
                    done.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(out);
                    told.notify_all();
                }
            });
        }
        for (i, member) in members.iter().enumerate() {
            let out = {
                let mut all = done.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(out) = all[i].take() {
                        break out;
                    }
                    all = told.wait(all).unwrap_or_else(|e| e.into_inner());
                }
            };
            if let Some(line) = header(member) {
                eprintln!("{line}");
            }
            match out {
                Ok(out) => {
                    let _ = std::io::stdout().write_all(&out.stdout);
                    let _ = std::io::stdout().flush();
                    let _ = std::io::stderr().write_all(&out.stderr);
                    ok &= out.status.success();
                }
                Err(e) => {
                    eprintln!("error: {}: cannot start `dovy`: {e}", member.display());
                    ok = false;
                }
            }
        }
    });
    Ok(ok)
}
