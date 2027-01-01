// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Line coverage for `dovy test --coverage` (chapter 19): the compiler
//! calls [`dovy_rt_cover`] before the first statement of each line, and the
//! lines seen are written, one key per line, to the file named by
//! `DOVY_COVERAGE_OUT` when the process ends.

use core::ffi::{c_char, c_int, c_void};
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use crate::sys;

/// Slots of the open-addressing set of keys seen: far more than the lines
/// of a program's own files. A full set drops further keys.
const SLOTS: usize = 1 << 17;

static TABLE: AtomicPtr<AtomicU64> = AtomicPtr::new(core::ptr::null_mut());

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> c_int;
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fwrite(p: *const c_void, size: usize, n: usize, f: *mut c_void) -> usize;
    fn fclose(f: *mut c_void) -> c_int;
}

fn table() -> *const AtomicU64 {
    let t = TABLE.load(Ordering::Acquire);
    if !t.is_null() {
        return t;
    }
    let fresh = sys::alloc(SLOTS * 8).cast::<AtomicU64>();
    if fresh.is_null() {
        return fresh;
    }
    // SAFETY: `fresh` holds SLOTS u64 slots, not yet shared.
    unsafe { core::ptr::write_bytes(fresh, 0, SLOTS) };
    match TABLE.compare_exchange(core::ptr::null_mut(), fresh, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            // SAFETY: `flush` is a C-ABI function with no arguments.
            unsafe { atexit(flush) };
            fresh
        }
        // Another thread won: its table stays, this one is never used.
        Err(won) => won,
    }
}

/// Line `key & 0xffffffff` of file `key >> 32` ran.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_cover(key: i64) {
    let t = table();
    if t.is_null() {
        return;
    }
    // 0 marks an empty slot, so keys are stored plus one.
    let k = (key as u64).wrapping_add(1);
    let mut i = (k.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - 17)) as usize;
    for _ in 0..SLOTS {
        // SAFETY: `i` stays below SLOTS.
        let slot = unsafe { &*t.add(i) };
        let v = slot.load(Ordering::Relaxed);
        if v == k {
            return;
        }
        if v == 0 {
            match slot.compare_exchange(0, k, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return,
                Err(now) if now == k => return,
                Err(_) => {}
            }
        }
        i = (i + 1) & (SLOTS - 1);
    }
}

/// Write the keys seen to `DOVY_COVERAGE_OUT`, at exit.
extern "C" fn flush() {
    let t = TABLE.load(Ordering::Acquire);
    let Some(path) = sys::env_value(b"DOVY_COVERAGE_OUT\0") else { return };
    if t.is_null() {
        return;
    }
    // SAFETY: `env_value` gives the bytes without their NUL; the C string
    // they come from ends right after them, so `path` is a C string.
    let f = unsafe { fopen(path.as_ptr().cast(), c"w".as_ptr()) };
    if f.is_null() {
        return;
    }
    let mut buf = [0u8; 24];
    for i in 0..SLOTS {
        // SAFETY: `i` stays below SLOTS.
        let k = unsafe { &*t.add(i) }.load(Ordering::Relaxed);
        if k == 0 {
            continue;
        }
        let mut n = k - 1;
        let mut at = buf.len() - 1;
        buf[at] = b'\n';
        loop {
            at -= 1;
            buf[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        // SAFETY: `f` is an open file; the bytes are in `buf`.
        unsafe { fwrite(buf[at..].as_ptr().cast(), 1, buf.len() - at, f) };
    }
    // SAFETY: `f` is open.
    unsafe { fclose(f) };
}
