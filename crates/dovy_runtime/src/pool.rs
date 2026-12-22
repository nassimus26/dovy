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
//! next worker short of blocks of that class takes over. A worker that
//! frees more than it allocates (one fiber builds values that fibers on
//! other workers drop, as a server's reading and writing fibers do) would
//! keep growing its lists while the others take new pages: when it has
//! nothing to run, it keeps `KEEP_BYTES` of each class and moves the rest
//! to the shared lists (`spill`), and so does a busy one every few
//! hundred fiber switches, at most every `SPILL_EVERY`: freed memory is
//! reused wherever it was freed. Larger blocks,
//! and blocks allocated before the workers start, come from `malloc` and
//! go back to `free`.

use crate::sys;
use crate::counters::{self, C};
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

/// Blocks of a class freed on threads with no pool, and blocks from
/// `malloc` (larger than `LARGEST`): rarer paths, counted atomically.
static ORPHAN_FREES: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];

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
    for c in 1..CLASSES {
        t.frees[c] += ORPHAN_FREES[c].load(Ordering::Relaxed);
    }
    let n = crate::counters::totals();
    t.allocs[0] = n[C::LargeAllocs as usize];
    t.frees[0] = n[C::LargeFrees as usize];
    t.large_bytes = n[C::LargeAllocBytes as usize];
    t.large_freed_bytes = n[C::LargeFreeBytes as usize];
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
    /// When `spill` last looked at the lists (`sys::now`), and how long
    /// it waits before it looks again.
    spilled_at: u64,
    spill_every: u64,
    /// Fiber switches and blocks freed by the runtime, counted to call
    /// `spill` now and then (`spill_sometimes`).
    ticks: u32,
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
            spilled_at: 0,
            spill_every: SPILL_EVERY,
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

/// The pool of the threads that have none: threads that are not workers,
/// and every thread before the runtime is set up. `SHARED_BUSY` guards it.
static mut SHARED: Pool = Pool::new();
static SHARED_BUSY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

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

/// A block of at least `size` bytes; null if no memory could be had.
#[inline]
pub(crate) fn alloc(size: usize) -> *mut u8 {
    if size <= LARGEST {
        alloc_class(size.div_ceil(STEP).max(1))
    } else {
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
            counters::add(C::LargeAllocBytes, unsafe { sys::usable_size(big_raw(p)) } as u64);
        }
        p
    }
}

/// How far past a multiple of 64 a large block starts: a list's head is
/// 32 bytes long, so its elements start on a cache line and vector loops
/// over them never read across two.
const BIG_PHASE: usize = 32;

/// A block of more than `LARGEST` bytes from `malloc`, at an address
/// `BIG_PHASE` past a multiple of 64, the address `malloc` gave stored in
/// the word before it; null if no memory could be had.
fn big_alloc(size: usize) -> *mut u8 {
    let raw = sys::alloc(size + 64 + BIG_PHASE);
    if raw.is_null() {
        return raw;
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

/// What `malloc` gave for a block of `big_alloc`.
///
/// # Safety
/// `p` came from `big_alloc` and is not freed.
unsafe fn big_raw(p: *mut u8) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe { p.cast::<*mut u8>().sub(1).read() }
}

/// Give back a block of the size class `class`, which `alloc_class` or
/// `alloc` with a size of that class made.
///
/// # Safety
/// As for `dealloc`; `class` is the block's size class.
#[inline]
pub(crate) unsafe fn dealloc_class(p: *mut u8, class: usize) {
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
        ORPHAN_FREES[class].fetch_add(1, Ordering::Relaxed);
        orphan(p, class);
    }
}

/// Put a free block of `class` on the list any pool refills from.
///
/// # Safety
/// `p` is a free block of `class`.
#[cold]
unsafe fn orphan(p: *mut u8, class: usize) {
    let list = &ORPHANS[class];
    let mut head = list.load(Ordering::Relaxed);
    loop {
        // SAFETY: guaranteed by the caller.
        unsafe { p.cast::<*mut u8>().write(head) };
        match list.compare_exchange_weak(head, p, Ordering::Release, Ordering::Relaxed) {
            Ok(_) => return,
            Err(now) => head = now,
        }
    }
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
        // SAFETY: a block not carved from a chunk came from `big_alloc`.
        unsafe { free_large(p) };
        return;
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
        ORPHAN_FREES[class].fetch_add(1, Ordering::Relaxed);
        orphan(p, class);
    }
}

/// Free a block from `malloc`, counted.
///
/// # Safety
/// `p` came from `alloc` with a size past `LARGEST`, and nothing uses it.
unsafe fn free_large(p: *mut u8) {
    counters::count(C::LargeFrees);
    // SAFETY: guaranteed by the caller; the block came from `big_alloc`.
    unsafe {
        let raw = big_raw(p);
        let usable = sys::usable_size(raw);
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
            sys::dealloc(big_raw(out));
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
        unsafe { sys::dealloc(big_raw(g)) };
    }
    gone[0]
}

