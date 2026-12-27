// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The copies of memory the compilers call functions for, on a
//! microcontroller: Rust's own are fast and take 3 KB of the flash, these a
//! tenth of it. They copy by words where both addresses allow it.
//!
//! The reads and writes are volatile, or the compiler sees a copy here and
//! calls these very functions for it. For the same reason the functions with
//! C's names call `copy` and `fill`, not each other: the compiler knows
//! `memmove`, and calls it by Arm's name, which would call it again.

use core::ffi::c_void;

const WORD: usize = 4;

/// Copy `n` bytes, which may overlap.
#[inline(never)]
unsafe fn copy(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    let words = if (to as usize | from as usize) % WORD == 0 { n & !(WORD - 1) } else { 0 };
    // SAFETY: the caller's `n` bytes, by words only where both are aligned.
    unsafe {
        if (to as usize).wrapping_sub(from as usize) >= n {
            let mut i = 0;
            while i < words {
                to.add(i).cast::<u32>().write_volatile(from.add(i).cast::<u32>().read_volatile());
                i += WORD;
            }
            while i < n {
                to.add(i).write_volatile(from.add(i).read_volatile());
                i += 1;
            }
        } else {
            // `to` stands inside what is read: from the end.
            let mut i = n;
            while i > words {
                i -= 1;
                to.add(i).write_volatile(from.add(i).read_volatile());
            }
            while i > 0 {
                i -= WORD;
                to.add(i).cast::<u32>().write_volatile(from.add(i).cast::<u32>().read_volatile());
            }
        }
    }
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe { copy(to, from, n) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe { copy(to, from, n) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut u8, byte: i32, n: usize) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe { fill(to, byte, n) }
}

/// Write `byte` `n` times.
#[inline(never)]
unsafe fn fill(to: *mut u8, byte: i32, n: usize) -> *mut u8 {
    let byte = byte as u8;
    let mut i = 0;
    // SAFETY: the caller's `n` bytes, by words only where they are aligned.
    unsafe {
        if to as usize % WORD == 0 {
            while i + WORD <= n {
                to.add(i).cast::<u32>().write_volatile(u32::from_ne_bytes([byte; WORD]));
                i += WORD;
            }
        }
        while i < n {
            to.add(i).write_volatile(byte);
            i += 1;
        }
    }
    to
}

/// The names Arm's compilers call these by. The numbers say how the
/// addresses are aligned.
#[cfg(target_arch = "arm")]
mod arm {
    macro_rules! copies {
        ($($name:ident)*) => {$(
            #[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut c_void, from: *const c_void, n: usize) -> *mut c_void {
    // SAFETY: the caller's.
    unsafe { copy(to.cast(), from.cast(), n).cast() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(to: *mut c_void, from: *const c_void, n: usize) -> *mut c_void {
    // SAFETY: the caller's.
    unsafe { copy(to.cast(), from.cast(), n).cast() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut c_void, byte: i32, n: usize) -> *mut c_void {
    // SAFETY: the caller's.
    unsafe { fill(to.cast(), byte, n).cast() }
}

/// The names Arm's compilers call these by. The numbers say how the
/// addresses are aligned.
#[cfg(target_arch = "arm")]
mod arm {
    macro_rules! copies {
        ($($name:ident)*) => {$(
            #[unsafe(no_mangle)]
            unsafe extern "C" fn $name(to: *mut u8, from: *const u8, n: usize) {
                // SAFETY: the caller's.
                unsafe { super::copy(to, from, n) };
            }
        )*};
    }
    macro_rules! fills {
        ($($name:ident)*) => {$(
            #[unsafe(no_mangle)]
            unsafe extern "C" fn $name(to: *mut u8, n: usize, byte: i32) {
                // SAFETY: the caller's.
                unsafe { super::fill(to, byte, n) };
            }
        )*};
    }
    macro_rules! clears {
        ($($name:ident)*) => {$(
            #[unsafe(no_mangle)]
            unsafe extern "C" fn $name(to: *mut u8, n: usize) {
                // SAFETY: the caller's.
                unsafe { super::fill(to, 0, n) };
            }
        )*};
    }
    copies!(__aeabi_memcpy __aeabi_memcpy4 __aeabi_memcpy8 __aeabi_memmove __aeabi_memmove4 __aeabi_memmove8);
    fills!(__aeabi_memset __aeabi_memset4 __aeabi_memset8);
    clears!(__aeabi_memclr __aeabi_memclr4 __aeabi_memclr8);
}
