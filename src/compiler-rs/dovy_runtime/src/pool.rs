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
//! on a thread that is not a worker, those of a pool such threads share.
//! A worker that frees more than it allocates (one fiber builds values that
//! fibers on other workers drop, as a server's reading and writing fibers
//! do) would keep growing its lists while the others take new pages. So
//! every few thousand frees or switches, and when it has nothing to run, a
//! worker whose list of a class holds more than `KEEP_BYTES` hands it on as
//! one batch (`spill`), and a worker short of blocks takes one batch before
//! it takes a new page. Neither walks the list, however long: the first two
//! blocks of a batch hold what is to be known of it (`give`), and the counts
//! of blocks handed out and freed say how many a list holds. Freed memory is
//! reused wherever it was freed. Larger blocks,
//! and blocks allocated before the workers start, come from `malloc` and
//! go back to `free`.

use crate::counters::{self, C};
use crate::sys;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

/// Blocks of up to this many bytes are carved from pages.
const LARGEST: usize = 256;
const STEP: usize = 16;
const CLASSES: usize = LARGEST / STEP + 1;
const CHUNK_SHIFT: u32 = 22;
/// The memory a worker takes at once, aligned to its size.
const CHUNK: usize = 1 << CHUNK_SHIFT;
/// After how many chunks new ones ask for large pages: a small program
/// holds no memory that it does not use.
const LARGE_FROM: u64 = 2;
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

/// The batches of free blocks of one class that any pool may take, the last
/// one given first. `busy` guards the list for the few steps that change it.
struct Batches {
    first: AtomicPtr<u8>,
    busy: AtomicBool,
}

static BATCHES: [Batches; CLASSES] =
    [const { Batches { first: AtomicPtr::new(core::ptr::null_mut()), busy: AtomicBool::new(false) } }; CLASSES];

/// Pages handed to each size class, and chunks taken, over the program's
/// life: counted when a page or chunk is taken, never per block, for
/// `memory.stats()` (chapter 17.10).
static PAGES_OF: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static CHUNKS: AtomicU64 = AtomicU64::new(0);

/// Add one to a counter only this thread writes: a load and a store, no
/// locked instruction, which readers on other threads sum.
#[inline(always)]
fn bump(c: &AtomicU64) {
    c.store(c.load(Ordering::Relaxed).wrapping_add(1), Ordering::Relaxed);
}

/// Blocks and bytes handed out and freed, summed over every pool: per
/// size class (index 0 for the blocks from `malloc`), allocated blocks,
/// freed blocks, and the bytes of each.
pub(crate) struct Totals {
    pub allocs: [u64; CLASSES],
    pub frees: [u64; CLASSES],
    pub large_bytes: u64,
    pub large_freed_bytes: u64,
}

impl Totals {
    pub(crate) fn bytes(&self) -> u64 {
        (1..CLASSES).map(|c| self.allocs[c] * (c * STEP) as u64).sum::<u64>() + self.large_bytes
    }
    pub(crate) fn freed_bytes(&self) -> u64 {
        (1..CLASSES).map(|c| self.frees[c] * (c * STEP) as u64).sum::<u64>() + self.large_freed_bytes
    }
    pub(crate) fn blocks(&self) -> u64 {
        self.allocs.iter().sum()
    }
    pub(crate) fn freed(&self) -> u64 {
        self.frees.iter().sum()
    }
    /// The bytes of a class's blocks.
    pub(crate) fn class_bytes(c: usize) -> u64 {
        (c * STEP) as u64
    }
}

/// Add `pool`'s counts to `t`.
///
/// # Safety
/// `pool` is a live pool; its counters may be written meanwhile.
unsafe fn add_pool(t: &mut Totals, pool: *const Pool) {
    for c in 1..CLASSES {
        // SAFETY: guaranteed by the caller; the counters are atomics.
        unsafe {
            t.allocs[c] += (*pool).allocs[c].load(Ordering::Relaxed);
            t.frees[c] += (*pool).frees[c].load(Ordering::Relaxed);
        }
    }
}

/// What every pool handed out and took back so far.
pub(crate) fn totals() -> Totals {
    let mut t = Totals { allocs: [0; CLASSES], frees: [0; CLASSES], large_bytes: 0, large_freed_bytes: 0 };
    crate::fiber::each_pool(|p| {
        // SAFETY: the pools of the workers live as long as the program.
        unsafe { add_pool(&mut t, p) }
    });
    // SAFETY: the shared pool is a static; its counters are atomics.
    unsafe { add_pool(&mut t, &raw const SHARED) };
    let n = crate::counters::totals();
    t.allocs[0] = n[C::LargeAllocs as usize];
    t.frees[0] = n[C::LargeFrees as usize];
    t.large_bytes = n[C::LargeAllocBytes as usize];
    t.large_freed_bytes = n[C::LargeFreeBytes as usize];
    if crate::counts_live() {
        // Freed for the program, and kept back by the leak check.
        crate::freed::each_kept(|b| match class_of(b) {
            Some(c) => t.frees[c] += 1,
            None => {
                t.frees[0] += 1;
                // SAFETY: a block kept back came from the pool.
                t.large_freed_bytes += unsafe { big_extent(b) }.1 as u64;
            }
        });
    }
    t
}

/// The bytes of the chunks taken from the system.
pub(crate) fn chunk_bytes() -> u64 {
    CHUNKS.load(Ordering::Relaxed) * CHUNK as u64
}

/// The number of size classes, the blocks from `malloc` as class 0.
pub(crate) const CLASS_COUNT: usize = CLASSES;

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

#[repr(C)]
pub(crate) struct Pool {
    /// Per size class, a list of free blocks linked through their first
    /// word. First in the pool: generated code pops and pushes blocks
    /// here (`sys::pool_slot`).
    heads: [*mut u8; CLASSES],
    /// Per size class, the part of its current page not yet handed out.
    /// Generated code takes blocks from here too, so `next` and `end`
    /// stay the second and third arrays of the pool.
    next: [*mut u8; CLASSES],
    end: [*mut u8; CLASSES],
    /// Per size class, the blocks this pool handed out and those freed
    /// into it, over the program's life (chapter 20.10): written only by
    /// the thread that owns the pool, generated code included (the fourth
    /// and fifth arrays), and summed over every pool when read.
    allocs: [AtomicU64; CLASSES],
    frees: [AtomicU64; CLASSES],
    /// The chunk pages are taken from, and its next free page.
    chunk: *mut u8,
    page: usize,
    /// Per size class, what the length of the list is counted from
    /// (`listed`).
    from: [Count; CLASSES],
    /// Per size class, a batch this worker keeps aside, or null, and how
    /// many blocks it holds.
    aside: [*mut u8; CLASSES],
    aside_count: [u64; CLASSES],
    /// Fiber switches and blocks freed by the runtime, counted to call
    /// `spill` now and then (`spill_sometimes`).
    ticks: u32,
}

/// The number of blocks on a list at some moment, with the counts of blocks
/// handed out and freed and the unused part of the page at that moment.
#[derive(Clone, Copy)]
struct Count {
    blocks: u64,
    allocs: u64,
    frees: u64,
    next: *mut u8,
}

