// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! One `dovy` at a time changes what every project shares: the downloads
//! and built C libraries of `~/.dovy/cache`, the toolchains and the tools
//! (chapter 18.10). Several run at once when the members of a workspace
//! are built together, or in two terminals; each takes the lock of
//! `~/.dovy/.lock` around the steps that may write there and gives it back
//! before compiling, which shares nothing.
//!
//! Two builds of one project at the same moment do share its build
//! directory. Each step that writes files there which another step reads
//! by name holds a lock of that directory: making the bindings of foreign
//! code, and writing the objects and linking them. Without it one build
//! links the half-written object of the other.

use std::fs::{File, TryLockError};
use std::path::Path;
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
    locked(&home.join(".lock"), &format!("using {}", home.display()))
}

/// The lock of the objects and the executable of the program `name` built
/// in `dir`, held until the file is dropped.
pub fn objects(dir: &Path, name: &str) -> Option<File> {
    locked(&dir.join(format!(".{name}.lock")), &format!("building in {}", dir.display()))
}

/// The lock of the bindings of foreign code made in `dir`, for a unit
/// whose texts may ask for some.
pub fn bindings<'a>(dir: &Path, mut texts: impl Iterator<Item = &'a str>) -> Option<File> {
    if !texts.any(|t| ["import c ", "import cpp ", "import go ", "import rust "].iter().any(|i| t.contains(i))) {
        return None;
    }
    std::fs::create_dir_all(dir).ok()?;
    locked(&dir.join(".bindings.lock"), &format!("building in {}", dir.display()))
}

fn locked(path: &Path, doing: &str) -> Option<File> {
    let file = File::options().create(true).append(true).open(path).ok()?;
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
                eprintln!("Waiting for another dovy that is {doing}");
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
