// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The cycle collector (chapter 10.5): synchronous trial deletion.
//!
//! Reference counting frees a block when its last reference goes, but
//! blocks that reference each other in a cycle keep their counts above
//! zero after the program drops them. When a reference to a block of a type
//! that can form cycles is released and others remain, the block becomes a
//! candidate root. Collection then works on the candidates only:
//!
//! 1. Mark gray: from each candidate, subtract every reference that comes
//!    from a block reachable from it.
//! 2. Scan: a gray block whose count is still above zero is referenced from
//!    outside, so it and everything it reaches are restored (black). The
//!    rest are white: only referenced from within.
//! 3. Free the white blocks: their references are restored, each is held
//!    once more by the collector, their contents are released, then the
//!    collector's reference is dropped, which frees them.
//!
//! A candidate is held by a weak reference, so its memory stays until the
//! collector looks at it even if it is freed meanwhile.

use crate::{ATOMIC, BUFFERED, COLOR, COLOR_SHIFT, Header, IMMORTAL, STRONG};

const BLACK: u64 = 0;
const GRAY: u64 = 1;
const WHITE: u64 = 2;
const PURPLE: u64 = 3;

/// Collect once this many candidates are waiting.
const THRESHOLD: usize = 10_000;

/// Look for candidates that need no collection every this many: most
/// candidates die or are taken again soon after they are buffered, and a
/// dead one keeps its memory (not its contents) until it leaves the
/// buffer. Without this, a long-lived fiber held up to `THRESHOLD` dead
/// blocks, and a server with many such fibers grew by hundreds of
/// megabytes before any collection.
const PURGE_EVERY: usize = 1024;

/// Drop from the current fiber's candidates the blocks that died (their
/// memory goes) and those taken again since they were buffered (no longer
/// purple): the collector would drop both first. What is left are the
/// candidates still worth a collection.
fn purge() {
    // SAFETY: every root is kept by its weak reference; a block let go
    // here is no longer in the buffer.
    unsafe {
        state().roots.retain(|b| {
            if color(b) == PURPLE && strong(b) > 0 {
                return true;
            }
            (*header(b)).count &= !BUFFERED;
            crate::dovy_rt_weak_release(b);
            false
        });
    }
}

pub(crate) use crate::blocks::Blocks;

/// A fiber's collector: the candidates among the blocks it owns
/// (chapter 10.12, C3). Only the fiber itself touches it, on whatever
/// thread runs it; at `await` the candidates of a finished task go to the
/// fiber that takes its result, with the objects themselves.
pub struct State {
    roots: Blocks,
    /// Where `visit` puts the blocks a block references.
    found: Blocks,
    collecting: bool,
}

impl State {
    pub const fn new() -> Self {
        State { roots: Blocks::new(), found: Blocks::new(), collecting: false }
    }
}

/// The current fiber's collector.
fn state() -> &'static mut State {
    // SAFETY: each fiber's state is used only by that fiber, and no
    // reference to it is held across a call that takes another.
    unsafe { &mut *crate::fiber::cycles() }
}

/// Take over the candidates of `from`, a finished fiber's collector whose
/// objects now belong to the current fiber, and free its buffers.
///
/// # Safety
/// `from` belongs to a fiber that has finished, and whose end
/// synchronized with the current fiber.
pub(crate) unsafe fn adopt(from: *mut State) {
    // SAFETY: guaranteed by the caller.
    let from = unsafe { &mut *from };
    let st = state();
    while let Some(b) = from.roots.pop() {
        st.roots.push(b);
    }
    from.roots = Blocks::new();
    from.found = Blocks::new();
    if st.roots.len >= THRESHOLD && !st.collecting {
        collect_if_linked();
    }
}

fn header(b: *mut u8) -> *mut Header {
    b.cast()
}

fn color(b: *mut u8) -> u64 {
    // SAFETY: `b` is a live block.
    unsafe { ((*header(b)).count & COLOR) >> COLOR_SHIFT }
}

fn set_color(b: *mut u8, c: u64) {
    // SAFETY: `b` is a live block.
    unsafe { (*header(b)).count = ((*header(b)).count & !COLOR) | (c << COLOR_SHIFT) };
}

fn strong(b: *mut u8) -> u64 {
    // SAFETY: `b` is a live block.
    unsafe { (*header(b)).count & STRONG }
}

/// Add `d` (1 or -1) to a block's strong count, leaving its other bits.
fn adjust(b: *mut u8, d: i64) {
    // SAFETY: `b` is a live block; the count stays within its 32 bits.
    unsafe { (*header(b)).count = (*header(b)).count.wrapping_add_signed(d) };
}

