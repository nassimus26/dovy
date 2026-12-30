// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Atomic words and epoch-based reclamation for the lock-free collections
//! of the `sync` package (chapter 28.4).
//!
//! The collections keep their links and counters in the elements of a
//! `List<Int>` that nothing else holds, and change them through these
//! functions, which take the list's block and an element's index. A word
//! may hold a reference to a block: `dovy_rt_word_of` retains a block and
//! gives its address, `dovy_rt_word_ref` retains the block a word names.
//!
//! A reader that loads a word and retains its block must not meet a block
//! that a writer has just released: so a writer that unlinks a block
//! retires it instead, and the release happens two epochs later, once
//! every thread that was inside an operation when it was retired has left
//! it. Each thread has a slot with the epoch it entered at, or 0 outside
//! any operation; the global epoch advances when every busy slot has seen
//! it. An operation never parks, and a preemption poll inside one does not
//! yield ([`inside`]), so a slot is busy for a few steps.
//!
//! Releasing a block may run the `close()` of what it holds, which may take
//! any lock and wait. So a round of releases ([`settle`]) starts only where
//! the fiber is inside no operation and holds no lock: a block retired under
//! a lock stays with the fiber until it holds none (`fiber::retire_later`),
//! so that a variable of the method can't be left with the last reference
//! there, and one retired inside an operation leaves the round to its end.

use crate::{fiber, pool, record, sys};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering, compiler_fence};

const SLOTS: usize = 1024;
/// Retired blocks a slot keeps before it tries to advance the epoch.
const BATCH: usize = 64;

/// What a thread keeps here, on a cache line of its own. All but `state`
/// and `claimed` is touched by the thread alone: its nesting and its
/// retired blocks, as `(block, epoch, number)` in a growable array; the
/// number is the block's in a recorded run (chapter 33.4), else 0.
///
/// The release backend enters and leaves an operation inline on x86-64
/// Linux (`dovy.epoch.enter` and `dovy.epoch.leave`): it reads `depth` and
/// `due` as one word, and `state` after them.
#[repr(C, align(64))]
struct Slot {
    /// How many operations are nested in the first one.
    depth: u32,
    /// 1 when a round of releases waits for the end of the operation.
    due: u32,
    /// `epoch << 1 | 1` while the thread is inside an operation, else 0.
    state: AtomicU64,
    claimed: AtomicBool,
    /// How many blocks were left by the last round: the next comes `BATCH`
    /// blocks later.
    left: usize,
    retired: *mut [u64; 3],
    len: usize,
    cap: usize,
}

/// The global epoch, read by compiled code too.
#[unsafe(export_name = "dovy_rt_epoch")]
static EPOCH: AtomicU64 = AtomicU64::new(1);
static mut ALL: [Slot; SLOTS] = [const {
    Slot {
        depth: 0,
        due: 0,
        claimed: AtomicBool::new(false),
        state: AtomicU64::new(0),
        left: 0,
        retired: core::ptr::null_mut(),
        len: 0,
        cap: 0,
    }
}; SLOTS];
/// How many slots have been claimed.
static USED: AtomicUsize = AtomicUsize::new(0);
/// Whether [`advance`] can have every running thread pass a full barrier,
/// so that entering an operation needs none: 0 not asked yet, 1 no, 2 yes.
/// Read by compiled code too, once the thread has a slot.
#[unsafe(export_name = "dovy_rt_epoch_barrier")]
static BARRIER: AtomicU8 = AtomicU8::new(0);

/// Slot `i`, whose first fields only its thread may touch.
fn numbered(i: usize) -> *mut Slot {
    // SAFETY: `i` is below `SLOTS`.
    unsafe { (&raw mut ALL).cast::<Slot>().add(i) }
}

/// This thread's slot.
#[inline(always)]
fn own() -> *mut Slot {
    let l = sys::epoch_get().cast::<Slot>();
    if l.is_null() { claim() } else { l }
}

/// Asks the system for its barrier. A release build for Linux calls this
/// before `main` in a program that enters an operation: asked for once there
/// are more threads, the system stops the thread that asks for 10 to 30
/// milliseconds, so then nobody asks. A program that enters none never does, since from then
/// on each thread that wakes costs the system more (6% of the time of
/// `tls-handshake`).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_prepare() {
    if BARRIER.load(Ordering::Acquire) == 0 {
        BARRIER.store(if sys::barrier_ready() { 2 } else { 1 }, Ordering::Release);
    }
}

