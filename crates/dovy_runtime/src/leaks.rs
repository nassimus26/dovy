// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `DOVY_CHECK_LEAKS=list`: the leak check also keeps every live block's
//! address, and lists the blocks still allocated at the end: their count
//! word, their type information, the type's drop function (a symbol of
//! the program, which `atos`, `addr2line` or a debugger names) and what
//! they hold. Slow, for finding what a leak report counts. For blocks
//! counted atomically (shared between threads), the last places that
//! retained them are listed too, and for every block where it was
//! allocated: return addresses, from the frame records.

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
/// Beside each entry of the table, where the block was allocated (six
/// return addresses) and last retained (the two latest retains, three
/// return addresses each).
const MADE: usize = 6;
const SITES: usize = MADE + 6;
static mut WHERE: *mut usize = core::ptr::null_mut();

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
        let sites = crate::raw_alloc(cap * 8 * SITES).cast::<usize>();
        core::ptr::write_bytes(sites, 0, cap * SITES);
        let mut used = 0;
        for i in 0..old_cap {
            let p = *old.add(i);
            if p > 1 {
                let mut s = slot_of(p, cap);
                while *table.add(s) != 0 {
                    s = (s + 1) % cap;
                }
                *table.add(s) = p;
                core::ptr::copy_nonoverlapping(WHERE.add(i * SITES), sites.add(s * SITES), SITES);
                used += 1;
            }
        }
        if !old.is_null() {
            crate::raw_free(old.cast());
            crate::raw_free(WHERE.cast());
        }
        TABLE = table;
        WHERE = sites;
        CAP = cap;
        USED = used;
    }
}

/// A block was allocated at `p`.
#[inline(never)]
pub(crate) fn add(p: *mut u8) {
    let mut made = [0usize; MADE];
    frames(&mut made);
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
        core::ptr::write_bytes(WHERE.add(s * SITES), 0, SITES);
        core::ptr::copy_nonoverlapping(made.as_ptr(), WHERE.add(s * SITES), MADE);
    }
    unlock();
}

/// The return addresses from the runtime function that called the
/// function calling this one upwards, from the frame records: frame pointers are kept on the systems this is used on
/// (Apple's and Linux's 64-bit ABIs); a record is two words, the caller's
/// record then the return address, and a chain ends at 0.
#[inline(always)]
fn frames(out: &mut [usize]) {
    // SAFETY: as above. The runtime itself may be built without frame
    // pointers, so `rbp` can hold anything: a record is followed only
    // while it lies above the current stack pointer, each one above the
    // last and less than a megabyte further, which every real chain of
    // records on a thread's or a fiber's stack meets.
    unsafe {
        let mut fp: usize;
        let sp: usize;
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("mov {}, x29", out(reg) fp);
            core::arch::asm!("mov {}, sp", out(reg) sp);
        }
        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!("mov {}, rbp", out(reg) fp);
            core::arch::asm!("mov {}, rsp", out(reg) sp);
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            fp = 0;
            sp = 0;
        }
        const SPAN: usize = 1 << 20;
        let fits = |next: usize, low: usize| next != 0 && next & 7 == 0 && next > low && next - low < SPAN;
        // The calling function's record: the next one is the runtime
        // function's, whose return address is in its caller.
        if !fits(fp, sp) {
            return;
        }
        let mut low = fp;
        fp = *(fp as *const usize);
        for slot in out.iter_mut() {
            if !fits(fp, low) {
                break;
            }
            *slot = *((fp + 8) as *const usize);
            low = fp;
            fp = *(fp as *const usize);
        }
    }
}

/// The block at `p` was retained: keep where (`dovy_rt_retain`'s caller
/// and two more).
#[inline(never)]
pub(crate) fn retained(p: *mut u8) {
    let mut at = [0usize; 3];
    frames(&mut at);
    lock();
    // SAFETY: `BUSY` is held.
    unsafe {
        if CAP > 0 {
            let mut s = slot_of(p as usize, CAP);
            while *TABLE.add(s) != 0 {
                if *TABLE.add(s) == p as usize {
                    let w = WHERE.add(s * SITES + MADE);
                    core::ptr::copy(w, w.add(3), 3);
                    core::ptr::copy_nonoverlapping(at.as_ptr(), w, 3);
                    break;
                }
                s = (s + 1) % CAP;
            }
        }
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
    let mut line = [0u8; 1600];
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
            let w = WHERE.add(i * SITES);
            let _ = write!(f, " made at");
            for k in 0..MADE {
                let _ = write!(f, " {:#x}", *w.add(k));
            }
            if *w.add(MADE) != 0 {
                let _ = write!(f, " retained at");
                for k in MADE..SITES {
                    let _ = write!(f, " {:#x}", *w.add(k));
                }
            }
            let _ = writeln!(f);
            let n = f.1;
            crate::sys::write_stderr(&line[..n]);
        }
    }
    unlock();
}
