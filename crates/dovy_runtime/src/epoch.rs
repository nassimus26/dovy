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

use crate::{pool, sys};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const SLOTS: usize = 1024;
/// Retired blocks a slot keeps before it tries to advance the epoch.
const BATCH: usize = 64;

struct Slot {
    /// `epoch << 1 | 1` while the thread is inside an operation, else 0.
    state: AtomicU64,
    claimed: AtomicBool,
}

/// What only the slot's thread touches: its nesting and its retired
/// blocks, as `(block, epoch)` pairs in a growable array.
struct Local {
    depth: u32,
    retired: *mut [u64; 2],
    len: usize,
    cap: usize,
}

static EPOCH: AtomicU64 = AtomicU64::new(1);
static STATES: [Slot; SLOTS] = [const { Slot { state: AtomicU64::new(0), claimed: AtomicBool::new(false) } }; SLOTS];
static mut LOCALS: [Local; SLOTS] =
    [const { Local { depth: 0, retired: core::ptr::null_mut(), len: 0, cap: 0 } }; SLOTS];
/// The thread-local key holding this thread's slot number plus one, made
/// by the first thread that needs it: 0 not yet, 1 being made, 2 made.
static KEY_STATE: AtomicUsize = AtomicUsize::new(0);
static mut KEY: usize = 0;
/// How many slots have been claimed.
static USED: AtomicUsize = AtomicUsize::new(0);

/// This thread's slot.
fn slot() -> usize {
    if KEY_STATE.load(Ordering::Acquire) != 2 {
        if KEY_STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            // SAFETY: only this thread writes `KEY`, before publishing it.
            unsafe { KEY = sys::tls_new() };
            KEY_STATE.store(2, Ordering::Release);
        } else {
            while KEY_STATE.load(Ordering::Acquire) != 2 {
                core::hint::spin_loop();
            }
        }
    }
    // SAFETY: `KEY` is set once the state is 2.
    let key = unsafe { KEY };
    let v = sys::tls_get(key) as usize;
    if v != 0 {
        return v - 1;
    }
    for (i, s) in STATES.iter().enumerate() {
        if s.claimed.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            USED.fetch_max(i + 1, Ordering::AcqRel);
            sys::tls_set(key, (i + 1) as *mut u8);
            return i;
        }
    }
    sys::write_stderr(b"failure: more than 1024 threads used the concurrent collections\n");
    sys::exit(crate::FAILURE_STATUS)
}

fn local(i: usize) -> *mut Local {
    // SAFETY: slot `i` belongs to this thread.
    unsafe { (&raw mut LOCALS).cast::<Local>().add(i) }
}