#[cold]
#[inline(never)]
fn claim() -> *mut Slot {
    if crate::SOLO.load(Ordering::Relaxed) {
        dovy_rt_epoch_prepare();
    } else {
        // Too late to ask: each operation pays for a barrier of its own.
        let _ = BARRIER.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed);
    }
    for i in 0..SLOTS {
        let l = numbered(i);
        // SAFETY: an atomic field of a static.
        let claimed = unsafe { &(*l).claimed };
        if claimed.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            USED.fetch_max(i + 1, Ordering::AcqRel);
            sys::epoch_set(l.cast());
            return l;
        }
    }
    sys::write_stderr(b"failure: more than 1024 threads used the concurrent collections\n");
    sys::exit(crate::FAILURE_STATUS)
}

/// The number of this thread's slot.
fn slot() -> usize {
    (own() as usize - (&raw const ALL) as usize) / core::mem::size_of::<Slot>()
}

/// The address of element `index` of the `List<Int>` whose block is
/// `list`.
fn word(list: i64, index: i64) -> &'static AtomicU64 {
    let p = list as usize + crate::LIST_HEAD + index as usize * 8;
    // SAFETY: the caller names an element of a live list of `Int`, which
    // only these functions change while the collection is alive.
    unsafe { &*(p as *const AtomicU64) }
}

// Compiled code makes these five steps with one instruction each, and
// calls these functions only in a program built for a recorded run
// (chapter 33.4), where each step is an ordered operation.

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_load(list: i64, index: i64) -> i64 {
    let step = || word(list, index).load(Ordering::SeqCst) as i64;
    if record::on() { record::atomic(record::LOAD, || (step(), false)) } else { step() }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_store(list: i64, index: i64, value: i64) {
    let step = || word(list, index).store(value as u64, Ordering::SeqCst);
    if record::on() {
        record::atomic(record::STORE, || {
            step();
            (0, false)
        });
    } else {
        step()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_swap(list: i64, index: i64, value: i64) -> i64 {
    let step = || word(list, index).swap(value as u64, Ordering::SeqCst) as i64;
    if record::on() { record::atomic(record::SWAP, || (step(), false)) } else { step() }
}

/// Compare and swap: the value the word had, which is `expected` when it
/// was swapped.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_cas(list: i64, index: i64, expected: i64, value: i64) -> i64 {
    let step = || match word(list, index).compare_exchange(
        expected as u64,
        value as u64,
        Ordering::SeqCst,
        Ordering::SeqCst,
    ) {
        Ok(v) => (v as i64, true),
        Err(v) => (v as i64, false),
    };
    if record::on() { record::atomic(record::CAS, step) } else { step().0 }
}

/// Add with wrapping, giving the value before.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_add(list: i64, index: i64, n: i64) -> i64 {
    let step = || word(list, index).fetch_add(n as u64, Ordering::SeqCst) as i64;
    if record::on() { record::atomic(record::ADD, || (step(), false)) } else { step() }
}

/// A reference to `block` as a word, retained: the word owns it.
///
/// # Safety
/// `block` is null or a live block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_word_of(block: *mut u8) -> i64 {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::dovy_rt_retain(block) };
    block as i64
}

/// The block a word names, retained for the caller: called inside an
/// epoch, so the block is not freed even if another thread unlinks it.
///
/// # Safety
/// `w` is 0 or a word made by `dovy_rt_word_of` and not yet released.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_word_ref(w: i64) -> *mut u8 {
    let block = w as usize as *mut u8;
    // SAFETY: guaranteed by the caller.
    unsafe { crate::dovy_rt_retain(block) };
    block
}

/// Give up a word's reference now: the collection is being destroyed, so
/// no reader can still reach the block through it. A negative word is the
/// object an `Atomic` could not publish, another fiber having changed the
/// value first: its reference is given up and the retry counted (20.10).
///
/// # Safety
/// As for `dovy_rt_word_ref`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_word_release(w: i64) {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::dovy_rt_release(w.unsigned_abs() as usize as *mut u8) }
    if w < 0 {
        crate::counters::count(crate::counters::C::AtomicRetries);
    }
}

/// Which stripe of a striped counter this thread adds to.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stripe() -> i64 {
    // Which stripe an `add` went to decides whether a sum read meanwhile
    // holds it: an input of a recorded run.
    if record::on() { record::stripe(slot() as i64) } else { slot() as i64 }
}