// The layout generated code relies on.
const _: () = assert!(CLASSES == 17 && STEP == 16);
const _: () = assert!(core::mem::offset_of!(Pool, heads) == 0);
const _: () = assert!(core::mem::offset_of!(Pool, next) == 17 * 8);
const _: () = assert!(core::mem::offset_of!(Pool, end) == 34 * 8);
const _: () = assert!(core::mem::offset_of!(Pool, allocs) == 51 * 8);
const _: () = assert!(core::mem::offset_of!(Pool, frees) == 68 * 8);

impl Pool {
    pub(crate) const fn new() -> Self {
        Pool {
            heads: [core::ptr::null_mut(); CLASSES],
            next: [core::ptr::null_mut(); CLASSES],
            end: [core::ptr::null_mut(); CLASSES],
            allocs: [const { AtomicU64::new(0) }; CLASSES],
            frees: [const { AtomicU64::new(0) }; CLASSES],
            chunk: core::ptr::null_mut(),
            page: PAGES,
            from: [const { Count { blocks: 0, allocs: 0, frees: 0, next: core::ptr::null_mut() } }; CLASSES],
            aside: [core::ptr::null_mut(); CLASSES],
            aside_count: [0; CLASSES],
            ticks: 0,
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
        let aside = core::mem::replace(&mut (*pool).aside[class], core::ptr::null_mut());
        let (batch, blocks) = if aside.is_null() { accept(class) } else { (aside, (*pool).aside_count[class]) };
        if !batch.is_null() {
            count_from(pool, class, blocks);
            (*pool).heads[class] = batch.cast::<*mut u8>().read();
            return batch;
        }
        if (*pool).page == PAGES {
            let chunk = sys::alloc_aligned(CHUNK, CHUNK);
            if chunk.is_null() {
                return core::ptr::null_mut();
            }
            // A pool that has filled a chunk, in a program of some size,
            // soon fills this one too: large pages spare it a thousand
            // page faults, and what walks its blocks most of the misses of
            // the address cache.
            if !(*pool).chunk.is_null() && CHUNKS.load(Ordering::Relaxed) >= LARGE_FROM && large_pages() {
                sys::advise_large(chunk, CHUNK);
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
        // The block given back here is counted as handed out by the caller.
        (*pool).next[class] = page;
        count_from(pool, class, 0);
        (*pool).next[class] = page.add(size);
        (*pool).end[class] = page.add(PAGE - PAGE % size);
        page
    }
}

/// The pool of the threads that have none: threads that are not workers,
/// and every thread before the runtime is set up. `SHARED_BUSY` guards it.
static mut SHARED: Pool = Pool::new();
static SHARED_BUSY: AtomicBool = AtomicBool::new(false);

/// A block of `class` from `pool`, null if no memory could be had.
///
/// # Safety
/// `pool` is a pool only this thread uses now; `class` is a size class.
#[inline(always)]
unsafe fn take(pool: *mut Pool, class: usize) -> *mut u8 {
    // SAFETY: guaranteed by the caller; the blocks on the pool's lists are
    // free and `class * STEP` bytes long, and `next..end` is unused memory
    // of a page of this class.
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
        refill(pool, class)
    }
}

/// A block of `class` for a thread without a pool.
#[cold]
fn take_shared(class: usize) -> *mut u8 {
    while SHARED_BUSY.swap(true, Ordering::Acquire) {
        core::hint::spin_loop();
    }
    // SAFETY: `SHARED_BUSY` is held, so only this thread uses `SHARED`.
    let p = unsafe { take(&raw mut SHARED, class) };
    if !p.is_null() {
        // SAFETY: as above.
        unsafe { bump(&(*(&raw const SHARED)).allocs[class]) };
    }
    SHARED_BUSY.store(false, Ordering::Release);
    p
}

/// A block of the size class `class`, 1 to `CLASSES - 1`; null if no
/// memory could be had. Every block of up to `LARGEST` bytes comes from
/// here, so it lies in a chunk, and whoever knows its size can free it
/// with `dealloc_class` (chapter 10.12).
#[inline]
pub(crate) fn alloc_class(class: usize) -> *mut u8 {
    let pool = crate::fiber::pool();
    if pool.is_null() {
        return take_shared(class);
    }
    // SAFETY: this thread's own pool.
    unsafe {
        let p = take(pool, class);
        if !p.is_null() {
            bump(&(*pool).allocs[class]);
        }
        p
    }
}

/// A block of at least `size` bytes, where this thread's pool is at hand
/// for generated code and has one: a dozen steps, without a call. Null
/// otherwise, and always where generated code does not do so (`alloc`
/// makes the block then). Such a block is not counted for the leak check
/// and not shown to the profiler: the pool is not at hand while they want
/// to see it.
#[inline(always)]
pub(crate) fn alloc_at_hand(size: usize) -> *mut u8 {
    let pool = crate::sys::pool_slot_get().cast::<Pool>();
    if pool.is_null() || size > LARGEST {
        return core::ptr::null_mut();
    }
    let class = size.max(1).div_ceil(STEP);
    // SAFETY: this thread's own pool; its lists and `next..end` are as in
    // `take`.
    unsafe {
        let mut p = (*pool).heads[class];
        if !p.is_null() {
            (*pool).heads[class] = p.cast::<*mut u8>().read();
        } else {
            p = (*pool).next[class];
            if p >= (*pool).end[class] {
                return core::ptr::null_mut();
            }
            (*pool).next[class] = p.add(class * STEP);
        }
        bump(&(*pool).allocs[class]);
        p
    }
}

/// Give back the block `p` as `alloc_at_hand` hands one out. Whether it
/// was done; if not, `dealloc` does it.
///
/// # Safety
/// As for `dealloc`.
#[inline(always)]
pub(crate) unsafe fn dealloc_at_hand(p: *mut u8) -> bool {
    let pool = crate::sys::pool_slot_get().cast::<Pool>();
    if pool.is_null() {
        return false;
    }
    let Some(class) = class_of(p) else {
        return false;
    };
    // SAFETY: `p` is a free block of `class`, at least a word long, and the
    // pool is this thread's own.
    unsafe {
        p.cast::<*mut u8>().write((*pool).heads[class]);
        (*pool).heads[class] = p;
        bump(&(*pool).frees[class]);
        spill_sometimes(pool);
    }
    true
}

/// A block of at least `size` bytes; null if no memory could be had.
#[inline]
pub(crate) fn alloc(size: usize) -> *mut u8 {
    if size <= LARGEST { alloc_class(size.div_ceil(STEP).max(1)) } else { alloc_large(size) }
}

/// `alloc` past `LARGEST`. Out of line, as `free_large` is: the way of a
/// small block needs no stack frame.
#[inline(never)]
fn alloc_large(size: usize) -> *mut u8 {
    crate::fiber::charge(size);
    let kept = if size >= HUGE_FROM {
        huge_take(size)
    } else if size >= KEEP_FROM {
        kept_take(size)
    } else {
        core::ptr::null_mut()
    };
    let p = if kept.is_null() { big_alloc(size) } else { kept };
    if !p.is_null() && size >= KEEP_FROM {
        let live = BIG_LIVE.fetch_add(size, Ordering::Relaxed) + size;
        if live > BIG_PEAK.load(Ordering::Relaxed) {
            BIG_PEAK.fetch_max(live, Ordering::Relaxed);
        }
        if kept.is_null() && size >= HUGE_FROM {
            // A new block beside the kept ones: they make way for it.
            huge_fit(live);
        }
    }
    if !p.is_null() {
        counters::count(C::LargeAllocs);
        // SAFETY: a live block from `big_alloc`.
        unsafe {
            let (raw, bytes) = big_extent(p);
            counters::add(C::LargeAllocBytes, bytes as u64);
            note_size(p, raw, bytes);
        }
    }
    p
}

/// How far past a multiple of 64 a large block starts: a list's head is
/// 32 bytes long, so its elements start on a cache line and vector loops
/// over them never read across two.
const BIG_PHASE: usize = 32;

/// The size of a large page, from which blocks ask for them.
const LARGE_PAGE: usize = 2 << 20;

/// Whether large blocks ask for large pages: yes unless the program runs
/// with `DOVY_LARGE_PAGES=0`. Read once.
fn large_pages() -> bool {
    static ASKED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
    match ASKED.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let on = sys::env_value(b"DOVY_LARGE_PAGES\0") != Some(&b"0"[..]);
            ASKED.store(if on { 1 } else { 2 }, Ordering::Relaxed);
            on
        }
    }
}