/// The address of element `index` of the `List<Int>` whose block is
/// `list`.
fn word(list: i64, index: i64) -> &'static AtomicU64 {
    let p = list as usize + crate::LIST_HEAD + index as usize * 8;
    // SAFETY: the caller names an element of a live list of `Int`, which
    // only these functions change while the collection is alive.
    unsafe { &*(p as *const AtomicU64) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_load(list: i64, index: i64) -> i64 {
    word(list, index).load(Ordering::SeqCst) as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_store(list: i64, index: i64, value: i64) {
    word(list, index).store(value as u64, Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_swap(list: i64, index: i64, value: i64) -> i64 {
    word(list, index).swap(value as u64, Ordering::SeqCst) as i64
}

/// Compare and swap: the value the word had, which is `expected` when it
/// was swapped.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_cas(list: i64, index: i64, expected: i64, value: i64) -> i64 {
    match word(list, index).compare_exchange(expected as u64, value as u64, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(v) | Err(v) => v as i64,
    }
}

/// Add with wrapping, giving the value before.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_add(list: i64, index: i64, n: i64) -> i64 {
    word(list, index).fetch_add(n as u64, Ordering::SeqCst) as i64
}

/// A reference to `block` as a word, retained: the word owns it.
///
/// # Safety
/// `block` is null or a live block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_word_of(block: *mut u8) -> i64 {
    if crate::record::on() {
        crate::record::outside(ATOMIC);
    }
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

/// What a recorded run says where it meets an atomic (chapter 33.4): the
/// operations on the words themselves are instructions in compiled code,
/// which the runtime does not see, so the mark is where an atomic value
/// or collection takes a reference, a stripe or an epoch, which each of
/// them does before its first operation.
const ATOMIC: &[u8] = b"an atomic or a lock-free collection (their order is not recorded yet)";

/// Which stripe of a striped counter this thread adds to.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stripe() -> i64 {
    if crate::record::on() {
        crate::record::outside(ATOMIC);
    }
    slot() as i64
}

/// Enter an operation: blocks retired from now on are not freed until it
/// leaves. Operations nest.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_enter() {
    if crate::record::on() {
        crate::record::outside(ATOMIC);
    }
    let i = slot();
    let l = local(i);
    // SAFETY: this thread's own slot.
    unsafe {
        (*l).depth += 1;
        if (*l).depth > 1 {
            return;
        }
    }
    // With one thread nothing else can advance the epoch or release a
    // block meanwhile, so the slot needs no fence; the first thread
    // started clears `SOLO` from this thread, before it runs.
    if crate::SOLO.load(Ordering::Relaxed) {
        STATES[i].state.store(EPOCH.load(Ordering::Relaxed) << 1 | 1, Ordering::Relaxed);
        return;
    }
    loop {
        let e = EPOCH.load(Ordering::SeqCst);
        STATES[i].state.store(e << 1 | 1, Ordering::SeqCst);
        if EPOCH.load(Ordering::SeqCst) == e {
            return;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_leave() {
    let i = slot();
    let l = local(i);
    // SAFETY: this thread's own slot.
    unsafe {
        (*l).depth -= 1;
        if (*l).depth == 0 {
            // Release is enough: what the operation read happens before
            // `advance` sees the slot free, and so before any release.
            STATES[i].state.store(0, Ordering::Release);
        }
    }
}

/// Whether this thread is inside an operation. A fiber does not yield
/// there: it could go on on another thread, and leave the operation on a
/// slot it did not enter, while the blocks it still reads are freed.
pub(crate) fn inside() -> bool {
    if KEY_STATE.load(Ordering::Acquire) != 2 {
        return false;
    }
    // SAFETY: `KEY` is set once the state is 2.
    let v = sys::tls_get(unsafe { KEY }) as usize;
    // SAFETY: this thread's own slot.
    v != 0 && unsafe { (*local(v - 1)).depth != 0 }
}

/// Release the word's block once no operation that might hold it is left.
///
/// # Safety
/// As for `dovy_rt_word_ref`; the word is no longer reachable from the
/// collection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_word_retire(w: i64) {
    if w == 0 {
        return;
    }
    let l = local(slot());
    // SAFETY: this thread's own slot and array.
    unsafe {
        if (*l).len == (*l).cap {
            let cap = ((*l).cap * 2).max(BATCH);
            let bytes = cap * 16;
            let p = if (*l).retired.is_null() { pool::alloc(bytes) } else { pool::realloc((*l).retired.cast(), bytes) };
            if p.is_null() {
                sys::write_stderr(b"failure: out of memory\n");
                sys::exit(crate::FAILURE_STATUS);
            }
            (*l).retired = p.cast();
            (*l).cap = cap;
        }
        *(*l).retired.add((*l).len) = [w as u64, EPOCH.load(Ordering::SeqCst)];
        (*l).len += 1;
        if (*l).len.is_multiple_of(BATCH) {
            advance();
            reclaim(l, EPOCH.load(Ordering::SeqCst));
        }
    }
}

/// Move the epoch on if every busy thread has seen the current one.
fn advance() {
    let e = EPOCH.load(Ordering::SeqCst);
    let used = USED.load(Ordering::Acquire);
    for s in &STATES[..used] {
        let st = s.state.load(Ordering::SeqCst);
        if st & 1 != 0 && st >> 1 != e {
            return;
        }
    }
    let _ = EPOCH.compare_exchange(e, e + 1, Ordering::SeqCst, Ordering::Relaxed);
}

/// Release the blocks of `l` retired two epochs or more before `now`.
/// Releasing may destroy blocks whose drop retires more, onto the same
/// array, so the ready ones are moved out first, a few at a time.
///
/// # Safety
/// `l` is this thread's own `Local`, or every thread is done (at exit).
unsafe fn reclaim(l: *mut Local, now: u64) {
    loop {
        let mut ready = [0u64; 16];
        let mut n = 0;
        // SAFETY: guaranteed by the caller.
        unsafe {
            let mut keep = 0;
            for k in 0..(*l).len {
                let e = *(*l).retired.add(k);
                if n < ready.len() && e[1] + 2 <= now {
                    ready[n] = e[0];
                    n += 1;
                } else {
                    *(*l).retired.add(keep) = e;
                    keep += 1;
                }
            }
            (*l).len = keep;
        }
        if n == 0 {
            return;
        }
        for &b in &ready[..n] {
            // SAFETY: no operation can still hold the block.
            unsafe { crate::dovy_rt_release(b as usize as *mut u8) };
        }
    }
}

/// Release every retired block: the program is ending and no operation is
/// running. Before the leak check.
pub(crate) fn flush() {
    let used = USED.load(Ordering::Acquire);
    loop {
        let mut any = false;
        for i in 0..used {
            let l = local(i);
            // SAFETY: no other thread runs operations now.
            unsafe {
                if (*l).len > 0 {
                    any = true;
                    reclaim(l, u64::MAX);
                }
            }
        }
        if !any {
            break;
        }
    }
    for i in 0..used {
        let l = local(i);
        // SAFETY: as above; the arrays came from `pool::alloc`.
        unsafe {
            if !(*l).retired.is_null() {
                pool::dealloc((*l).retired.cast());
                (*l).retired = core::ptr::null_mut();
                (*l).cap = 0;
            }
        }
    }
}
