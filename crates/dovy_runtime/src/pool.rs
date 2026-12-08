// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Small heap blocks kept by each worker thread for reuse (chapter 10.4).
//!
//! A program that builds and drops many small objects, a tree for
//! example, frees blocks in bursts far larger than the C library's own
//! per-thread cache holds, and each block past it goes through the
//! allocator's general path. Each worker keeps the small blocks it frees
//! on a list per size, sixteen bytes apart, up to a budget of bytes, and
//! takes new blocks from there first. The blocks still come from `malloc`
//! and can go back to `free` from any thread, so nothing else changes:
//! a block a fiber allocated on one thread and freed on another simply
//! joins that thread's lists.

use crate::sys;

/// Blocks of up to this many bytes are kept.
const LARGEST: usize = 256;
const STEP: usize = 16;
const CLASSES: usize = LARGEST / STEP + 1;
/// What one thread keeps at most, in bytes.
const BUDGET: usize = 16 << 20;

pub(crate) struct Pool {
    /// Per size class, a list of free blocks linked through their first
    /// word.
    heads: [*mut u8; CLASSES],
    bytes: usize,
}

impl Pool {
    pub(crate) const fn new() -> Self {
        Pool { heads: [core::ptr::null_mut(); CLASSES], bytes: 0 }
    }
}

/// A block of at least `size` bytes.
#[inline]
pub(crate) fn alloc(size: usize) -> *mut u8 {
    if size <= LARGEST {
        let pool = crate::fiber::pool();
        if !pool.is_null() {
            let class = size.div_ceil(STEP).max(1);
            // SAFETY: this thread's own pool; the blocks on its lists
            // are free and at least `class * STEP` bytes long.
            unsafe {
                let head = (*pool).heads[class];
                if !head.is_null() {
                    (*pool).heads[class] = head.cast::<*mut u8>().read();
                    (*pool).bytes -= class * STEP;
                    return head;
                }
            }
        }
    }
    sys::alloc(size)
}

/// Give back a block that `alloc` made.
///
/// # Safety
/// `p` came from `alloc` and nothing uses it any more.
#[inline]
pub(crate) unsafe fn dealloc(p: *mut u8) {
    // SAFETY: guaranteed by the caller; the pool is this thread's own.
    unsafe { dealloc_in(crate::fiber::pool(), p) }
}

/// `dealloc` with this thread's pool, or null, already looked up: a
/// destruction frees many blocks and looks the pool up once.
///
/// # Safety
/// As for `dealloc`; `pool` is null or `crate::fiber::pool()`.
#[inline]
pub(crate) unsafe fn dealloc_in(pool: *mut Pool, p: *mut u8) {
    if !pool.is_null() {
        // SAFETY: `p` is a live `malloc` block.
        let usable = unsafe { sys::usable_size(p) };
        if usable <= LARGEST + STEP - 1 {
            let class = (usable / STEP).min(CLASSES - 1);
            // SAFETY: this thread's own pool.
            unsafe {
                if class > 0 && (*pool).bytes + class * STEP <= BUDGET {
                    p.cast::<*mut u8>().write((*pool).heads[class]);
                    (*pool).heads[class] = p;
                    (*pool).bytes += class * STEP;
                    return;
                }
            }
        }
    }
    // SAFETY: guaranteed by the caller.
    unsafe { sys::dealloc(p) }
}
