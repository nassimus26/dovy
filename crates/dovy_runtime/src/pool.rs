// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Small heap blocks, carved by each worker thread from pages of its own
//! (chapter 10.4).
//!
//! A program that builds and drops many small objects, a tree for
//! example, allocates and frees them in bursts. Each worker takes memory
//! for blocks of up to `LARGEST` bytes in chunks of `CHUNK` bytes, each
//! split into pages that hold blocks of one size class, sixteen bytes
//! apart. A block costs exactly its size class: no allocator header, so
//! blocks of a tree sit closer together than `malloc` would place them,
//! and freeing one finds its class from its address alone. Freed blocks
//! go on the worker's list for their class and are reused first; the
//! memory of the chunks is kept for the life of the program.
//!
//! A block can be freed by any thread: it joins that thread's lists, or,
//! on a thread that is not a worker, a shared list per class that the
//! next worker short of blocks of that class takes over. Larger blocks,
//! and blocks allocated before the workers start, come from `malloc` and
//! go back to `free`.

use crate::sys;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

/// Blocks of up to this many bytes are carved from pages.
const LARGEST: usize = 256;
const STEP: usize = 16;
const CLASSES: usize = LARGEST / STEP + 1;
const CHUNK_SHIFT: u32 = 22;
/// The memory a worker takes at once, aligned to its size.
const CHUNK: usize = 1 << CHUNK_SHIFT;
const PAGE_SHIFT: u32 = 16;
const PAGE: usize = 1 << PAGE_SHIFT;
const PAGES: usize = CHUNK / PAGE;

/// The chunks, by address: a bit per chunk, in leaves of `LEAF_BITS`
/// chunks made on demand. Addresses past `ADDRESS_BITS` are never chunks.
const ADDRESS_BITS: u32 = 48;
const LEAF_SHIFT: u32 = 13;
const LEAF_BITS: usize = 1 << LEAF_SHIFT;
const ROOTS: usize = 1 << (ADDRESS_BITS - CHUNK_SHIFT - LEAF_SHIFT);
static MAP: [AtomicPtr<AtomicU64>; ROOTS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; ROOTS];

/// Blocks freed on threads with no pool, per class, taken whole by a
/// worker.
static ORPHANS: [AtomicPtr<u8>; CLASSES] = [const { AtomicPtr::new(core::ptr::null_mut()) }; CLASSES];

/// Pages handed to each size class, and chunks taken, over the program's
/// life: counted when a page or chunk is taken, never per block, for
/// `memory.stats()` (chapter 17.10).
static PAGES_OF: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static CHUNKS: AtomicU64 = AtomicU64::new(0);

/// The pool's use, as text: `chunk` and its bytes, then a `class` line for
/// each size class with pages: the block size and the bytes of its pages.
pub(crate) fn stats(out: &mut impl FnMut(&[u8], i64)) {
    out(b"chunk ", CHUNKS.load(Ordering::Relaxed) as i64 * CHUNK as i64);
    for (class, pages) in PAGES_OF.iter().enumerate() {
        let n = pages.load(Ordering::Relaxed);
        if n > 0 {
            out(b"class ", (class * STEP) as i64);
            out(b" ", n as i64 * PAGE as i64);
        }
    }
}

/// The first page of a chunk: the size class of each of its pages.
#[repr(C)]
struct ChunkHead {
    classes: [u8; PAGES],
}

pub(crate) struct Pool {
    /// Per size class, a list of free blocks linked through their first
    /// word.
    heads: [*mut u8; CLASSES],
    /// Per size class, the part of its current page not yet handed out.
    next: [*mut u8; CLASSES],
    end: [*mut u8; CLASSES],
    /// The chunk pages are taken from, and its next free page.
    chunk: *mut u8,
    page: usize,
}

impl Pool {
    pub(crate) const fn new() -> Self {
        Pool {
            heads: [core::ptr::null_mut(); CLASSES],
            next: [core::ptr::null_mut(); CLASSES],
            end: [core::ptr::null_mut(); CLASSES],
            chunk: core::ptr::null_mut(),
            page: PAGES,
        }
    }
}

/// The size class of a block carved from a chunk, or `None` for a block
/// from `malloc`.
#[inline]
fn class_of(p: *mut u8) -> Option<usize> {
    let a = p as usize as u64;
    if a >> ADDRESS_BITS != 0 {
        return None;
    }
    let index = (a >> CHUNK_SHIFT) as usize;
    let leaf = MAP[index >> LEAF_SHIFT].load(Ordering::Acquire);
    if leaf.is_null() {
        return None;
    }
    let bit = index & (LEAF_BITS - 1);
    // SAFETY: a leaf holds `LEAF_BITS` bits.
    if unsafe { (*leaf.add(bit / 64)).load(Ordering::Relaxed) } & (1 << (bit % 64)) == 0 {
        return None;
    }
    let chunk = (a as usize & !(CHUNK - 1)) as *const ChunkHead;
    // SAFETY: a chunk starts with its head, written before it was mapped.
    Some(unsafe { (*chunk).classes[(a as usize & (CHUNK - 1)) >> PAGE_SHIFT] } as usize)
}