/// A block of more than `LARGEST` bytes from `malloc`, at an address
/// `BIG_PHASE` past a multiple of 64, the address `malloc` gave stored in
/// the word before it; null if no memory could be had.
fn big_alloc(size: usize) -> *mut u8 {
    let raw = sys::alloc(size + 64 + BIG_PHASE);
    if raw.is_null() {
        return raw;
    }
    // Two megabytes and more: ask for large pages. A tensor of 16 MiB is
    // then 8 page faults and 8 entries of the address cache, not 4096.
    // Linux gives them only to memory that asks; nothing changes where
    // they are off, and a reused block keeps what it was given.
    if size >= LARGE_PAGE && large_pages() {
        sys::advise_large(raw, size + 64 + BIG_PHASE);
    }
    let at = raw as usize + core::mem::size_of::<usize>();
    let p = (at + 63 - BIG_PHASE).next_multiple_of(64) + BIG_PHASE - 64;
    let p = if p < at { p + 64 } else { p };
    // SAFETY: `p` is at least a word past `raw` and at most 64 +
    // `BIG_PHASE` bytes past it, inside the block.
    unsafe {
        let p = raw.add(p - raw as usize);
        p.cast::<*mut u8>().sub(1).write(raw);
        p
    }
}

/// Where the memory of a large block starts and how many bytes it is:
/// what `malloc` gave for a block of `big_alloc` and what it can hold, or
/// the mapping of a block that grew into one (`grow_mapped`), which has
/// the lowest bit of the word before the block set and its length in the
/// word before that.
///
/// # Safety
/// `p` came from `big_alloc` or `grow_mapped` and is not freed.
unsafe fn big_extent(p: *mut u8) -> (*mut u8, usize) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let word = p.cast::<usize>().sub(1).read();
        if word & 1 == 1 {
            ((word & !1) as *mut u8, p.cast::<usize>().sub(2).read())
        } else {
            (word as *mut u8, sys::usable_size(word as *mut u8))
        }
    }
}

/// Keep the size of the large block `p` in the word before the one that
/// says where its memory starts: a snapshot of the heap reads it there, and
/// knows by the two that a block is one (`large_at`).
///
/// # Safety
/// `p` came from `big_alloc` and its memory starts at `raw`: 16 bytes
/// before it at least, as both are multiples of 16.
unsafe fn note_size(p: *mut u8, raw: *mut u8, bytes: usize) {
    if p as usize - raw as usize >= 2 * size_of::<usize>() {
        // SAFETY: inside the block, before what its user has.
        unsafe { p.cast::<usize>().sub(2).write(bytes) };
    }
}

/// Give the memory of a large block back.
///
/// # Safety
/// `p` came from `big_alloc` or `grow_mapped`, and nothing uses it.
unsafe fn big_release(p: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        if p.cast::<usize>().sub(1).read() & 1 == 1 {
            let (start, len) = big_extent(p);
            sys::unmap(start, len);
            counters::add(C::ReturnedBytes, len as u64);
        } else {
            let raw = big_extent(p).0;
            // What is left of it in free memory is no block.
            p.cast::<usize>().sub(1).write(0);
            sys::dealloc(raw);
        }
    }
}

/// From this size a block that grows is given a mapping of its own, which
/// the system lengthens by moving pages: nothing is copied, and no hole
/// of the old size stays behind in the heap. (The C library does this for
/// the blocks it maps itself, which `sys::tune_allocator` makes rare.)
const GROW_MAPPED_FROM: usize = 1 << 20;
/// How far into its mapping a mapped block starts: `BIG_PHASE` past a
/// multiple of 64, as every large block.
const MAPPED_LEAD: usize = 64 + BIG_PHASE;

/// The large block `p` of `room` bytes, grown to hold `size` bytes in a
/// mapping of its own; null when the system has no such mapping to give
/// (or is not one that lengthens mappings), `p` then being as it was.
///
/// # Safety
/// `p` came from `big_alloc` or `grow_mapped`, and nothing else uses it.
unsafe fn grow_mapped(p: *mut u8, room: usize, size: usize) -> *mut u8 {
    let len = (size + MAPPED_LEAD).next_multiple_of(1 << 16);
    // SAFETY: guaranteed by the caller; a mapping is `len` bytes from a
    // multiple of the page size, so the words before the block are in it.
    unsafe {
        let mapped = p.cast::<usize>().sub(1).read() & 1 == 1;
        let start = if mapped {
            let (old, old_len) = big_extent(p);
            sys::remap(old, old_len, len)
        } else {
            sys::remap(core::ptr::null_mut(), 0, len)
        };
        if start.is_null() {
            return start;
        }
        let q = start.add(MAPPED_LEAD);
        if !mapped {
            core::ptr::copy_nonoverlapping(p, q, room.min(size));
            big_release(p);
        }
        q.cast::<usize>().sub(1).write(start as usize | 1);
        q.cast::<usize>().sub(2).write(len);
        q
    }
}

/// Give back a block of the size class `class`, which `alloc_class` or
/// `alloc` with a size of that class made.
///
/// # Safety
/// As for `dealloc`; `class` is the block's size class.
#[inline]
pub(crate) unsafe fn dealloc_class(p: *mut u8, class: usize) {
    if crate::watch::heap_on() {
        crate::watch::freed(p);
    }
    let pool = crate::fiber::pool();
    // SAFETY: `p` is a free block of `class`, at least a word long; the
    // pool is this thread's own.
    unsafe {
        if !pool.is_null() {
            p.cast::<*mut u8>().write((*pool).heads[class]);
            (*pool).heads[class] = p;
            bump(&(*pool).frees[class]);
            return;
        }
        free_shared(p, class);
    }
}