/// From this size the C library maps each block on its own and unmaps it
/// when it is freed, whatever its thresholds say (32 MiB is the most its
/// `M_MMAP_THRESHOLD` takes): every page of such a block is a page fault
/// each time, and with several threads they wait on one another for the
/// address space. So these are kept apart from the smaller ones, by a
/// rule that costs no memory at the peak: kept and live blocks together
/// stay within the most the program held live at once, and an eighth
/// more. A loop that makes and frees arrays of tens of megabytes finds
/// each of them again; a program whose arrays grow sheds what it kept as
/// it sets a new peak.
const HUGE_FROM: usize = 32 << 20;
const HUGE_SLOTS: usize = 32;
/// A kept block nothing asked for in this long goes back to the system
/// when one is next kept or taken: after a peak that does not come
/// again, its memory is not held for good.
const HUGE_IDLE_NANOS: u64 = 10_000_000_000;

struct Huge {
    /// The block, its room and when it was kept.
    blocks: [(*mut u8, usize, u64); HUGE_SLOTS],
    bytes: usize,
}

static HUGE_LOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static mut HUGE: Huge = Huge { blocks: [(core::ptr::null_mut(), 0, 0); HUGE_SLOTS], bytes: 0 };

/// The blocks that leave the kept ones in one call, freed once the lock
/// is released.
struct Gone([*mut u8; HUGE_SLOTS + 1], usize);

impl Gone {
    fn push(&mut self, p: *mut u8) {
        self.0[self.1] = p;
        self.1 += 1;
    }

    fn free(&self) {
        for &g in &self.0[..self.1] {
            // SAFETY: a block that left the kept ones, used by nothing.
            unsafe { sys::dealloc(big_raw(g)) };
        }
    }
}

/// Runs `f` on the kept huge blocks, alone, then frees what it gave up.
fn huge<R>(f: impl FnOnce(&mut Huge, &mut Gone) -> R) -> R {
    let mut gone = Gone([core::ptr::null_mut(); HUGE_SLOTS + 1], 0);
    while HUGE_LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    // SAFETY: the lock makes this the only reference.
    let r = f(unsafe { &mut *(&raw mut HUGE) }, &mut gone);
    HUGE_LOCK.store(false, Ordering::Release);
    gone.free();
    r
}

impl Huge {
    fn drop_at(&mut self, i: usize, gone: &mut Gone) {
        gone.push(self.blocks[i].0);
        self.bytes -= self.blocks[i].1;
        self.blocks[i] = (core::ptr::null_mut(), 0, 0);
    }

    /// The block kept longest, if any.
    fn oldest(&self) -> Option<usize> {
        (0..HUGE_SLOTS).filter(|&i| !self.blocks[i].0.is_null()).min_by_key(|&i| self.blocks[i].2)
    }

    /// Gives up the blocks idle since before `now - HUGE_IDLE_NANOS`, then
    /// the oldest ones until `most` bytes or fewer are kept.
    fn shed(&mut self, most: usize, now: u64, gone: &mut Gone) {
        for i in 0..HUGE_SLOTS {
            if !self.blocks[i].0.is_null() && now.saturating_sub(self.blocks[i].2) > HUGE_IDLE_NANOS {
                self.drop_at(i, gone);
            }
        }
        while self.bytes > most {
            let Some(i) = self.oldest() else { break };
            self.drop_at(i, gone);
        }
    }
}

/// How many bytes of huge blocks may be kept while `live` bytes of large
/// blocks are in use.
fn huge_most(live: usize) -> usize {
    let peak = BIG_PEAK.load(Ordering::Relaxed);
    peak.saturating_sub(live) + peak / 8
}

/// A kept huge block with room for `size` bytes and not much more (an
/// eighth), the tightest there is; null if none.
fn huge_take(size: usize) -> *mut u8 {
    let most = size + size / 8;
    huge(|h, _| {
        if h.bytes < size {
            return core::ptr::null_mut();
        }
        let mut best = HUGE_SLOTS;
        for (i, &(p, room, _)) in h.blocks.iter().enumerate() {
            if !p.is_null() && room >= size && room <= most && (best == HUGE_SLOTS || room < h.blocks[best].1) {
                best = i;
            }
        }
        if best == HUGE_SLOTS {
            return core::ptr::null_mut();
        }
        let (p, room, _) = h.blocks[best];
        h.blocks[best] = (core::ptr::null_mut(), 0, 0);
        h.bytes -= room;
        p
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
    huge(|h, gone| h.shed(huge_most(live), now, gone));
}

/// Keeps the freed huge block `p` of `room` bytes; what the caller must
/// free instead: null, or `p` when it does not fit.
fn huge_put(p: *mut u8, room: usize) -> *mut u8 {
    let most = huge_most(BIG_LIVE.load(Ordering::Relaxed));
    if room > most {
        return p;
    }
    let now = sys::now();
    huge(|h, gone| {
        h.shed(most - room, now, gone);
        let at = match h.blocks.iter().position(|b| b.0.is_null()) {
            Some(at) => at,
            None => {
                let at = h.oldest().unwrap_or(0);
                h.drop_at(at, gone);
                at
            }
        };
        h.blocks[at] = (p, room, now);
        h.bytes += room;
    });
    core::ptr::null_mut()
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
            let raw = big_raw(p);
            sys::usable_size(raw) - (p as usize - raw as usize)
        },
    }
}

