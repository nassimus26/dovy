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

use crate::sys;
use crate::{BUFFERED, COLOR, COLOR_SHIFT, Header, IMMORTAL, STRONG};

const BLACK: u64 = 0;
const GRAY: u64 = 1;
const WHITE: u64 = 2;
const PURPLE: u64 = 3;

/// Collect once this many candidates are waiting.
const THRESHOLD: usize = 10_000;

/// A growable array of block addresses, outside the counted heap.
struct Blocks {
    ptr: *mut *mut u8,
    len: usize,
    cap: usize,
}

impl Blocks {
    const fn new() -> Self {
        Blocks { ptr: core::ptr::null_mut(), len: 0, cap: 0 }
    }

    fn push(&mut self, b: *mut u8) {
        if self.len == self.cap {
            let cap = (self.cap * 2).max(64);
            let bytes = cap * core::mem::size_of::<*mut u8>();
            // SAFETY: `ptr` is null or came from `sys::alloc`/`sys::realloc`.
            let p = unsafe { if self.ptr.is_null() { sys::alloc(bytes) } else { sys::realloc(self.ptr.cast(), bytes) } };
            if p.is_null() {
                crate::out_of_memory();
            }
            self.ptr = p.cast();
            self.cap = cap;
        }
        // SAFETY: `len < cap`.
        unsafe { self.ptr.add(self.len).write(b) };
        self.len += 1;
    }

    fn pop(&mut self) -> Option<*mut u8> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        // SAFETY: `len` was in bounds.
        Some(unsafe { self.ptr.add(self.len).read() })
    }

    fn get(&self, i: usize) -> *mut u8 {
        debug_assert!(i < self.len);
        // SAFETY: `i < len`.
        unsafe { self.ptr.add(i).read() }
    }
}

impl Drop for Blocks {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: allocated by `sys`.
            unsafe { sys::dealloc(self.ptr.cast()) };
        }
    }
}

// SAFETY (for every `static mut` below): the runtime runs on one thread
// until fibers arrive; each fiber carrier will then get its own.
static mut ROOTS: Blocks = Blocks::new();
/// Where `visit` puts the blocks a block references.
static mut FOUND: Blocks = Blocks::new();
static mut COLLECTING: bool = false;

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
    if !b.is_null() && unsafe { (*header(b)).count } & IMMORTAL == 0 {
        // SAFETY: see the statics.
        unsafe { (*&raw mut FOUND).push(b) };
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
        // No reference to `FOUND` is held across the call, which adds to it.
        let start = (*&raw const FOUND).len;
        trace(b, visit);
        let found = &mut *&raw mut FOUND;
        for i in start..found.len {
            out.push(found.get(i));
        }
        found.len = start;
    }
}

/// Called by `release` when a block of a cyclic type keeps references: it
/// may now be garbage held only by a cycle.
pub(crate) fn candidate(b: *mut u8) {
    // SAFETY: `b` is a live block; see the statics.
    unsafe {
        if COLLECTING && color(b) == WHITE {
            return;
        }
        set_color(b, PURPLE);
        let h = header(b);
        if (*h).count & BUFFERED == 0 {
            (*h).count |= BUFFERED;
            crate::dovy_rt_weak_retain(b);
            let roots = &mut *&raw mut ROOTS;
            roots.push(b);
            if roots.len >= THRESHOLD && !COLLECTING {
                collect();
            }
        }
    }
}

/// Free every garbage cycle reachable from the candidates.
pub(crate) fn collect() {
    // SAFETY: see the statics; every block handled is live, or kept by the
    // candidate's weak reference.
    unsafe {
        if COLLECTING {
            return;
        }
        COLLECTING = true;
        let mut roots = core::mem::replace(&mut *&raw mut ROOTS, Blocks::new());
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
        free_white(&white, &mut stack);
        for i in 0..candidates.len {
            crate::dovy_rt_weak_release(candidates.get(i));
        }
        COLLECTING = false;
    }
    // Releases while freeing may have found new candidates.
    // SAFETY: see the statics.
    if unsafe { (*&raw const ROOTS).len } >= THRESHOLD {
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
    for i in 0..white.len {
        let b = white.get(i);
        // SAFETY: `b` is live and held by the collector; its contents are
        // released once, then it has no type information left to drop.
        unsafe {
            let info = (*header(b)).info;
            if !info.is_null()
                && let Some(drop) = (*info).drop
            {
                drop(header(b));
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