unsafe extern "C" fn visit(b: *mut u8) {
    // SAFETY: `b` is null or a block; immortal blocks never change.
    // Blocks other threads may hold change only atomically, so they stay
    // out of the graph: a cycle through one is not collected.
    if !b.is_null() && crate::load(b.cast()) & (IMMORTAL | ATOMIC) == 0 {
        state().found.push(b);
    }
}

/// The blocks `b` references, appended to `out`.
fn children(b: *mut u8, out: &mut Blocks) {
    // SAFETY: `b` is a live block; its type information, if any, was
    // emitted by the compiler for it.
    unsafe {
        let info = (*header(b)).info;
        if info.is_null() {
            return;
        }
        let Some(trace) = (*info).trace else { return };
        // No reference to `found` is held across the call, which adds to it.
        let start = state().found.len;
        trace(b, visit);
        let found = &mut state().found;
        for i in start..found.len {
            out.push(found.get(i));
        }
        found.len = start;
    }
}

/// Count `root`, and every block reachable from it, atomically from now on:
/// a concurrent stage of a sequence (chapter 28.7) is about to hand it to a
/// task that runs beside the fibers still holding parts of it. The walk
/// stops at the blocks counted so already, which hold only such blocks. As
/// for all of those, a cycle through one of them is not collected.
///
/// # Safety
/// `root` is null or a live block, and only the current fiber uses it, and
/// what it reaches and is not counted atomically.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_hand_over(root: *mut u8) {
    // SAFETY: guaranteed by the caller; `children` gives live blocks.
    unsafe {
        if root.is_null() || crate::load(header(root)) & (IMMORTAL | ATOMIC) != 0 {
            return;
        }
        let mut buffered = false;
        let mut stack = Blocks::new();
        stack.push(root);
        while let Some(b) = stack.pop() {
            let c = (*header(b)).count;
            if c & ATOMIC != 0 {
                // Reached twice.
                continue;
            }
            buffered |= c & BUFFERED != 0;
            (*header(b)).count = (c & !COLOR) | ATOMIC;
            children(b, &mut stack);
        }
        if buffered {
            // This fiber's collector lets go of them while no other fiber
            // holds them: it changes their counts as plain words.
            state().roots.retain(|b| {
                if (*header(b)).count & ATOMIC == 0 {
                    return true;
                }
                (*header(b)).count &= !BUFFERED;
                crate::dovy_rt_weak_release(b);
                false
            });
        }
    }
}

/// Called by `release` when a block of a cyclic type keeps references: it
/// may now be garbage held only by a cycle.
// Inlined into the release paths: what a program without the collector
// links is that bookkeeping, never the collector itself (chapter 23.7).
#[inline(always)]
pub(crate) fn candidate(b: *mut u8) {
    // SAFETY: `b` is a live block.
    unsafe {
        if state().collecting && color(b) == WHITE {
            return;
        }
        set_color(b, PURPLE);
        let h = header(b);
        if (*h).count & BUFFERED == 0 {
            (*h).count |= BUFFERED;
            crate::dovy_rt_weak_retain(b);
            let st = state();
            st.roots.push(b);
            if st.roots.len % PURGE_EVERY == 0 && !st.collecting {
                purge_if_linked();
            }
            if st.roots.len >= THRESHOLD && !st.collecting {
                collect_if_linked();
            }
        }
    }
}

/// The collector, once a program with a type that can be part of a cycle
/// asked for it: otherwise nothing names [`collect`], and the linker
/// leaves it out (chapter 23.7).
static COLLECT: core::sync::atomic::AtomicPtr<()> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

/// Link the cycle collector: called first by the entry point of a program
/// that needs it, and by a C library's set-up.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_use_cycles() {
    // Opaque to the optimizer: seeing the one value ever stored, it would
    // call `collect` directly, and link it into every program.
    let f = core::hint::black_box(work as fn(bool) as *mut ());
    COLLECT.store(f, core::sync::atomic::Ordering::Release);
}

/// Run the collector, if the program linked it.
pub(crate) fn collect_if_linked() {
    let f = COLLECT.load(core::sync::atomic::Ordering::Acquire);
    if !f.is_null() {
        // SAFETY: only `dovy_rt_use_cycles` stores here, a `fn(bool)`.
        let f: fn(bool) = unsafe { core::mem::transmute(f) };
        f(true);
    }
}

/// Drop the candidates that need no collection, if the program linked the
/// collector: one that did not has no type whose blocks are candidates.
fn purge_if_linked() {
    let f = COLLECT.load(core::sync::atomic::Ordering::Acquire);
    if !f.is_null() {
        // SAFETY: as in `collect_if_linked`.
        let f: fn(bool) = unsafe { core::mem::transmute(f) };
        f(false);
    }
}

/// What `COLLECT` holds: a collection, or `purge` alone.
fn work(all: bool) {
    if all {
        collect();
    } else {
        purge();
    }
}