/// Free `p`, a block of `class`, on a thread without a pool.
///
/// # Safety
/// `p` is a free block of `class`.
#[cold]
unsafe fn free_shared(p: *mut u8, class: usize) {
    while SHARED_BUSY.swap(true, Ordering::Acquire) {
        core::hint::spin_loop();
    }
    // SAFETY: guaranteed by the caller; `SHARED_BUSY` is held, so only this
    // thread uses `SHARED`.
    unsafe {
        let pool = &raw mut SHARED;
        p.cast::<*mut u8>().write((*pool).heads[class]);
        (*pool).heads[class] = p;
        bump(&(*pool).frees[class]);
        spill_class(pool, class, true);
    }
    SHARED_BUSY.store(false, Ordering::Release);
}

/// Give back a block that `alloc` made.
///
/// # Safety
/// `p` came from `alloc` and nothing uses it any more.
#[inline]
pub(crate) unsafe fn dealloc(p: *mut u8) {
    if crate::watch::heap_on() {
        // SAFETY: guaranteed by the caller.
        return unsafe { dealloc_seen(p) };
    }
    // SAFETY: guaranteed by the caller.
    unsafe { dealloc_unseen(p) }
}

/// `dealloc` while the profiler records allocations.
///
/// # Safety
/// As for `dealloc`.
#[cold]
#[inline(never)]
unsafe fn dealloc_seen(p: *mut u8) {
    crate::watch::freed(p);
    // SAFETY: guaranteed by the caller.
    unsafe { dealloc_unseen(p) }
}

/// The work of `dealloc`. What it calls, it calls last: it needs no stack
/// frame.
///
/// # Safety
/// As for `dealloc`.
#[inline(always)]
unsafe fn dealloc_unseen(p: *mut u8) {
    // Looked up here, never passed in: a caller that kept it over a park
    // could be on another carrier by now.
    let pool = crate::fiber::pool();
    let Some(class) = class_of(p) else {
        // SAFETY: a block not carved from a chunk came from `big_alloc`.
        return unsafe { free_large(p) };
    };
    // SAFETY: `p` is a free block of `class`, at least a word long.
    unsafe {
        if !pool.is_null() {
            p.cast::<*mut u8>().write((*pool).heads[class]);
            (*pool).heads[class] = p;
            bump(&(*pool).frees[class]);
            // A fiber that only frees (it receives what others build)
            // may never switch: its worker spills from here too.
            spill_sometimes(pool);
            return;
        }
        free_shared(p, class);
    }
}

/// Free a block from `malloc`, counted. Kept out of `dealloc`: its
/// bookkeeping needs a large frame, which a small block's way back to its
/// free list would otherwise set up and take down too.
///
/// # Safety
/// `p` came from `alloc` with a size past `LARGEST`, and nothing uses it.
#[inline(never)]
unsafe fn free_large(p: *mut u8) {
    counters::count(C::LargeFrees);
    // SAFETY: guaranteed by the caller; the block came from `big_alloc`.
    unsafe {
        let (raw, usable) = big_extent(p);
        counters::add(C::LargeFreeBytes, usable as u64);
        let room = usable - (p as usize - raw as usize);
        if room >= KEEP_FROM {
            // A block that grew in place is taken off at its new size:
            // the count never goes below zero.
            let _ = BIG_LIVE.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| Some(v.saturating_sub(room)));
        }
        let out = if room >= HUGE_FROM {
            huge_put(p, room)
        } else if kept_size(room) {
            kept_put(p, room)
        } else {
            p
        };
        if !out.is_null() {
            big_release(out);
        }
    }
}

/// Freed large blocks kept for the next request of about their size. The
/// C library returns the memory of a large block to the system when it is
/// freed, so a program that makes and frees arrays of the same sizes over
/// and over (a training step) would take a page fault for each of their
/// pages every time. Any thread takes what any thread put; a block is
/// kept only if it holds `KEEP_FROM` bytes or more and half of
/// `kept_most()` or less, and at most `kept_most()` are kept in all, the
/// block kept longest making way for a new one.
const KEEP_FROM: usize = 64 << 10;
const KEPT_LEAST: usize = 8 << 20;

/// The bytes of the live blocks of `KEEP_FROM` bytes or more, and the
/// most there have been.
static BIG_LIVE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static BIG_PEAK: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// How many bytes are kept at most: 8 MiB, or an eighth of the most the
/// program has held in large blocks at once when that is more, so that a
/// program with arrays of tens of megabytes keeps some of those while a
/// small one keeps little. A block is kept if it is an eighth of that or
/// less (2 MiB at least), or 8 MiB or more and a quarter of it or less:
/// between the two, in the programs measured, arrays came in too many
/// sizes to be found again and keeping them only raised the peak.
fn kept_most() -> usize {
    (BIG_PEAK.load(Ordering::Relaxed) / 8).max(KEPT_LEAST)
}

/// Whether a freed block of `room` bytes is kept.
fn kept_size(room: usize) -> bool {
    let most = kept_most();
    (KEEP_FROM..=(most / 8).max(KEPT_LEAST / 4)).contains(&room) || (room >= KEPT_LEAST && room <= most / 4)
}
const KEEP_SLOTS: usize = 64;

struct Kept {
    blocks: [(*mut u8, usize); KEEP_SLOTS],
    bytes: usize,
    /// The slot that makes way next.
    turn: usize,
}

static KEPT_LOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static mut KEPT: Kept = Kept { blocks: [(core::ptr::null_mut(), 0); KEEP_SLOTS], bytes: 0, turn: 0 };

/// Runs `f` on the kept blocks, alone.
fn kept<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    while KEPT_LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    // SAFETY: the lock makes this the only reference.
    let r = f(unsafe { &mut *(&raw mut KEPT) });
    KEPT_LOCK.store(false, Ordering::Release);
    r
}

/// A kept block with room for `size` bytes and not much more (an eighth),
/// the tightest there is; null if none.
fn kept_take(size: usize) -> *mut u8 {
    let most = size + size / 8;
    kept(|k| {
        if k.bytes < size {
            return core::ptr::null_mut();
        }
        let mut best = KEEP_SLOTS;
        for (i, &(p, room)) in k.blocks.iter().enumerate() {
            if !p.is_null() && room >= size && room <= most && (best == KEEP_SLOTS || room < k.blocks[best].1) {
                best = i;
            }
        }
        if best == KEEP_SLOTS {
            return core::ptr::null_mut();
        }
        let (p, room) = k.blocks[best];
        k.blocks[best] = (core::ptr::null_mut(), 0);
        k.bytes -= room;
        p
    })
}

