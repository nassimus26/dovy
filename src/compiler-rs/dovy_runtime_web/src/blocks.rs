// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Where the blocks of a microcontroller's program come from (chapter
//! 23.8): the functions it marks `@Allocate` and `@Deallocate`, or else the
//! `pools` of its `dovy.toml`, and the heap for what no pool takes. The
//! stacks of the tasks and the runtime's own records are always the heap's.
//!
//! Most programs have the heap alone. The runtime calls the functions
//! `dovy_board_block…`, which are the heap's, and only a program with an
//! allocator or pools is linked with the rest of this file in their
//! place, called `__wrap_dovy_board_block…` (`dovy_cli`'s `board.rs`): the
//! others carry none of this.

use crate::heap;

// What the runtime calls. Kept whole, so that the linker can put the others
// in their place.

#[unsafe(no_mangle)]
#[inline(never)]
extern "C" fn dovy_board_block(size: usize) -> usize {
    heap::alloc(size)
}

#[unsafe(no_mangle)]
#[inline(never)]
extern "C" fn dovy_board_block_class(class: usize) -> usize {
    heap::alloc_class(class)
}

#[unsafe(no_mangle)]
#[inline(never)]
extern "C" fn dovy_board_block_room(b: usize) -> usize {
    heap::room(b)
}

#[unsafe(no_mangle)]
#[inline(never)]
extern "C" fn dovy_board_block_free(b: usize) {
    heap::free(b)
}

/// A block of `size` bytes, or 0.
pub fn alloc(size: usize) -> usize {
    dovy_board_block(size)
}

/// A block of the compiler's class `class`, steps of 16 bytes, or 0.
pub fn alloc_class(class: usize) -> usize {
    dovy_board_block_class(class)
}

/// The bytes the block `b` has room for.
pub fn room(b: usize) -> usize {
    dovy_board_block_room(b)
}

/// Give back a block of [`alloc`] or [`alloc_class`].
pub fn free(b: usize) {
    dovy_board_block_free(b)
}

unsafe extern "C" {
    /// The pools, smallest blocks first: the size of a block and how many
    /// there are, then two zeros. Written by the linker's script.
    static __pools: [u32; 2];
    /// The memory of the pools, which the heap follows.
    static __pools_base: u8;
    static __heap_base: u8;
    /// The program's own functions, or [`dovy_board_quiet`].
    fn dovy_board_allocate(size: i64) -> i64;
    fn dovy_board_deallocate(address: i64, size: i64);
    fn dovy_board_quiet();
}

/// What `dovy.toml` may list (`dovy_pkg`'s `POOLS`).
const POOLS: usize = 8;
/// The free blocks of each pool, linked through their first word, and how
/// many of its blocks were given out once.
static mut FREE: [usize; POOLS] = [0; POOLS];
static mut CUT: [u32; POOLS] = [0; POOLS];
/// Whether the program's own function runs.
static mut BUSY: bool = false;
/// Before a block of the program's own function: its size, and what keeps
/// the block aligned to 16 bytes.
const HEAD: usize = 16;

fn has_own() -> bool {
    dovy_board_allocate as *const () as usize != dovy_board_quiet as *const () as usize
}

/// The pools: the place of each, the size of its blocks, how many it has,
/// and its address.
fn pools() -> impl Iterator<Item = (usize, usize, u32, usize)> {
    let mut at = &raw const __pools_base as usize;
    (0..POOLS).map_while(move |k| {
        // SAFETY: the table ends with a zero, before which this stops.
        let [size, count] = unsafe { (&raw const __pools).add(k).read() };
        let base = at;
        at += size as usize * count as usize;
        (size != 0).then_some((k, size as usize, count, base))
    })
}

/// The pool the block `b` is of: its place and the size of its blocks.
fn pool_of(b: usize) -> Option<(usize, usize)> {
    if b >= &raw const __heap_base as usize {
        return None;
    }
    pools().find(|&(_, size, count, base)| b < base + size * count as usize).map(|(k, size, ..)| (k, size))
}

fn stop(why: &[u8]) -> ! {
    crate::host::write(2, why);
    crate::host::exit(crate::FAILURE_STATUS)
}

/// Run `f`, one of the program's own functions, which none may run inside.
fn alone<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: one thread.
    unsafe {
        if BUSY {
            stop(b"failure: memory was asked for inside the function that gives it\n");
        }
        BUSY = true;
        let r = f();
        BUSY = false;
        r
    }
}

/// A block of `size` bytes, or 0.
#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_board_block(size: usize) -> usize {
    if has_own() {
        // SAFETY: the function of the program, proved to neither allocate
        // nor wait; what it gives is a block of the size asked for.
        unsafe {
            let b = alone(|| dovy_board_allocate((size + HEAD) as i64)) as usize;
            if b == 0 {
                return 0;
            }
            if b % 16 != 0 {
                stop(b"failure: the `@Allocate` function gave an address that is not a multiple of 16\n");
            }
            *(b as *mut usize) = size;
            return b + HEAD;
        }
    }
    for (k, _, count, base) in pools().filter(|p| p.1 >= size) {
        // SAFETY: one thread; the free blocks of the pool, then those never
        // given out.
        unsafe {
            let b = FREE[k];
            if b != 0 {
                FREE[k] = *(b as *const usize);
                return b;
            }
            if CUT[k] < count {
                CUT[k] += 1;
                let [size, _] = (&raw const __pools).add(k).read();
                return base + (CUT[k] as usize - 1) * size as usize;
            }
        }
    }
    heap::alloc(size)
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_board_block_class(class: usize) -> usize {
    __wrap_dovy_board_block(class * 16)
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_board_block_room(b: usize) -> usize {
    if has_own() {
        // SAFETY: written by `__wrap_dovy_board_block`.
        return unsafe { *((b - HEAD) as *const usize) };
    }
    pool_of(b).map_or_else(|| heap::room(b), |p| p.1)
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_board_block_free(b: usize) {
    if has_own() {
        let size = __wrap_dovy_board_block_room(b) + HEAD;
        // SAFETY: as in `__wrap_dovy_board_block`.
        return alone(|| unsafe { dovy_board_deallocate((b - HEAD) as i64, size as i64) });
    }
    match pool_of(b) {
        // SAFETY: one thread; the block is not used any more.
        Some((k, _)) => unsafe {
            *(b as *mut usize) = FREE[k];
            FREE[k] = b;
        },
        None => heap::free(b),
    }
}

/// The block `b` with room for `size` bytes, moved if need be, or 0.
pub fn realloc(b: usize, size: usize) -> usize {
    let have = room(b);
    if size <= have {
        return b;
    }
    let new = alloc(size);
    if new != 0 {
        // SAFETY: two live blocks of `have` bytes at least.
        unsafe { core::ptr::copy_nonoverlapping(b as *const u8, new as *mut u8, have) };
        free(b);
    }
    new
}
