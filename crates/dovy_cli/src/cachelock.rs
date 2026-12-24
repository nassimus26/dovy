// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! One `dovy` at a time changes what every project shares: the downloads
//! and built C libraries of `~/.dovy/cache`, the toolchains and the tools
//! (chapter 18.10). Several run at once when the members of a workspace
//! are built together, or in two terminals; each takes the lock of
//! `~/.dovy/.lock` around the steps that may write there and gives it back
//! before compiling, which shares nothing.

use std::fs::{File, TryLockError};
use std::sync::Mutex;

/// The lock file while it is held, and how many holders this process has:
/// a step that holds the lock may call another that asks for it.
static HELD: Mutex<(Option<File>, usize)> = Mutex::new((None, 0));

/// The lock, held until this is dropped.
pub struct Held;

/// Wait for the lock and hold it. Where the directory cannot be written,
/// or the system has no file locks, the step goes on without one, as it
/// did before there was a lock.
pub fn hold() -> Held {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if held.1 == 0 {
        held.0 = taken();
    }
    held.1 += 1;
    Held
}

fn taken() -> Option<File> {
    let home = dovy_pkg::resolve::dovy_home();
    std::fs::create_dir_all(&home).ok()?;
    let file = File::options().create(true).append(true).open(home.join(".lock")).ok()?;
    // Most holders are done in a moment, as when the members of a
    // workspace start together: only a longer wait is worth a line.
    let asked = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(TryLockError::WouldBlock) if asked.elapsed() < QUIET => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => {
                eprintln!("Waiting for another dovy that is using {}", home.display());
                return file.lock().ok().map(|()| file);
            }
            Err(TryLockError::Error(_)) => return None,
        }
    }
}

/// How long a wait for the lock says nothing.
const QUIET: std::time::Duration = std::time::Duration::from_secs(1);

impl Drop for Held {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        held.1 -= 1;
        if held.1 == 0 {
            // Closing the file gives the lock back.
            held.0 = None;
        }
    }
}