/// Keeps the freed block `p` of `room` bytes; what the caller must free
/// instead: null, or the blocks that made way for it, one at a time
/// (this returns one; the others it frees itself).
fn kept_put(p: *mut u8, room: usize) -> *mut u8 {
    let mut gone = [core::ptr::null_mut::<u8>(); KEEP_SLOTS];
    let mut n = 0;
    kept(|k| {
        // An empty slot, or the turn's; then blocks make way, in turn,
        // until the total fits.
        let mut at = k.blocks.iter().position(|b| b.0.is_null()).unwrap_or(KEEP_SLOTS);
        if at == KEEP_SLOTS {
            at = k.turn;
            k.turn = (k.turn + 1) % KEEP_SLOTS;
            gone[n] = k.blocks[at].0;
            n += 1;
            k.bytes -= k.blocks[at].1;
        }
        k.blocks[at] = (p, room);
        k.bytes += room;
        let mut looked = 0;
        let most = kept_most();
        while k.bytes > most && looked < KEEP_SLOTS {
            let i = k.turn;
            k.turn = (k.turn + 1) % KEEP_SLOTS;
            looked += 1;
            if i != at && !k.blocks[i].0.is_null() {
                gone[n] = k.blocks[i].0;
                n += 1;
                k.bytes -= k.blocks[i].1;
                k.blocks[i] = (core::ptr::null_mut(), 0);
            }
        }
    });
    for &g in &gone[1..n.max(1)] {
        // SAFETY: a block that left the kept ones, used by nothing.
        unsafe { big_release(g) };
    }
    gone[0]
}

/// From this size a block is a mapping of its own in the C library
/// (`sys::tune_allocator` sets that threshold), which goes back to the
/// system when it is freed: a program that grows a table and frees the
/// old one holds nothing of it. But a loop that makes and frees arrays of
/// the same sizes over and over (a training step) would take a page fault
/// for each of their pages every time, and with several threads they wait
/// on one another for the address space. So freed blocks of this size are
/// kept, by two rules. A block of a size that was not asked for again
/// counts against the most the program has held live at once: kept and
/// live blocks together stay within that peak and an eighth more, so a
/// program whose blocks grow sheds what it kept as it sets a new peak and
/// pays nothing at it. A block of a size that was taken from the kept
/// ones lately does not count: a loop finds each of its arrays again,
/// those of a model run layer by layer too, where few are live at once
/// and the peak is small. Those are bounded by the peak as well, on their
/// own: a program holds at most twice its peak and an eighth.
const HUGE_FROM: usize = 1 << 20;
/// Kept blocks by size: eight lists for each power of two, a block's room
/// being in `[2^k * (8 + j) / 8, 2^k * (9 + j) / 8)` in list `8 * (k - 20) + j`.
const HUGE_BINS: usize = 8 * 28;
/// A list nothing was kept in or taken from in this long is given back to
/// the system, one list looked at each time a block is kept: after a peak
/// that does not come again, its memory is not held for good.
const HUGE_IDLE_NANOS: u64 = 10_000_000_000;
/// How many blocks of a list are looked at for one that fits.
const HUGE_LOOK: usize = 8;

struct Huge {
    /// The first block of each list: a kept block holds the next one of
    /// its list in its first word and its room in the second.
    heads: [*mut u8; HUGE_BINS],
    /// When each list was last kept in or taken from, and last taken
    /// from (0 if never).
    used: [u64; HUGE_BINS],
    hit: [u64; HUGE_BINS],
    /// The bytes kept in each list, and in all.
    sizes: [usize; HUGE_BINS],
    bytes: usize,
    /// The list that gives way next, and the one looked at next for idleness.
    turn: usize,
    idle: usize,
}

static HUGE_LOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static mut HUGE: Huge = Huge {
    heads: [core::ptr::null_mut(); HUGE_BINS],
    used: [0; HUGE_BINS],
    hit: [0; HUGE_BINS],
    sizes: [0; HUGE_BINS],
    bytes: 0,
    turn: 0,
    idle: 0,
};

/// The list of a block of `room` bytes, `HUGE_FROM` or more.
fn huge_bin(room: usize) -> usize {
    let k = room.ilog2() as usize;
    (8 * (k - 20) + ((room >> (k - 3)) & 7)).min(HUGE_BINS - 1)
}

/// Runs `f` on the kept huge blocks, alone, then gives back to the system
/// the chain of blocks it returns (linked as a list is).
fn huge<R>(f: impl FnOnce(&mut Huge) -> (R, *mut u8)) -> R {
    while HUGE_LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    // SAFETY: the lock makes this the only reference.
    let (r, mut gone) = f(unsafe { &mut *(&raw mut HUGE) });
    HUGE_LOCK.store(false, Ordering::Release);
    while !gone.is_null() {
        // SAFETY: a block that left the kept ones, used by nothing; its
        // first word is the next of the chain.
        unsafe {
            let next = gone.cast::<*mut u8>().read();
            big_release(gone);
            gone = next;
        }
    }
    r
}

impl Huge {
    /// Takes the first block off list `bin` and puts it on the chain `gone`.
    ///
    /// # Safety
    /// The list is not empty.
    unsafe fn drop_first(&mut self, bin: usize, gone: &mut *mut u8) {
        // SAFETY: a kept block's first two words are its link and room.
        unsafe {
            let p = self.heads[bin];
            self.heads[bin] = p.cast::<*mut u8>().read();
            let room = p.cast::<usize>().add(1).read();
            self.bytes -= room;
            self.sizes[bin] -= room;
            p.cast::<*mut u8>().write(*gone);
            *gone = p;
        }
    }

    /// Whether blocks of list `bin` were taken again lately.
    fn wanted(&self, bin: usize, now: u64) -> bool {
        self.hit[bin] != 0 && now.saturating_sub(self.hit[bin]) <= HUGE_IDLE_NANOS
    }

    /// Gives up blocks, a list at a time in turn: of the lists not taken
    /// from lately until those keep `most` bytes or fewer, then of any
    /// list until `cap` bytes or fewer are kept in all.
    fn shed(&mut self, most: usize, cap: usize, now: u64, gone: &mut *mut u8) {
        let mut charged = 0;
        for bin in 0..HUGE_BINS {
            if self.sizes[bin] != 0 && !self.wanted(bin, now) {
                charged += self.sizes[bin];
            }
        }
        let mut looked = 0;
        while charged > most && looked < HUGE_BINS {
            let bin = self.turn;
            self.turn = (self.turn + 1) % HUGE_BINS;
            if self.heads[bin].is_null() || self.wanted(bin, now) {
                looked += 1;
            } else {
                looked = 0;
                let before = self.sizes[bin];
                // SAFETY: the list is not empty.
                unsafe { self.drop_first(bin, gone) };
                charged -= before - self.sizes[bin];
            }
        }
        looked = 0;
        while self.bytes > cap && looked < HUGE_BINS {
            let bin = self.turn;
            self.turn = (self.turn + 1) % HUGE_BINS;
            if self.heads[bin].is_null() {
                looked += 1;
            } else {
                looked = 0;
                // SAFETY: the list is not empty.
                unsafe { self.drop_first(bin, gone) };
            }
        }
    }
}

