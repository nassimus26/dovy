// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dependencies (chapter 12.4): the manifest's `[dependencies]`, version
//! requirements, resolution, the lock file, the cache and the Git client.

pub mod archive;
pub mod features;
pub mod git;
pub mod http;
pub mod lock;
pub mod manifest;
pub mod registry;
pub mod resolve;
pub mod version;
pub mod workspace;

use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes`, in lowercase hexadecimal.
pub fn hex_digest(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    d.iter().map(|b| format!("{b:02x}")).collect()
}
