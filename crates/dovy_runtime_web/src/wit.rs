// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the bindings of `import wit` call (chapter 23.5, the package
//! `witbridge`): the program's memory, where a value that is not a number
//! crosses to another component, and the start and the end of a call that
//! another component makes.

use crate::{fiber, free};

/// Room that the other side asks for, to leave a text or a list in.
#[unsafe(no_mangle)]
extern "C" fn cabi_realloc(old: usize, _: usize, align: usize, size: usize) -> usize {
    if size == 0 {
        return align;
    }
    let p = crate::realloc(old, size);
    if p == 0 {
        crate::fail::fail_plain(b"out of memory");
    }
    p
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_alloc(size: i64, align: i64) -> i64 {
    cabi_realloc(0, 0, align as usize, size as usize) as i64
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_free(at: i64) {
    free(at as usize)
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_at(at: i64) -> *mut u8 {
    at as *mut u8
}

macro_rules! words {
    ($($read:ident $write:ident $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        extern "C" fn $read(at: i64) -> i64 {
            // SAFETY: the bindings' own addresses, laid out as WIT says.
            unsafe { (at as *const $t).read_unaligned() as i64 }
        }

        #[unsafe(no_mangle)]
        extern "C" fn $write(at: i64, v: i64) {
            // SAFETY: as above.
            unsafe { (at as *mut $t).write_unaligned(v as $t) }
        }
    )*};
}

words! {
    dovy_wit_read8 dovy_wit_write8 u8;
    dovy_wit_read16 dovy_wit_write16 u16;
    dovy_wit_read32 dovy_wit_write32 u32;
    dovy_wit_read64 dovy_wit_write64 u64;
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_float32(bits: i64) -> f32 {
    f32::from_bits(bits as u32)
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_float64(bits: i64) -> f64 {
    f64::from_bits(bits as u64)
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_bits32(v: f32) -> i64 {
    v.to_bits() as i64
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_bits64(v: f64) -> i64 {
    v.to_bits() as i64
}

/// Wait for a `pollable`, while the other tasks go on; a cancellation ends
/// the wait too.
#[unsafe(no_mangle)]
extern "C" fn dovy_wit_block(pollable: i64) {
    crate::component::wait(pollable as i32);
}

/// Another component calls a function of this one, which cannot be left
/// before it answers: what it waits for runs on top of it.
#[unsafe(no_mangle)]
extern "C" fn dovy_wit_enter() {
    fiber::main_fiber();
    fiber::in_c(true);
}

/// The answer is ready: until the other component has read it and
/// `dovy_wit_leave` is called, nothing outside this one may be called, so
/// not the clock either.
#[unsafe(no_mangle)]
extern "C" fn dovy_wit_after() {
    fiber::in_c(true);
}

#[unsafe(no_mangle)]
extern "C" fn dovy_wit_leave() {
    fiber::in_c(false);
}