/// Gives back to the system every freed block the runtime keeps for the
/// next request of its size, and what the C library holds free at the top
/// of its heap (`memory.release()`): for a program between two phases, an
/// update done and the next not begun, that would rather take the page
/// faults again than hold the memory meanwhile.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_memory_release() {
    let now = sys::now();
    huge(|h| {
        let mut gone = core::ptr::null_mut();
        h.shed(0, 0, now, &mut gone);
        ((), gone)
    });
    let mut gone = [core::ptr::null_mut::<u8>(); KEEP_SLOTS];
    kept(|k| {
        for (g, b) in gone.iter_mut().zip(k.blocks.iter_mut()) {
            *g = b.0;
            *b = (core::ptr::null_mut(), 0);
        }
        k.bytes = 0;
    });
    for &g in gone.iter().filter(|g| !g.is_null()) {
        // SAFETY: a block that left the kept ones, used by nothing.
        unsafe { big_release(g) };
    }
    sys::trim();
}

/// How many bytes of huge blocks may be kept while `live` bytes of large
/// blocks are in use.
fn huge_most(live: usize) -> usize {
    let peak = BIG_PEAK.load(Ordering::Relaxed);
    peak.saturating_sub(live) + peak / 8
}

/// How many bytes of huge blocks may be kept in all: the peak and an
/// eighth, and no more than leaves live and kept blocks together within
/// `keep_percent()` of the peak.
fn huge_cap() -> usize {
    let peak = BIG_PEAK.load(Ordering::Relaxed);
    let whole = peak / 100 * keep_percent();
    (peak + peak / 8).min(whole.saturating_sub(BIG_LIVE.load(Ordering::Relaxed)))
}

/// `DOVY_KEEP_PERCENT`: the most a program holds in large blocks, live
/// and kept, as a percentage of the most it held live at once. Unset,
/// 213: the peak and an eighth kept beside the peak itself. 100 keeps a
/// freed block only while less than the peak is live; a program short of
/// memory trades page faults for it.
fn keep_percent() -> usize {
    static P: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    let known = P.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let mut v = 0usize;
    if let Some(text) = sys::env_value(b"DOVY_KEEP_PERCENT\0") {
        for &c in text {
            if c.is_ascii_digit() {
                v = v * 10 + (c - b'0') as usize;
            }
        }
    }
    let v = if v == 0 { 213 } else { v.clamp(100, 1000) };
    P.store(v, Ordering::Relaxed);
    v
}

/// A kept huge block with room for `size` bytes and not much more (an
/// eighth); null if none is found.
fn huge_take(size: usize) -> *mut u8 {
    let most = size + size / 8;
    let first = huge_bin(size);
    let now = sys::now();
    huge(|h| {
        if h.bytes < size {
            return (core::ptr::null_mut(), core::ptr::null_mut());
        }
        for bin in first..(first + 2).min(HUGE_BINS) {
            let mut link: *mut *mut u8 = &raw mut h.heads[bin];
            for _ in 0..HUGE_LOOK {
                // SAFETY: `link` is a list's head or a kept block's first
                // word; a kept block's second word is its room.
                unsafe {
                    let p = *link;
                    if p.is_null() {
                        break;
                    }
                    let room = p.cast::<usize>().add(1).read();
                    if room >= size && room <= most {
                        *link = p.cast::<*mut u8>().read();
                        h.bytes -= room;
                        h.sizes[bin] -= room;
                        h.used[bin] = now;
                        h.hit[bin] = now;
                        return (p, core::ptr::null_mut());
                    }
                    link = p.cast();
                }
            }
        }
        (core::ptr::null_mut(), core::ptr::null_mut())
    })
}

/// After a new huge block was made with `live` bytes then in use: the
/// kept ones make way until they fit beside it.
fn huge_fit(live: usize) {
    // Unlocked: nothing kept is the common case.
    // SAFETY: a word read; a stale value only delays the shedding.
    if unsafe { (&raw const HUGE.bytes).read() } == 0 {
        return;
    }
    let now = sys::now();
    huge(|h| {
        let mut gone = core::ptr::null_mut();
        h.shed(huge_most(live), huge_cap(), now, &mut gone);
        ((), gone)
    });
}

/// Keeps the freed huge block `p` of `room` bytes; what the caller must
/// free instead: null, or `p` when it does not fit.
fn huge_put(p: *mut u8, room: usize) -> *mut u8 {
    let most = huge_most(BIG_LIVE.load(Ordering::Relaxed));
    let cap = huge_cap();
    if room > cap {
        return p;
    }
    let now = sys::now();
    let bin = huge_bin(room);
    huge(|h| {
        let mut gone = core::ptr::null_mut();
        if room > most && !h.wanted(bin, now) {
            return (p, gone);
        }
        // One list in turn: given up whole when it has been idle.
        let idle = h.idle;
        h.idle = (h.idle + 1) % HUGE_BINS;
        if idle != bin && now.saturating_sub(h.used[idle]) > HUGE_IDLE_NANOS {
            while !h.heads[idle].is_null() {
                // SAFETY: the list is not empty.
                unsafe { h.drop_first(idle, &mut gone) };
            }
        }
        let counted = if h.wanted(bin, now) { 0 } else { room };
        h.shed(most.saturating_sub(counted), cap - room, now, &mut gone);
        // SAFETY: `p` holds `room` bytes, two words at least, and nothing
        // else uses it.
        unsafe {
            p.cast::<*mut u8>().write(h.heads[bin]);
            p.cast::<usize>().add(1).write(room);
        }
        h.heads[bin] = p;
        h.used[bin] = now;
        h.bytes += room;
        h.sizes[bin] += room;
        (core::ptr::null_mut(), gone)
    })
}

/// How many bytes the block `p` holds, which is at least what was asked
/// of `alloc` for it.
///
/// # Safety
/// `p` came from `alloc` and is not freed.
pub(crate) unsafe fn room(p: *mut u8) -> usize {
    match class_of(p) {
        Some(class) => class * STEP,
        // SAFETY: a block not carved from a chunk came from `big_alloc`.
        None => unsafe {
            let (raw, usable) = big_extent(p);
            usable - (p as usize - raw as usize)
        },
    }
}

/// The bytes of a block of `class`.
pub(crate) fn class_size(class: usize) -> usize {
    class * STEP
}

/// [`resize`], seen by the profiler of allocations.
///
/// # Safety
/// As for `resize`.
pub(crate) unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
    let on = crate::watch::heap_on();
    if on {
        crate::watch::freed(p);
    }
    // SAFETY: guaranteed by the caller.
    let q = unsafe { resize(p, size) };
    if crate::watch::sees_allocations() && !q.is_null() {
        crate::watch::allocated(q, size);
    }
    q
}

