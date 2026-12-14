// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `DOVY_CHECK_LEAKS=list`: the leak check also keeps every live block's
//! address, and lists the blocks still allocated at the end: their count
//! word, their type information, the type's drop function (a symbol of
//! the program, which `atos`, `addr2line` or a debugger names) and what
//! they hold. Slow, for finding what a leak report counts.

use core::sync::atomic::{AtomicBool, Ordering};

/// Whether blocks are listed, read once at start-up.
static LISTING: AtomicBool = AtomicBool::new(false);
/// Taken around every change of the table.
static BUSY: AtomicBool = AtomicBool::new(false);
/// An open-addressing table of block addresses: 0 is free, 1 a removed
/// entry.
static mut TABLE: *mut usize = core::ptr::null_mut();
static mut CAP: usize = 0;
/// Entries in use, removed ones included.
static mut USED: usize = 0;

pub(crate) fn start() {
    LISTING.store(crate::sys::env_value(b"DOVY_CHECK_LEAKS\0") == Some(b"list"), Ordering::Relaxed);
}

#[inline]
pub(crate) fn listing() -> bool {
    LISTING.load(Ordering::Relaxed)
}

fn lock() {
    while BUSY.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
}

fn unlock() {
    BUSY.store(false, Ordering::Release);
}

fn slot_of(p: usize, cap: usize) -> usize {
    (p >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) % cap
}

/// Grow the table when it is over half full. `BUSY` held.
unsafe fn grow() {
    // SAFETY: `BUSY` is held; the table is ours.
    unsafe {
        if USED * 2 < CAP {
            return;
        }
        let (old, old_cap) = (TABLE, CAP);
        let cap = (old_cap * 2).max(1 << 16);
        let table = crate::raw_alloc(cap * 8).cast::<usize>();
        core::ptr::write_bytes(table, 0, cap);
        let mut used = 0;
        for i in 0..old_cap {
            let p = *old.add(i);
            if p > 1 {
                let mut s = slot_of(p, cap);
                while *table.add(s) != 0 {
                    s = (s + 1) % cap;
                }
                *table.add(s) = p;
                used += 1;
            }
        }
        if !old.is_null() {
            crate::raw_free(old.cast());
        }
        TABLE = table;
        CAP = cap;
        USED = used;
    }
}

/// A block was allocated at `p`.
pub(crate) fn add(p: *mut u8) {
    lock();
    // SAFETY: `BUSY` is held.
    unsafe {
        grow();
        let mut s = slot_of(p as usize, CAP);
        while *TABLE.add(s) > 1 {
            s = (s + 1) % CAP;
        }
        if *TABLE.add(s) == 0 {
            USED += 1;
        }
        *TABLE.add(s) = p as usize;
    }
    unlock();
}

/// The block at `p` was freed.
pub(crate) fn remove(p: *mut u8) {
    lock();
    // SAFETY: `BUSY` is held.
    unsafe {
        if CAP > 0 {
            let mut s = slot_of(p as usize, CAP);
            while *TABLE.add(s) != 0 {
                if *TABLE.add(s) == p as usize {
                    *TABLE.add(s) = 1;
                    break;
                }
                s = (s + 1) % CAP;
            }
        }
    }
    unlock();
}

/// The block at `old` moved to `new`.
pub(crate) fn moved(old: *mut u8, new: *mut u8) {
    if old != new {
        remove(old);
        add(new);
    }
}

/// Write the blocks still allocated to the standard error.
pub(crate) fn report() {
    use core::fmt::Write;
    lock();
    let mut line = [0u8; 1024];
    let anchor = crate::dovy_rt_alloc as usize;
    let mut f = crate::Filler(&mut line, 0);
    let _ = writeln!(f, "leak check: dovy_rt_alloc is at {anchor:#x}");
    let n = f.1;
    crate::sys::write_stderr(&line[..n]);
    // SAFETY: `BUSY` is held; every listed block is live.
    unsafe {
        for i in 0..CAP {
            let p = *TABLE.add(i);
            if p <= 1 {
                continue;
            }
            let h = p as *const crate::Header;
            let info = (*h).info;
            let drop = if info.is_null() { 0 } else { (*info).drop.map_or(0, |d| d as usize) };
            let mut f = crate::Filler(&mut line, 0);
            let _ = write!(f, "leak check: block {p:#x} count {:#x} info {info:p} drop {drop:#x} bytes", (*h).count);
            // What the block holds past its header, up to 256 bytes: the
            // addresses in it show what it refers to.
            let room = crate::pool::room(p as *mut u8).clamp(16, 16 + 256);
            let bytes = core::slice::from_raw_parts((p as *const u8).add(16), room - 16);
            for b in bytes {
                let _ = write!(f, " {b:02x}");
            }
            let _ = writeln!(f);
            let n = f.1;
            crate::sys::write_stderr(&line[..n]);
        }
    }
    unlock();
}