/// Record a new chunk in `MAP`.
fn register(chunk: *mut u8) -> bool {
    let a = chunk as usize as u64;
    if a >> ADDRESS_BITS != 0 {
        return false;
    }
    let index = (a >> CHUNK_SHIFT) as usize;
    let root = &MAP[index >> LEAF_SHIFT];
    let mut leaf = root.load(Ordering::Acquire);
    if leaf.is_null() {
        let bytes = LEAF_BITS / 8;
        let fresh = sys::alloc(bytes).cast::<AtomicU64>();
        if fresh.is_null() {
            return false;
        }
        // SAFETY: `fresh` holds `bytes` bytes.
        unsafe { core::ptr::write_bytes(fresh.cast::<u8>(), 0, bytes) };
        match root.compare_exchange(core::ptr::null_mut(), fresh, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => leaf = fresh,
            Err(other) => {
                // SAFETY: `fresh` was never shared.
                unsafe { sys::dealloc(fresh.cast()) };
                leaf = other;
            }
        }
    }
    let bit = index & (LEAF_BITS - 1);
    // SAFETY: a leaf holds `LEAF_BITS` bits.
    unsafe { (*leaf.add(bit / 64)).fetch_or(1 << (bit % 64), Ordering::Release) };
    true
}

/// A fresh page for `class` in this worker's chunk, a new chunk if it has
/// none left; null if no memory could be had.
///
/// # Safety
/// `pool` is this thread's own pool.
#[cold]
unsafe fn refill(pool: *mut Pool, class: usize) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let orphans = ORPHANS[class].swap(core::ptr::null_mut(), Ordering::Acquire);
        if !orphans.is_null() {
            (*pool).heads[class] = orphans.cast::<*mut u8>().read();
            return orphans;
        }
        if (*pool).page == PAGES {
            let chunk = sys::alloc_aligned(CHUNK, CHUNK);
            if chunk.is_null() {
                return core::ptr::null_mut();
            }
            // Pages are handed out from the second on: the first holds
            // the head.
            chunk.cast::<ChunkHead>().write(ChunkHead { classes: [0; PAGES] });
            if !register(chunk) {
                return core::ptr::null_mut();
            }
            (*pool).chunk = chunk;
            (*pool).page = 1;
            CHUNKS.fetch_add(1, Ordering::Relaxed);
        }
        let page = (*pool).chunk.add((*pool).page << PAGE_SHIFT);
        (*(*pool).chunk.cast::<ChunkHead>()).classes[(*pool).page] = class as u8;
        (*pool).page += 1;
        PAGES_OF[class].fetch_add(1, Ordering::Relaxed);
        crate::fiber::charge(PAGE);
        let size = class * STEP;
        (*pool).next[class] = page.add(size);
        (*pool).end[class] = page.add(PAGE - PAGE % size);
        page
    }
}

/// A block of at least `size` bytes.
#[inline]
pub(crate) fn alloc(size: usize) -> *mut u8 {
    if size <= LARGEST {
        let pool = crate::fiber::pool();
        if !pool.is_null() {
            let class = size.div_ceil(STEP).max(1);
            // SAFETY: this thread's own pool; the blocks on its lists are
            // free and `class * STEP` bytes long, and `next..end` is
            // unused memory of a page of this class.
            unsafe {
                let head = (*pool).heads[class];
                if !head.is_null() {
                    (*pool).heads[class] = head.cast::<*mut u8>().read();
                    return head;
                }
                let next = (*pool).next[class];
                if next < (*pool).end[class] {
                    (*pool).next[class] = next.add(class * STEP);
                    return next;
                }
                let p = refill(pool, class);
                if !p.is_null() {
                    return p;
                }
            }
        }
    } else {
        crate::fiber::charge(size);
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
    let Some(class) = class_of(p) else {
        // SAFETY: a block not carved from a chunk came from `malloc`.
        unsafe { sys::dealloc(p) };
        return;
    };
    // SAFETY: `p` is a free block of `class`, at least a word long.
    unsafe {
        if !pool.is_null() {
            p.cast::<*mut u8>().write((*pool).heads[class]);
            (*pool).heads[class] = p;
            return;
        }
        let list = &ORPHANS[class];
        let mut head = list.load(Ordering::Relaxed);
        loop {
            p.cast::<*mut u8>().write(head);
            match list.compare_exchange_weak(head, p, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => return,
                Err(now) => head = now,
            }
        }
    }
}

/// Resize a block that `alloc` made, keeping its first `size` bytes or
/// all of it; null if there is no memory.
///
/// # Safety
/// `p` came from `alloc`, and nothing else uses it.
pub(crate) unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
    let Some(class) = class_of(p) else {
        // SAFETY: a block not carved from a chunk came from `malloc`.
        return unsafe { sys::realloc(p, size) };
    };
    let old = class * STEP;
    if size <= old {
        return p;
    }
    let new = alloc(size);
    if !new.is_null() {
        // SAFETY: both blocks hold at least `old` bytes, and differ.
        unsafe {
            core::ptr::copy_nonoverlapping(p, new, old);
            dealloc(p);
        }
    }
    new
}
