// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the bridge of a program's Rust crates asks for (chapter 15.4):
//! memory of the program's own heap, and random bytes.

use crate::{blocks, host};

/// A block of `size` bytes, aligned to 16, which C's `free` gives back.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rust_malloc(size: usize) -> usize {
    blocks::alloc(size.max(1))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rust_realloc(p: usize, size: usize) -> usize {
    if p == 0 { dovy_rust_malloc(size) } else { blocks::realloc(p, size.max(1)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rust_free(p: usize) {
    if p != 0 {
        blocks::free(p)
    }
}

/// Fill `len` bytes at random.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rust_random(to: *mut u8, len: usize) {
    // SAFETY: the caller's own bytes.
    host::random(unsafe { core::slice::from_raw_parts_mut(to, len) });
}

/// What the native runtime counts, to tell a wait for another thread from
/// a deadlock: there are no others here.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_external(_: i64) {}