/// Free every garbage cycle reachable from the candidates.
pub(crate) fn collect() {
    // SAFETY: every block handled is live, or kept by the candidate's weak
    // reference.
    unsafe {
        if state().collecting || state().roots.len == 0 {
            return;
        }
        state().collecting = true;
        let since = crate::sys::now();
        let mut roots = core::mem::replace(&mut state().roots, Blocks::new());
        let mut candidates = Blocks::new();
        let mut stack = Blocks::new();
        while let Some(b) = roots.pop() {
            if color(b) == PURPLE && strong(b) > 0 {
                candidates.push(b);
            } else {
                (*header(b)).count &= !BUFFERED;
                crate::dovy_rt_weak_release(b);
            }
        }
        // Only once every root is sorted: marking changes the counts that
        // decide whether a dropped root is freed.
        for i in 0..candidates.len {
            mark_gray(candidates.get(i), &mut stack);
        }
        for i in 0..candidates.len {
            scan(candidates.get(i), &mut stack);
        }
        for i in 0..candidates.len {
            (*header(candidates.get(i))).count &= !BUFFERED;
        }
        let mut white = Blocks::new();
        for i in 0..candidates.len {
            collect_white(candidates.get(i), &mut white, &mut stack);
        }
        let freed = white.len as u64;
        free_white(&white, &mut stack);
        for i in 0..candidates.len {
            crate::dovy_rt_weak_release(candidates.get(i));
        }
        state().collecting = false;
        crate::counters::cycle_run(candidates.len as u64, freed, crate::sys::now().saturating_sub(since));
    }
    // Releases while freeing may have found new candidates.
    if state().roots.len >= THRESHOLD {
        collect();
    }
}

/// Subtract the references from within the graph reachable from `root`.
fn mark_gray(root: *mut u8, stack: &mut Blocks) {
    stack.push(root);
    while let Some(b) = stack.pop() {
        if color(b) == GRAY {
            continue;
        }
        set_color(b, GRAY);
        let start = stack.len;
        children(b, stack);
        for i in start..stack.len {
            adjust(stack.get(i), -1);
        }
    }
}

/// Restore what is referenced from outside; mark the rest white.
fn scan(root: *mut u8, stack: &mut Blocks) {
    stack.push(root);
    while let Some(b) = stack.pop() {
        if color(b) != GRAY {
            continue;
        }
        if strong(b) > 0 {
            scan_black(b);
        } else {
            set_color(b, WHITE);
            children(b, stack);
        }
    }
}

/// `root` is referenced from outside: it and what it reaches get their
/// references back.
fn scan_black(root: *mut u8) {
    let mut stack = Blocks::new();
    set_color(root, BLACK);
    stack.push(root);
    let mut kids = Blocks::new();
    while let Some(b) = stack.pop() {
        children(b, &mut kids);
        while let Some(c) = kids.pop() {
            adjust(c, 1);
            if color(c) != BLACK {
                set_color(c, BLACK);
                stack.push(c);
            }
        }
    }
}

fn collect_white(root: *mut u8, white: &mut Blocks, stack: &mut Blocks) {
    stack.push(root);
    while let Some(b) = stack.pop() {
        // SAFETY: `b` is live.
        if color(b) != WHITE || unsafe { (*header(b)).count } & BUFFERED != 0 {
            continue;
        }
        set_color(b, BLACK);
        white.push(b);
        children(b, stack);
    }
}

/// Free the garbage blocks: each is kept by one reference of the collector
/// while the contents of all of them are released, then that reference
/// goes.
fn free_white(white: &Blocks, kids: &mut Blocks) {
    for i in 0..white.len {
        let b = white.get(i);
        set_color(b, WHITE);
        children(b, kids);
        while let Some(c) = kids.pop() {
            adjust(c, 1);
        }
    }
    for i in 0..white.len {
        adjust(white.get(i), 1);
    }
    // Every member is closed before any member's fields are released, so a
    // `close()` can still read the others (chapter 10.12).
    for i in 0..white.len {
        let b = white.get(i);
        // SAFETY: `b` is live and held by the collector.
        unsafe {
            let info = (*header(b)).info;
            if !info.is_null()
                && let Some(close) = (*info).close
            {
                close(header(b));
                crate::effect_gone();
            }
        }
    }
    for i in 0..white.len {
        let b = white.get(i);
        // SAFETY: `b` is live and held by the collector; its contents are
        // released once, then it has no type information left to drop.
        unsafe {
            let info = (*header(b)).info;
            if !info.is_null()
                && let Some(drop) = (*info).drop
            {
                drop(header(b), core::ptr::null_mut(), 0);
            }
            (*header(b)).info = core::ptr::null();
        }
    }
    for i in 0..white.len {
        let b = white.get(i);
        set_color(b, BLACK);
        // SAFETY: the collector's reference.
        unsafe { crate::dovy_rt_release(b) };
    }
}
