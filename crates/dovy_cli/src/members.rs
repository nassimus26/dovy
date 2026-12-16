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
                    if let Some(dir) = turns {
                        cmd.env(TURNS, dir).env(TURN, i.to_string());
                    }
                    if colour {
                        cmd.env("CLICOLOR_FORCE", "1");
                    }
                    let out = cmd.output();
                    if let Some(dir) = turns {
                        let _ = std::fs::write(dir.join(i.to_string()), "");
                    }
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