/// Resize a block that `alloc` made, keeping its first `size` bytes or
/// all of it; null if there is no memory.
///
/// # Safety
/// `p` came from `alloc`, and nothing else uses it.
pub(crate) unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
    let Some(class) = class_of(p) else {
        // SAFETY: a block not carved from a chunk came from `big_alloc`:
        // what `malloc` gave is resized where it is when the system can,
        // and the block keeps its distance from that address (a block
        // that moved may leave its place on a cache line, which costs
        // speed only); it counts as freed and allocated again.
        return unsafe {
            let raw = big_raw(p);
            let lead = p as usize - raw as usize;
            let before = sys::usable_size(raw) as u64;
            let moved = sys::realloc(raw, size + lead);
            if moved.is_null() {
                return moved;
            }
            counters::count(C::LargeFrees);
            counters::add(C::LargeFreeBytes, before);
            counters::count(C::LargeAllocs);
            counters::add(C::LargeAllocBytes, sys::usable_size(moved) as u64);
            let q = moved.add(lead);
            q.cast::<*mut u8>().sub(1).write(moved);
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

/// Free bytes of each class a worker keeps on its own lists when it
/// spills the rest (`spill`).
const KEEP_BYTES: usize = 256 * 1024;
/// The most blocks of a class one `spill` moves: it walks them, so this
/// bounds its time; what is left moves at the next one.
const SPILL_AT_ONCE: usize = 64 * 1024;
/// How often a worker may spill, in nanoseconds.
const SPILL_EVERY: u64 = 2_000_000;
/// How long a worker waits between spills at most: a spill that moved
/// nothing doubles the wait up to this, one that moved blocks sets it back
/// to `SPILL_EVERY`. Finding nothing to move still walks `KEEP_BYTES` of
/// each class through memory that is no longer in the cache (some 55,000
/// blocks when the lists are full), and idle carriers of a server that
/// spilled every 2 ms spent most of their time there (40% of a
/// Dovy-Stream node's processor time).
const SPILL_EVERY_MAX: u64 = 256_000_000;

/// Move the free blocks this worker holds past `KEEP_BYTES` of each class
/// to the shared lists, where a worker short of blocks takes them. Called
/// by a worker that has nothing to run, at most every `SPILL_EVERY`, and
/// less often while it finds nothing to move (`SPILL_EVERY_MAX`).
///
/// # Safety
/// `pool` is null or this thread's own pool, and no other code of this
/// thread uses it during the call.
pub(crate) unsafe fn spill(pool: *mut Pool) {
    if pool.is_null() {
        return;
    }
    let now = sys::now();
    // SAFETY: guaranteed by the caller: the pool and its lists are this
    // thread's, and every block on them is free and of its class.
    unsafe {
        if now.saturating_sub((*pool).spilled_at) < (*pool).spill_every {
            return;
        }
        (*pool).spilled_at = now;
        let mut moved_any = false;
        for class in 1..CLASSES {
            let keep = KEEP_BYTES / (class * STEP);
            // The last block kept.
            let mut last = (*pool).heads[class];
            let mut n = 1;
            while !last.is_null() && n < keep {
                last = last.cast::<*mut u8>().read();
                n += 1;
            }
            if last.is_null() {
                continue;
            }
            let first = last.cast::<*mut u8>().read();
            if first.is_null() {
                continue;
            }
            // `first..=tail`, at most `SPILL_AT_ONCE` blocks, leave.
            let mut tail = first;
            let mut moved = 1;
            loop {
                let next = tail.cast::<*mut u8>().read();
                if next.is_null() || moved >= SPILL_AT_ONCE {
                    break;
                }
                tail = next;
                moved += 1;
            }
            last.cast::<*mut u8>().write(tail.cast::<*mut u8>().read());
            moved_any = true;
            let list = &ORPHANS[class];
            let mut head = list.load(Ordering::Relaxed);
            loop {
                tail.cast::<*mut u8>().write(head);
                match list.compare_exchange_weak(head, first, Ordering::Release, Ordering::Relaxed) {
                    Ok(_) => break,
                    Err(h) => head = h,
                }
            }
        }
        (*pool).spill_every = if moved_any { SPILL_EVERY } else { ((*pool).spill_every * 2).min(SPILL_EVERY_MAX) };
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
            spill(pool);
        }
    }
}
