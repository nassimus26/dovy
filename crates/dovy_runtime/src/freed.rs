// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! With `DOVY_CHECK_LEAKS` set, a block that is freed is filled with one
//! byte and kept back for a while instead of being handed out again. A
//! program that still uses it, which only a wrong count in the compiler or
//! in the runtime can cause, then reads that byte and not another object,
//! and what it writes, a count included, is found when the block leaves:
//! the run ends with a failure.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::{Header, STRONG, pool, sys};

/// What a freed block is filled with. As a pointer it leads nowhere.
const FILL: u8 = 0xDB;
/// The count of a freed block: no reference, so that counting one more is
/// refused as for any dying object.
const COUNT: u64 = 0xDBDB << 32;
const _: () = assert!(COUNT & (STRONG | crate::ATOMIC | crate::COLOR | crate::IMMORTAL) == 0);

/// How many blocks are kept back, and the largest one.
const KEPT: usize = 4096;
const LARGEST: usize = 4096;

/// Taken around every change of the ring.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The blocks kept back; the one at `NEXT` has been for the longest.
static mut RING: [*mut u8; KEPT] = [core::ptr::null_mut(); KEPT];
static mut NEXT: usize = 0;

/// Take the freed `block`. Gives the block to free in its place: the one
/// kept back for the longest, `block` itself when it is a large one, or
/// null.
///
/// # Safety
/// `block` came from the pool, and nothing refers to it.
#[cold]
pub(crate) unsafe fn keep(block: *mut u8) -> *mut u8 {
    // SAFETY: guaranteed by the caller; `BUSY` guards the ring.
    unsafe {
        let room = pool::room(block);
        if room > LARGEST {
            return block;
        }
        core::ptr::write_bytes(block, FILL, room);
        block.cast::<u64>().write(COUNT);
        while BUSY.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        let out = RING[NEXT];
        RING[NEXT] = block;
        NEXT = (NEXT + 1) % KEPT;
        BUSY.store(false, Ordering::Release);
        if !out.is_null() {
            check(out);
        }
        out
    }
}

/// Move the block of a list to one of `size` bytes, more than it has, and
/// keep the old one back: what still points into it is found too. Null if
/// there is no memory.
///
/// # Safety
/// `old` came from the pool, and nothing else uses it.
#[cold]
pub(crate) unsafe fn grow(old: *mut u8, size: usize) -> *mut u8 {
    // SAFETY: guaranteed by the caller; `new` holds what `old` holds.
    unsafe {
        let room = pool::room(old);
        if room > LARGEST {
            return pool::realloc(old, size);
        }
        let new = pool::alloc(size);
        if new.is_null() {
            return new;
        }
        if crate::watch::sees_allocations() {
            crate::watch::allocated(new, size);
        }
        core::ptr::copy_nonoverlapping(old, new, room.min(size));
        crate::free_later(old);
        new
    }
}

/// Check every block still kept back: the program ends.
pub(crate) fn check_all() {
    // SAFETY: `each_kept` gives blocks of the ring.
    each_kept(|b| unsafe { check(b) });
}

/// Every block kept back now.
pub(crate) fn each_kept(f: impl FnMut(*mut u8)) {
    while BUSY.swap(true, Ordering::Acquire) {
        core::hint::spin_loop();
    }
    each_still_kept(f);
    BUSY.store(false, Ordering::Release);
}

/// As [`each_kept`], for one who holds `BUSY`, or while no other thread runs:
/// one that stands still may hold it.
pub(crate) fn each_still_kept(mut f: impl FnMut(*mut u8)) {
    for i in 0..KEPT {
        // SAFETY: nothing changes the ring; it holds blocks of the pool.
        let block = unsafe { (&raw const RING).cast::<*mut u8>().add(i).read() };
        if !block.is_null() {
            f(block);
        }
    }
}

/// Whether `h` is the header of a block kept back.
///
/// # Safety
/// `h` points to a header.
pub(crate) unsafe fn is_kept(h: *mut Header) -> bool {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::counts_live() && (*h).count == COUNT }
}

/// Fail if something was written into `block` since it was kept back.
///
/// # Safety
/// `block` is a block of the ring.
unsafe fn check(block: *mut u8) {
    // SAFETY: guaranteed by the caller; the block holds `room` bytes.
    unsafe {
        let rest = core::slice::from_raw_parts(block.add(8), pool::room(block) - 8);
        if block.cast::<u64>().read() != COUNT || rest.iter().any(|b| *b != FILL) {
            used();
        }
    }
}

/// The program used a block after it was freed.
#[cold]
pub(crate) fn used() -> ! {
    sys::write_stderr(b"leak check: a block was used after it was freed\n");
    sys::exit(crate::FAILURE_STATUS)
}
