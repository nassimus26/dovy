// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The members of a workspace built or checked at once (chapter 12.6).
//!
//! Each member is given to another `dovy` of the same command line, so a
//! member is built exactly as `dovy build <member>` builds it and nothing
//! of one build reaches another. What a member prints is held until the
//! members before it have ended, and passed on as it comes from then on:
//! the output reads the same whatever finished first, and the same as
//! with `--jobs 1`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

/// How many members to work on at once: what `--jobs` says, or one for
/// each processor, and never more than there are members.
pub fn jobs(asked: Option<usize>, members: usize) -> usize {
    asked.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get())).clamp(1, members.max(1))
}

/// Names the directory of the turns, and the place of a member among
/// the members, for a step the members take one after the other, in
/// their order, while the rest of their work is done at once: member `i`
/// may take the step once the files `0` to `i - 1` are in the directory,
/// and file `i` is put there when the `dovy` of member `i` has ended,
/// whether or not it came to the step.
pub const TURNS: &str = "DOVY_MEMBER_TURNS";
pub const TURN: &str = "DOVY_MEMBER_TURN";

/// The file of the turns' directory that the `dovy` giving turns keeps
/// locked for as long as it runs.
const ALIVE: &str = "alive";

/// The directory `dir` made ready for turns; what is returned is kept
/// for as long as turns are given.
pub fn give_turns(dir: &Path) -> Result<std::fs::File, String> {
    let problem = |e: std::io::Error| format!("cannot create {}: {e}", dir.display());
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(problem)?;
    let alive = std::fs::File::create(dir.join(ALIVE)).map_err(problem)?;
    // Where the system has no file locks, a member cannot tell that
    // this `dovy` was stopped, and waits as long as the directory is there.
    let _ = alive.lock();
    Ok(alive)
}

/// Wait for the turn of this `dovy`, when it works on a member for a
/// `dovy` that gives turns. Whether to go on: not when that `dovy` has
/// been stopped, since nothing reads what this one would say.
pub fn await_turn() -> bool {
    let (Some(dir), Some(at)) =
        (std::env::var_os(TURNS), std::env::var(TURN).ok().and_then(|n| n.parse::<usize>().ok()))
    else {
        return true;
    };
    let dir = PathBuf::from(dir);
    let (mut before, mut waited) = (0, 0u32);
    while before < at {
        if dir.join(before.to_string()).exists() {
            before += 1;
            continue;
        }
        waited += 1;
        if waited.is_multiple_of(50) {
            match std::fs::File::open(dir.join(ALIVE)) {
                Ok(alive) if alive.try_lock_shared().is_ok() => return false,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

/// What a member has said that was not passed on yet, and how it ended
/// once it has: whether it succeeded, or why it could not be started.
#[derive(Default)]
struct Said {
    out: Vec<u8>,
    err: Vec<u8>,
    ended: Option<Result<bool, String>>,
}

/// Read `pipe` to its end into the place `at` gives.
fn keep(
    pipe: Option<impl std::io::Read>,
    said: &Mutex<Vec<Said>>,
    told: &Condvar,
    at: impl Fn(&mut Vec<Said>) -> &mut Vec<u8>,
) {
    let Some(mut pipe) = pipe else { return };
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                at(&mut said.lock().unwrap_or_else(|e| e.into_inner())).extend_from_slice(&chunk[..n]);
                told.notify_all();
            }
        }
    }
}

/// Run this command once for each of `members`, `jobs` at a time, naming
/// each with `--member`, with turns in the directory `turns` if one is
/// given; `header` is printed before what a member said.
/// Whether every member succeeded.
pub fn each(
    members: &[PathBuf],
    jobs: usize,
    turns: Option<&Path>,
    header: impl Fn(&Path) -> Option<String>,
) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the running `dovy`: {e}"))?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // The members write to a pipe: they colour what this process would.
    let colour = crate::diag::coloured();
    let next = AtomicUsize::new(0);
    let said: Mutex<Vec<Said>> = Mutex::new(members.iter().map(|_| Said::default()).collect());
    let told = Condvar::new();
    let starting = Mutex::new(());
    let mut ok = true;
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(member) = members.get(i) else { break };
                    let mut cmd = Command::new(&exe);
                    cmd.args(&args).arg("--member").arg(member).stdin(Stdio::null());
                    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
                    if let Some(dir) = turns {
                        cmd.env(TURNS, dir).env(TURN, i.to_string());
                    }
                    if colour {
                        cmd.env("CLICOLOR_FORCE", "1");
                    }
                    // One at a time: macOS makes a pipe, then marks it as not
                    // for children. A member started in between would hold
                    // the end of another's pipe open, and wait for its turn
                    // while this `dovy` waits for that pipe to end.
                    let started = {
                        let _one = starting.lock().unwrap_or_else(|e| e.into_inner());
                        cmd.spawn()
                    };
                    let ended = match started {
                        Ok(mut child) => {
                            let (out, err) = (child.stdout.take(), child.stderr.take());
                            // What the member says is kept as it comes, so
                            // that it never waits to be read.
                            std::thread::scope(|pipes| {
                                pipes.spawn(|| keep(out, &said, &told, |s| &mut s[i].out));
                                keep(err, &said, &told, |s| &mut s[i].err);
                            });
                            child.wait().map(|status| status.success()).map_err(|e| e.to_string())
                        }
                        Err(e) => Err(e.to_string()),
                    };
                    if let Some(dir) = turns {
                        let _ = std::fs::write(dir.join(i.to_string()), "");
                    }
                    said.lock().unwrap_or_else(|e| e.into_inner())[i].ended = Some(ended);
                    told.notify_all();
                }
            });
        }
        // The member whose turn it is to be heard is heard as it speaks.
        for (i, member) in members.iter().enumerate() {
            if let Some(line) = header(member) {
                eprintln!("{line}");
            }
            loop {
                let (out, err, ended) = {
                    let mut all = said.lock().unwrap_or_else(|e| e.into_inner());
                    while all[i].out.is_empty() && all[i].err.is_empty() && all[i].ended.is_none() {
                        all = told.wait(all).unwrap_or_else(|e| e.into_inner());
                    }
                    let one = &mut all[i];
                    (std::mem::take(&mut one.out), std::mem::take(&mut one.err), one.ended.take())
                };
                let _ = std::io::stdout().write_all(&out);
                let _ = std::io::stdout().flush();
                let _ = std::io::stderr().write_all(&err);
                match ended {
                    None => {}
                    Some(Ok(success)) => {
                        ok &= success;
                        break;
                    }
                    Some(Err(e)) => {
                        eprintln!("error: {}: cannot start `dovy`: {e}", member.display());
                        ok = false;
                        break;
                    }
                }
            }
        }
    });
    Ok(ok)
}
