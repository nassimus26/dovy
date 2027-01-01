// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The builds `dovy run FILE.dovy` keeps (chapter 18.7): a single file is
//! built in a directory of the process that runs it, which is removed
//! when the program ends, so its executable is copied to the cache, with
//! the fingerprint of what it was built from (chapter 18.10). The next
//! run of the same file, unchanged, with the same options, by the same
//! compiler, starts that executable without checking or building
//! anything.
//!
//! - One build is kept for each script, by its path: a change replaces
//!   it. A build that gave warnings is not kept, so that they show again.
//! - The executable is put in place by a rename, so a run that starts
//!   meanwhile finds the old one or the new one, whole.
//! - Builds not used for `UNUSED` are removed when another is kept, and
//!   `dovy cache clean` removes them all.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::BuildArgs;
use crate::fingerprint::Stamp;
use crate::project::Unit;

/// How long a kept build may go unused before it is removed.
const UNUSED: Duration = Duration::from_secs(30 * 24 * 3600);

/// How old the record of a build's last use may get before a run writes
/// it again: a run a day, not each run.
const USED: Duration = Duration::from_secs(24 * 3600);

/// Where the build of a script is kept, and what it must be built from.
pub struct Kept {
    pub exe: PathBuf,
    stamp: Stamp,
    record: PathBuf,
}

/// Where `dovy run` keeps the build of `unit` with `args`, when `unit` is
/// a single file and its build can be told by a fingerprint.
pub fn kept(args: &BuildArgs, unit: &Unit) -> Option<Kept> {
    if unit.root.is_some() {
        return None;
    }
    let script = unit.files.iter().find(|f| f.script)?;
    let id = dovy_pkg::hex_digest(script.path.display().to_string().as_bytes());
    let dir = dovy_pkg::resolve::dovy_home().join("cache").join("scripts").join(&id[..32]);
    let exe = dir.join(crate::project::exe_name(&unit.name, crate::targets::current()));
    let record = dir.join("fingerprint");
    let stamp = crate::fingerprint::of(args, unit, &exe)?.recorded_at(record.clone());
    Some(Kept { exe, stamp, record })
}

impl Kept {
    /// Whether the build kept is the build asked for.
    pub fn fresh(&self) -> bool {
        if !self.stamp.fresh(&self.exe) {
            return false;
        }
        // Say now and then that it is still used.
        let old = std::fs::metadata(&self.record).and_then(|m| m.modified()).ok();
        if old.and_then(|at| at.elapsed().ok()).is_some_and(|age| age > USED)
            && let Ok(file) = std::fs::File::options().write(true).open(&self.record)
        {
            let _ = file.set_modified(SystemTime::now());
        }
        true
    }

    /// Keep the executable just built at `built`. Nothing is kept when
    /// the cache cannot be written: the next run builds again.
    pub fn keep(&self, built: &Path) {
        let Some(dir) = self.exe.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let name = self.exe.file_name().unwrap_or_default().to_string_lossy();
        let fresh = dir.join(format!("{name}.{}", std::process::id()));
        if std::fs::copy(built, &fresh).is_ok() && std::fs::rename(&fresh, &self.exe).is_ok() {
            self.stamp.write(&self.exe);
            if let Some(all) = dir.parent() {
                sweep(all, dir);
            }
        } else {
            let _ = std::fs::remove_file(&fresh);
        }
    }
}

/// Remove the builds under `all` not used for `UNUSED`, except `keep`.
fn sweep(all: &Path, keep: &Path) {
    for entry in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let dir = entry.path();
        if dir == keep {
            continue;
        }
        let used = std::fs::metadata(dir.join("fingerprint")).and_then(|m| m.modified()).ok();
        if used.and_then(|at| at.elapsed().ok()).is_none_or(|age| age > UNUSED) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