/// Resize a block that `alloc` made, keeping its first `size` bytes or
/// all of it; null if there is no memory.
///
/// # Safety
/// `p` came from `alloc`, and nothing else uses it.
unsafe fn resize(p: *mut u8, size: usize) -> *mut u8 {
    let Some(class) = class_of(p) else {
        // SAFETY: a block not carved from a chunk came from `big_alloc`:
        // what `malloc` gave is resized where it is when the system can,
        // and the block keeps its distance from that address (a block
        // that moved may leave its place on a cache line, which costs
        // speed only); it counts as freed and allocated again.
        return unsafe {
            let (raw, usable) = big_extent(p);
            let lead = p as usize - raw as usize;
            let before = usable as u64;
            let mapped = p.cast::<usize>().sub(1).read() & 1 == 1;
            if mapped && size <= usable - lead {
                return p;
            }
            if mapped || (size >= GROW_MAPPED_FROM && size > usable - lead) {
                let q = grow_mapped(p, usable - lead, size);
                if !q.is_null() {
                    counters::count(C::LargeFrees);
                    counters::add(C::LargeFreeBytes, before);
                    counters::count(C::LargeAllocs);
                    counters::add(C::LargeAllocBytes, big_extent(q).1 as u64);
                    return q;
                }
                if mapped {
                    return q;
                }
            }
            p.cast::<usize>().sub(1).write(0);
            let moved = sys::realloc(raw, size + lead);
            if moved.is_null() {
                p.cast::<usize>().sub(1).write(raw as usize);
                return moved;
            }
            counters::count(C::LargeFrees);
            counters::add(C::LargeFreeBytes, before);
            counters::count(C::LargeAllocs);
            let bytes = sys::usable_size(moved);
            counters::add(C::LargeAllocBytes, bytes as u64);
            let q = moved.add(lead);
            q.cast::<*mut u8>().sub(1).write(moved);
            note_size(q, moved, bytes);
            q
        };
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

/// A worker whose list of a class holds more free bytes than this hands it
/// on (`spill`).
const KEEP_BYTES: usize = 256 * 1024;
/// A list with more bytes than this is not kept aside.
const ASIDE_BYTES: usize = 1024 * 1024;

/// Count the list of `class` from here, where it holds `blocks`.
///
/// # Safety
/// `pool` is a pool only this thread uses now.
#[inline]
unsafe fn count_from(pool: *mut Pool, class: usize, blocks: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        (*pool).from[class] = Count {
            blocks,
            allocs: (*(&raw const (*pool).allocs[class])).load(Ordering::Relaxed),
            frees: (*(&raw const (*pool).frees[class])).load(Ordering::Relaxed),
            next: (*pool).next[class],
        };
    }
}

/// How many blocks the list of `class` holds: those it held, and those freed
/// since, less those handed out since that did not come from the page. A page
/// is only changed where the count starts anew (`refill`).
///
/// # Safety
/// As for `count_from`.
#[inline]
unsafe fn listed(pool: *mut Pool, class: usize) -> u64 {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let from = (*pool).from[class];
        let allocs = (*(&raw const (*pool).allocs[class])).load(Ordering::Relaxed).wrapping_sub(from.allocs);
        let frees = (*(&raw const (*pool).frees[class])).load(Ordering::Relaxed).wrapping_sub(from.frees);
        let carved = ((*pool).next[class] as usize - from.next as usize) / (class * STEP);
        (from.blocks + frees + carved as u64).wrapping_sub(allocs)
    }
}

/// Run `f` on the first batch of `class`, which no other thread changes
/// meanwhile.
#[inline]
fn batches<R>(class: usize, f: impl FnOnce(&AtomicPtr<u8>) -> R) -> R {
    let all = &BATCHES[class];
    while all.busy.swap(true, Ordering::Acquire) {
        core::hint::spin_loop();
    }
    let r = f(&all.first);
    all.busy.store(false, Ordering::Release);
    r
}

/// Hand on `batch`, a list of `blocks` free blocks of `class`, to any pool.
/// Every block has room for two words. The first of each links the list; the
/// second is the next batch in the first block, and the number of blocks in
/// the second one.
///
/// # Safety
/// `batch` is a list of `blocks` free blocks of `class`, two or more, that
/// nothing else holds.
unsafe fn give(batch: *mut u8, blocks: u64, class: usize) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let second = batch.cast::<*mut u8>().read();
        second.cast::<u64>().add(1).write(blocks);
        batches(class, |first| {
            batch.cast::<*mut u8>().add(1).write(first.load(Ordering::Relaxed));
            first.store(batch, Ordering::Relaxed);
        });
    }
}

/// Take one batch of `class` and the number of its blocks; null when there
/// is none.
fn accept(class: usize) -> (*mut u8, u64) {
    if BATCHES[class].first.load(Ordering::Relaxed).is_null() {
        return (core::ptr::null_mut(), 0);
    }
    // SAFETY: a batch in the list was made by `give`, and is this thread's
    // once taken off.
    unsafe {
        let batch = batches(class, |first| {
            let batch = first.load(Ordering::Relaxed);
            if !batch.is_null() {
                first.store(batch.cast::<*mut u8>().add(1).read(), Ordering::Relaxed);
            }
            batch
        });
        if batch.is_null() {
            return (batch, 0);
        }
        let second = batch.cast::<*mut u8>().read();
        (batch, second.cast::<u64>().add(1).read())
    }
}

/// Hand on the free blocks of `class` past what the worker keeps. The last
/// batch is kept aside, so that a worker that uses its own blocks again does
/// not pass them round, unless it is large, or the worker is `idle`.
///
/// # Safety
/// As for `count_from`.
unsafe fn spill_class(pool: *mut Pool, class: usize, idle: bool) {
    let size = (class * STEP) as u64;
    // SAFETY: guaranteed by the caller: the pool and its lists are this
    // thread's, and every block on them is free and of its class.
    unsafe {
        let blocks = listed(pool, class);
        let long = blocks * size > KEEP_BYTES as u64;
        if !long && !idle {
            return;
        }
        let aside = core::mem::replace(&mut (*pool).aside[class], core::ptr::null_mut());
        if !aside.is_null() {
            give(aside, (*pool).aside_count[class], class);
        }
        if !long {
            return;
        }
        let list = core::mem::replace(&mut (*pool).heads[class], core::ptr::null_mut());
        count_from(pool, class, 0);
        if idle || blocks * size > ASIDE_BYTES as u64 {
            give(list, blocks, class);
        } else {
            (*pool).aside[class] = list;
            (*pool).aside_count[class] = blocks;
        }
    }
}

/// Hand on the free blocks this worker holds past what it keeps of each
/// class, as batches, where a worker short of blocks takes them. Called by a
/// worker that has nothing to run (`idle`), and now and then by a busy one.
///
/// # Safety
/// `pool` is null or this thread's own pool, and no other code of this
/// thread uses it during the call.
pub(crate) unsafe fn spill(pool: *mut Pool, idle: bool) {
    if pool.is_null() {
        return;
    }
    for class in 1..CLASSES {
        // SAFETY: guaranteed by the caller.
        unsafe { spill_class(pool, class, idle) };
    }
}

/// `spill`, every 4096th call: called after every fiber switch and every
/// block the runtime frees, it costs a counter there.
///
/// # Safety
/// As for `spill`.
#[inline]
pub(crate) unsafe fn spill_sometimes(pool: *mut Pool) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        if pool.is_null() {
            return;
        }
        (*pool).ticks = (*pool).ticks.wrapping_add(1);
        if (*pool).ticks & 4095 == 0 {
            spill(pool, false);
        }
    }
}

// ---------------------------------------------------- a snapshot of the heap

