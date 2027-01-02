// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The query `object(instance)` of chapter 21.3 for dev builds: the
//! machine code of each function, kept between builds on disk.
//!
//! The key is Cranelift's own hash of the function's IR (with the names it
//! calls and the data it reads made relative, so the same body keeps its
//! key when unrelated items are added) and of the target and its flags.
//! The IR is everything the machine code is made from, so a function is
//! reused exactly when compiling it again would give the same code: no
//! dependency has to be tracked by hand. Building the IR is cheap; what
//! is saved is instruction selection, register allocation and emission,
//! most of a dev build's code generation.
//!
//! Each entry is a file named by its key, in a directory per compiler
//! build, since the format of an entry is Cranelift's and may change with
//! the compiler. Entries are touched when used, and the least recently
//! used are removed when the cache grows past its limit.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use cranelift_codegen::incremental_cache::CacheKvStore;

/// The size the cache is kept under.
pub const LIMIT_BYTES: u64 = 512 << 20;

pub struct DiskCache {
    dir: PathBuf,
    pub hits: usize,
    pub misses: usize,
}

impl DiskCache {
    /// The cache under `root`, for the running compiler; `None` when it
    /// cannot be created (the build then compiles everything).
    pub fn open(root: &Path) -> Option<DiskCache> {
        let dir = root.join(compiler_build());
        std::fs::create_dir_all(&dir).ok()?;
        Some(DiskCache { dir, hits: 0, misses: 0 })
    }

    fn path(&self, key: &[u8]) -> PathBuf {
        let name: String = key.iter().map(|b| format!("{b:02x}")).collect();
        self.dir.join(name)
    }
}

impl CacheKvStore for DiskCache {
    fn get(&self, key: &[u8]) -> Option<Cow<'_, [u8]>> {
        let path = self.path(key);
        let bytes = std::fs::read(&path).ok()?;
        // Mark it used, for `prune`.
        if let Ok(f) = std::fs::File::options().append(true).open(&path) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        Some(Cow::Owned(bytes))
    }

    fn insert(&mut self, key: &[u8], val: Vec<u8>) {
        // Written beside, then renamed: a build that stops half-way, or
        // another build at the same time, never leaves half an entry.
        let path = self.path(key);
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, val).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// A name for the running compiler's build: entries written by another
/// build of the compiler are not read.
fn compiler_build() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut h);
    if let Some(meta) = std::env::current_exe().ok().and_then(|e| std::fs::metadata(e).ok()) {
        meta.len().hash(&mut h);
        if let Ok(t) = meta.modified() {
            t.hash(&mut h);
        }
    }
    format!("cranelift-{:016x}", h.finish())
}

/// Keep the cache under `root` below `limit` bytes, removing the least
/// recently used entries first, of every compiler build.
pub fn prune(root: &Path, limit: u64) {
    let mut entries = Vec::new();
    let Ok(dirs) = std::fs::read_dir(root) else { return };
    for dir in dirs.flatten() {
        let Ok(files) = std::fs::read_dir(dir.path()) else { continue };
        for f in files.flatten() {
            if let Ok(meta) = f.metadata() {
                let used = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                entries.push((used, meta.len(), f.path()));
            }
        }
    }
    let mut total: u64 = entries.iter().map(|e| e.1).sum();
    if total <= limit {
        return;
    }
    entries.sort();
    for (_, size, path) in entries {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
    // Directories of other compiler builds that are now empty.
    if let Ok(dirs) = std::fs::read_dir(root) {
        for dir in dirs.flatten() {
            let _ = std::fs::remove_dir(dir.path());
        }
    }
}