/// Enter an operation: blocks retired from now on are not freed until it
/// leaves. Operations nest.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_enter() {
    if record::replaying() {
        // A fiber waits for its turn inside an operation, and others run
        // on the same thread meanwhile: counted by fiber. No epoch is
        // kept: a retired block is released where the recording did.
        fiber::depth(fiber::EPOCHS, 1);
        return;
    }
    let l = own();
    // SAFETY: this thread's own slot.
    unsafe {
        let state = &(*l).state;
        if state.load(Ordering::Relaxed) != 0 {
            (*l).depth += 1;
            return;
        }
        // With one thread nothing else can advance the epoch or release a
        // block meanwhile, so the slot needs no fence; the first thread
        // started clears `SOLO` from this thread, before it runs.
        if crate::SOLO.load(Ordering::Relaxed) {
            state.store(EPOCH.load(Ordering::Relaxed) << 1 | 1, Ordering::Relaxed);
            return;
        }
        // What the operation reads must come after the slot is seen busy.
        // Where `advance` has every thread pass a barrier before it looks,
        // the compiler's order is enough: a slot it does not see busy then
        // belongs to an operation that reads what was unlinked before.
        let light = BARRIER.load(Ordering::Relaxed) == 2;
        loop {
            let e = EPOCH.load(Ordering::SeqCst);
            if light {
                state.store(e << 1 | 1, Ordering::Relaxed);
                compiler_fence(Ordering::SeqCst);
            } else {
                state.store(e << 1 | 1, Ordering::SeqCst);
            }
            if EPOCH.load(Ordering::SeqCst) == e {
                return;
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_leave() {
    if record::replaying() {
        if fiber::depth(fiber::EPOCHS, -1) == 0 {
            ease();
        }
        return;
    }
    let l = own();
    // SAFETY: this thread's own slot.
    unsafe {
        if (*l).depth != 0 {
            (*l).depth -= 1;
            return;
        }
        // Release is enough: what the operation read happens before
        // `advance` sees the slot free, and so before any release.
        (*l).state.store(0, Ordering::Release);
        if (*l).due != 0 {
            (*l).due = 0;
            ease();
        }
    }
}

/// A round of releases is due: now, or once the fiber holds no lock and is
/// inside no operation.
#[cold]
#[inline(never)]
fn ease() {
    if !fiber::holds_lock() && !inside() {
        settle();
    } else if !record::replaying() {
        // SAFETY: this thread's own slot.
        unsafe { (*own()).due = 1 };
    }
}

/// Release the retired blocks that no operation can still hold. The fiber
/// holds no lock and is inside no operation.
fn settle() {
    if record::replaying() {
        // SAFETY: a replay runs its fibers on one thread, one at a time.
        unsafe {
            if KEPT_COUNT == 0 {
                return;
            }
            let depth = fiber::depth(fiber::RECLAIMS, 0) + 1;
            if let Some(first) = record::reclaim_turn(depth, true) {
                fiber::depth(fiber::RECLAIMS, 1);
                release_kept(first);
                while let Some(next) = record::reclaim_turn(depth, false) {
                    release_kept(next);
                }
                fiber::depth(fiber::RECLAIMS, -1);
            }
        }
        return;
    }
    let l = own();
    // SAFETY: this thread's own slot; a release may retire more, or park
    // the fiber, which goes on on another thread, so the slot is looked up
    // again after it.
    unsafe {
        (*l).left = (*l).len;
        advance();
        reclaim(EPOCH.load(Ordering::SeqCst));
        let l = own();
        (*l).left = (*l).len;
    }
}

/// Whether this thread is inside an operation. A fiber does not yield
/// there: it could go on on another thread, and leave the operation on a
/// slot it did not enter, while the blocks it still reads are freed.
pub(crate) fn inside() -> bool {
    if record::replaying() {
        return fiber::depth(fiber::EPOCHS, 0) != 0;
    }
    let l = sys::epoch_get().cast::<Slot>();
    // SAFETY: this thread's own slot.
    !l.is_null() && unsafe { (*l).state.load(Ordering::Relaxed) != 0 }
}

/// Release the word's block once no operation that might hold it is left.
///
/// # Safety
/// As for `dovy_rt_word_ref`; the word is no longer reachable from the
/// collection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_word_retire(w: i64) {
    if w != 0 && !fiber::retire_later(w) {
        // SAFETY: guaranteed by the caller.
        unsafe { retire(w) };
    }
}

/// Retire the word `w`, which is not 0; the fiber holds no lock.
///
/// # Safety
/// As for [`dovy_rt_word_retire`].
pub(crate) unsafe fn retire(w: i64) {
    if w < 0 {
        // Nothing reads it: it waited for the locks only.
        // SAFETY: guaranteed by the caller.
        unsafe { crate::dovy_rt_release(w.unsigned_abs() as usize as *mut u8) };
        return;
    }
    // In a recorded run the block has a number, and its release is an
    // ordered operation: what its destruction does comes after it.
    let number = if record::on() { record::retired() } else { 0 };
    if record::replaying() {
        // SAFETY: a replay runs its fibers on one thread, one at a time.
        unsafe { keep_retired(number, w as u64) };
        ease();
        return;
    }
    let l = own();
    // SAFETY: this thread's own slot and array.
    unsafe {
        if (*l).len == (*l).cap {
            let cap = ((*l).cap * 2).max(BATCH);
            let bytes = cap * 24;
            let p = if (*l).retired.is_null() { pool::alloc(bytes) } else { pool::realloc((*l).retired.cast(), bytes) };
            if p.is_null() {
                sys::write_stderr(b"failure: out of memory\n");
                sys::exit(crate::FAILURE_STATUS);
            }
            (*l).retired = p.cast();
            (*l).cap = cap;
        }
        *(*l).retired.add((*l).len) = [w as u64, EPOCH.load(Ordering::SeqCst), number];
        (*l).len += 1;
        if (*l).len >= (*l).left + BATCH {
            ease();
        }
    }
}

/// Move the epoch on if every busy thread has seen the current one.
fn advance() {
    let e = EPOCH.load(Ordering::SeqCst);
    if BARRIER.load(Ordering::Relaxed) == 2 && !crate::SOLO.load(Ordering::Relaxed) {
        sys::barrier();
    }
    let used = USED.load(Ordering::Acquire);
    for i in 0..used {
        // SAFETY: an atomic field of a static.
        let st = unsafe { (*numbered(i)).state.load(Ordering::SeqCst) };
        if st & 1 != 0 && st >> 1 != e {
            return;
        }
    }
    let _ = EPOCH.compare_exchange(e, e + 1, Ordering::SeqCst, Ordering::Relaxed);
}

/// Release the blocks of the slot of the thread the fiber runs on that were
/// retired two epochs or more before `now`.
/// Releasing may destroy blocks whose drop retires more, onto the same
/// array, so the ready ones are moved out first, a few at a time.
///
/// # Safety
/// The fiber is inside no operation.
unsafe fn reclaim(now: u64) {
    // Recording: each release says how deep in releases it is, and
    // whether it is the first of this round.
    let recorded = record::on();
    let depth = if recorded { fiber::depth(fiber::RECLAIMS, 1) } else { 0 };
    let mut first = true;
    loop {
        let mut ready = [[0u64; 2]; 16];
        let mut n = 0;
        // A `close()` that waited may have gone on on another thread: what
        // is left on the first one's array is for that thread.
        let l = own();
        // SAFETY: guaranteed by the caller.
        unsafe {
            let mut keep = 0;
            for k in 0..(*l).len {
                let e = *(*l).retired.add(k);
                if n < ready.len() && e[1] + 2 <= now {
                    ready[n] = [e[0], e[2]];
                    n += 1;
                } else {
                    *(*l).retired.add(keep) = e;
                    keep += 1;
                }
            }
            (*l).len = keep;
            // Said here: a `close()` may leave this thread for another.
            (*l).left = keep;
        }
        if n == 0 {
            break;
        }
        for &[b, number] in &ready[..n] {
            if recorded {
                record::reclaimed(number, depth, first);
                first = false;
            }
            // SAFETY: no operation can still hold the block.
            unsafe { crate::dovy_rt_release(b as usize as *mut u8) };
        }
    }
    if recorded {
        fiber::depth(fiber::RECLAIMS, -1);
    }
}

/// Replaying: the blocks retired and not released yet, by number (0 once
/// released), and the room there.
static mut KEPT: *mut u64 = core::ptr::null_mut();
static mut KEPT_ROOM: usize = 0;
static mut KEPT_LEN: usize = 0;
/// How many of them are not released yet.
static mut KEPT_COUNT: usize = 0;

/// Replaying: the block of the word `w` was retired with `number`.
///
/// # Safety
/// A replay: its fibers run on one thread, one at a time.
unsafe fn keep_retired(number: u64, w: u64) {
    let at = number as usize;
    // SAFETY: guaranteed by the caller; the array came from `pool::alloc`.
    unsafe {
        if at >= KEPT_ROOM {
            let room = (at + 1).max(KEPT_ROOM * 2).max(BATCH);
            let p = if KEPT.is_null() { pool::alloc(room * 8) } else { pool::realloc(KEPT.cast(), room * 8) };
            if p.is_null() {
                sys::write_stderr(b"failure: out of memory\n");
                sys::exit(crate::FAILURE_STATUS);
            }
            KEPT = p.cast();
            for k in KEPT_ROOM..room {
                *KEPT.add(k) = 0;
            }
            KEPT_ROOM = room;
        }
        *KEPT.add(at) = w;
        KEPT_COUNT += 1;
        KEPT_LEN = KEPT_LEN.max(at + 1);
    }
}

/// Replaying: release the retired block `number`, as the recording did
/// here.
///
/// # Safety
/// As for [`keep_retired`].
unsafe fn release_kept(number: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let at = number as usize;
        if at < KEPT_LEN {
            let w = core::mem::replace(&mut *KEPT.add(at), 0);
            if w != 0 {
                KEPT_COUNT -= 1;
                crate::dovy_rt_release(w as usize as *mut u8);
            }
        }
    }
}

/// Release every block retired so far, whether there was any: the program
/// is ending and no task runs. Before the leak check.
///
/// The lists are emptied first, and what they held released after: a
/// `close()` may start a task, which retires blocks from its own thread
/// meanwhile. Those are for the next call, once that task has ended.
pub(crate) fn flush() -> bool {
    if record::replaying() {
        // SAFETY: the end of a replay, on the thread that ran it.
        return unsafe { flush_recorded() };
    }
    let used = USED.load(Ordering::Acquire);
    // SAFETY: no other thread runs operations now; the arrays came from
    // `pool::alloc`, and so does the one they are copied to.
    unsafe {
        let count: usize = (0..used).map(|i| (*numbered(i)).len).sum();
        let all: *mut [u64; 3] = if count == 0 { core::ptr::null_mut() } else { pool::alloc(count * 24).cast() };
        if all.is_null() && count > 0 {
            sys::write_stderr(b"failure: out of memory\n");
            sys::exit(crate::FAILURE_STATUS);
        }
        let mut n = 0;
        for i in 0..used {
            let l = numbered(i);
            if !(*l).retired.is_null() {
                core::ptr::copy_nonoverlapping((*l).retired, all.add(n), (*l).len);
                n += (*l).len;
                pool::dealloc((*l).retired.cast());
                (*l).retired = core::ptr::null_mut();
                (*l).len = 0;
                (*l).cap = 0;
            }
            (*l).left = 0;
        }
        if count == 0 {
            return false;
        }
        let recorded = record::on();
        let depth = if recorded { fiber::depth(fiber::RECLAIMS, 1) } else { 0 };
        for k in 0..count {
            let [b, _, number] = *all.add(k);
            if recorded {
                record::reclaimed(number, depth, k == 0);
            }
            crate::dovy_rt_release(b as usize as *mut u8);
        }
        if recorded {
            fiber::depth(fiber::RECLAIMS, -1);
        }
        pool::dealloc(all.cast());
    }
    true
}

/// Whether blocks were retired since [`flush`]: at the end of the program,
/// by a `close()` that something else released.
pub(crate) fn left() -> bool {
    if record::replaying() {
        // SAFETY: the end of a replay, on the thread that ran it.
        return unsafe { (0..KEPT_LEN).any(|at| *KEPT.add(at) != 0) };
    }
    // SAFETY: no other thread runs operations now.
    (0..USED.load(Ordering::Acquire)).any(|i| unsafe { (*numbered(i)).len != 0 })
}

/// Replaying: what [`flush`] released in the recording, or else what the
/// recording did not come to release: one that stopped being exact, or was
/// cut.
///
/// # Safety
/// As for [`keep_retired`].
unsafe fn flush_recorded() -> bool {
    let mut any = false;
    // SAFETY: guaranteed by the caller.
    unsafe {
        fiber::depth(fiber::RECLAIMS, 1);
        // This round only: the next one is of the next call.
        while let Some(number) = record::reclaim_turn(1, !any) {
            release_kept(number);
            any = true;
        }
        fiber::depth(fiber::RECLAIMS, -1);
        if any {
            return true;
        }
        let mut at = 0;
        while at < KEPT_LEN {
            any |= *KEPT.add(at) != 0;
            release_kept(at as u64);
            at += 1;
        }
        if !KEPT.is_null() {
            pool::dealloc(KEPT.cast());
            KEPT = core::ptr::null_mut();
            KEPT_ROOM = 0;
            KEPT_LEN = 0;
        }
    }
    any
}