use crate::heap::{List, Memory};

/// A chunk in a snapshot: its address, the number of its first block, and
/// of each page its class and the number of its first block in the chunk.
#[derive(Clone, Copy)]
struct Carved {
    at: usize,
    first: usize,
    classes: [u8; PAGES],
    firsts: [u32; PAGES],
}

/// The blocks carved from pages in a snapshot (`heap`), free ones too, by
/// number.
pub(crate) struct Small {
    /// By address.
    chunks: List<Carved>,
    pub(crate) count: usize,
}

impl Small {
    pub(crate) const fn new() -> Small {
        Small { chunks: List::new(), count: 0 }
    }

    /// Find the chunks.
    pub(crate) fn find(&mut self, mem: &mut impl Memory) {
        for root in 0..ROOTS {
            let Some(leaf) = mem.word((&raw const MAP) as usize + root * 8).filter(|l| *l != 0) else { continue };
            for w in 0..LEAF_BITS / 64 {
                let mut bits = mem.word(leaf + w * 8).unwrap_or(0);
                while bits != 0 {
                    let bit = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let at = ((root << LEAF_SHIFT) + w * 64 + bit) << CHUNK_SHIFT;
                    self.chunk(mem, at);
                }
            }
        }
    }

    fn chunk(&mut self, mem: &mut impl Memory, at: usize) {
        mem.readable(at, CHUNK);
        let mut c = Carved { at, first: self.count, classes: [0; PAGES], firsts: [0; PAGES] };
        if !mem.read(at, &mut c.classes) {
            return;
        }
        let mut n = 0;
        for (class, first) in c.classes.iter_mut().zip(&mut c.firsts) {
            *class = if (*class as usize) < CLASSES { *class } else { 0 };
            *first = n;
            if *class != 0 {
                n += (PAGE / (*class as usize * STEP)) as u32;
            }
        }
        if self.chunks.push(c) {
            self.count += n as usize;
        }
    }

    fn holds(&self, a: usize) -> Option<&Carved> {
        let all = self.chunks.all();
        let i = all.partition_point(|c| c.at <= a).checked_sub(1)?;
        (a - all[i].at < CHUNK).then(|| &all[i])
    }

    /// Whether `a` lies in a chunk.
    pub(crate) fn covers(&self, a: usize) -> bool {
        self.holds(a).is_some()
    }

    /// The number of the block that `a` lies in.
    pub(crate) fn number(&self, a: usize) -> Option<usize> {
        let c = self.holds(a)?;
        let page = (a - c.at) >> PAGE_SHIFT;
        let size = c.classes[page] as usize * STEP;
        if size == 0 {
            return None;
        }
        let k = (a & (PAGE - 1)) / size;
        (k < PAGE / size).then_some(c.first + c.firsts[page] as usize + k)
    }

    /// The address and the size of block `i`.
    pub(crate) fn extent(&self, i: usize) -> (usize, usize) {
        let all = self.chunks.all();
        let c = &all[all.partition_point(|c| c.first <= i) - 1];
        let k = (i - c.first) as u32;
        // The last of the pages that start there: those before it are empty.
        let page = c.firsts.partition_point(|f| *f <= k) - 1;
        let size = c.classes[page] as usize * STEP;
        (c.at + (page << PAGE_SHIFT) + (k - c.firsts[page]) as usize * size, size)
    }

    /// Call `f` with the number of every block that is free in one of `pools`
    /// or outside them; it says whether that is news.
    pub(crate) fn each_free(&self, mem: &mut impl Memory, pools: &[usize], f: &mut dyn FnMut(usize) -> bool) {
        // A list that is being changed may lead anywhere: it ends there.
        let mut list = |mem: &mut dyn FnMut(usize) -> Option<usize>, first: usize| {
            let mut at = first;
            while at != 0 && self.number(at).is_some_and(&mut *f) {
                at = mem(at).unwrap_or(0);
            }
        };
        let field = |pool: usize, off: usize, class: usize| pool + off + class * 8;
        for pool in pools {
            for class in 1..CLASSES {
                let mut word = |a: usize| mem.word(a);
                for off in [core::mem::offset_of!(Pool, heads), core::mem::offset_of!(Pool, aside)] {
                    let first = word(field(*pool, off, class)).unwrap_or(0);
                    list(&mut word, first);
                }
                let next = word(field(*pool, core::mem::offset_of!(Pool, next), class)).unwrap_or(0);
                let end = word(field(*pool, core::mem::offset_of!(Pool, end), class)).unwrap_or(0);
                // The part of the page that was never handed out is one
                // page at most.
                let mut at = next;
                while at != 0 && at < end && end - next <= PAGE {
                    list(&mut |_| None, at);
                    at += class * STEP;
                }
            }
        }
        for b in &BATCHES {
            let mut word = |a: usize| mem.word(a);
            let mut batch = word((&raw const b.first) as usize).unwrap_or(0);
            while batch != 0 && self.covers(batch) {
                list(&mut word, batch);
                let next = word(batch + 8).unwrap_or(0);
                batch = if next == batch { 0 } else { next };
            }
        }
    }
}

/// Call `f` with the address of every pool there is, for [`Small::each_free`].
pub(crate) fn each_pool_address(f: &mut dyn FnMut(usize)) {
    crate::fiber::each_pool(|p| f(p as usize));
    f((&raw const SHARED) as usize);
}

/// Call `f` with every large block that was freed and is kept for the next
/// of its size, as `mem` has them.
pub(crate) fn each_kept_large(mem: &mut impl Memory, f: &mut dyn FnMut(usize)) {
    for i in 0..KEEP_SLOTS {
        let at = (&raw const KEPT) as usize
            + core::mem::offset_of!(Kept, blocks)
            + i * size_of::<(*mut u8, usize)>()
            + core::mem::offset_of!((*mut u8, usize), 0);
        if let Some(p) = mem.word(at).filter(|p| *p != 0) {
            f(p);
        }
    }
    for bin in 0..HUGE_BINS {
        let mut p = mem.word((&raw const HUGE) as usize + core::mem::offset_of!(Huge, heads) + bin * 8).unwrap_or(0);
        // A list that is being changed may lead round: no more than these.
        for _ in 0..1 << 16 {
            if p == 0 {
                break;
            }
            f(p);
            p = mem.word(p).unwrap_or(0);
        }
    }
}

/// The large block at `at`, if the two words before it say that there is
/// one: the bytes of its memory, and how many of them lie before it.
pub(crate) fn large_at(mem: &mut impl Memory, at: usize) -> Option<(usize, usize)> {
    let start = mem.word(at.checked_sub(8)?)?;
    let size = mem.word(at.checked_sub(16)?)?;
    let lead = at.checked_sub(start & !1)?;
    let right = if start & 1 == 1 {
        lead == MAPPED_LEAD && size != 0 && size.is_multiple_of(1 << 16)
    } else {
        start.is_multiple_of(16) && (16..=64 + BIG_PHASE + 8).contains(&lead) && size > LARGEST + lead
    };
    (right && size < 1 << ADDRESS_BITS).then_some((size, lead))
}
