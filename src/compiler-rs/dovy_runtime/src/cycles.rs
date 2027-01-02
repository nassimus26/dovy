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

/// The colour of garbage and that of a candidate, in the count word.
/// `CANDIDATE` has all the bits of a colour: setting them takes any other
/// colour off.
pub(crate) const GARBAGE: u64 = WHITE << COLOR_SHIFT;
pub(crate) const CANDIDATE: u64 = PURPLE << COLOR_SHIFT;
const _: () = assert!(CANDIDATE == COLOR);

/// Collect once this many candidates are waiting, at first ([`next_limit`]).
const THRESHOLD: usize = 10_000;

/// How many candidates start the next collection, after one that started at
/// `limit` looked at `marked` blocks and freed `freed` of them. A
/// collection looks at all that its candidates reach: in a large tree
/// whose links change, that is the whole tree, for nothing. So while less
/// than an eighth of it is garbage the limit doubles, up to one candidate
/// for each block that lives: the work stays in proportion to the
/// releases, and what waits to be freed to what the program holds.
fn next_limit(limit: usize, marked: usize, freed: usize) -> usize {
    if freed >= marked / 8 { THRESHOLD } else { (2 * limit).min(marked - freed).max(THRESHOLD) }
}

/// Look for candidates that need no collection every this many: most
/// candidates die or are taken again soon after they are buffered, and a
/// dead one keeps its memory (not its contents) until it leaves the
/// buffer. Without this, a long-lived fiber held up to `THRESHOLD` dead
/// blocks, and a server with many such fibers grew by hundreds of
/// megabytes before any collection.
const PURGE_EVERY: usize = 1024;
/// The first time it does so, and at the least: then once there are twice as
/// many as were left, up to `PURGE_EVERY` more. A server has a fiber for each
/// connection it serves, hundreds of them, and each kept 1,024 dead blocks
/// otherwise.
const PURGE_FIRST: usize = 64;

/// Drop from the current fiber's candidates the blocks that died (their
/// memory goes) and those taken again since they were buffered (no longer
/// purple): the collector would drop both first. What is left are the
/// candidates still worth a collection.
fn purge() {
    // The more there are, the more must have come since the last time.
    let n = state().roots.len;
    state().look = n + PURGE_EVERY;
    if n > THRESHOLD && !n.is_multiple_of(n.next_power_of_two() / 8) {
        return;
    }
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
    let left = state().roots.len;
    state().look = (left + left.min(PURGE_EVERY)).max(PURGE_FIRST);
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
    /// Garbage cycles that hold an object to close were found, and wait for
    /// a place where a `close()` may run (`collect`).
    waiting: bool,
    /// How many candidates start a collection: more than `THRESHOLD` when
    /// that many wait, or when the last ones freed little ([`next_limit`]).
    limit: usize,
    /// How many candidates start the next look for those that need none
    /// ([`purge`]).
    look: usize,
}

impl State {
    pub const fn new() -> Self {
        State {
            roots: Blocks::new(),
            found: Blocks::new(),
            collecting: false,
            waiting: false,
            limit: THRESHOLD,
            look: PURGE_FIRST,
        }
    }

    /// Whether it holds no candidate and no garbage found waits.
    pub fn is_empty(&self) -> bool {
        self.roots.len == 0 && !self.waiting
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
    st.waiting |= from.waiting;
    // The program waits for a task here: any code may run.
    if (st.waiting || st.roots.len >= st.limit) && !st.collecting {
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
            if st.roots.len >= st.look && !st.collecting {
                run(Run::Purge);
            }
            if st.roots.len >= st.limit && !st.collecting {
                run(Run::NoClose);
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
    let f = core::hint::black_box(work as fn(Run) as *mut ());
    COLLECT.store(f, core::sync::atomic::Ordering::Release);
}

/// What the collector is asked for.
enum Run {
    /// Drop the candidates that need no collection.
    Purge,
    /// A collection in the middle of a release: the program goes on
    /// reading what it read before, so no `close()` may run, which could
    /// change it. Cycles that hold an object to close wait.
    NoClose,
    /// A collection where the program expects that any code may run.
    All,
}

/// Run the collector, if the program linked it: one that did not has no
/// type whose blocks are candidates.
fn run(what: Run) {
    let f = COLLECT.load(core::sync::atomic::Ordering::Acquire);
    if !f.is_null() {
        // SAFETY: only `dovy_rt_use_cycles` stores here, a `fn(Run)`.
        let f: fn(Run) = unsafe { core::mem::transmute(f) };
        f(what);
    }
}

/// How many times the end of the program collects, at most, while each
/// collection leaves new candidates.
pub(crate) const LAST_ROUNDS: usize = 100;

/// Whether candidates wait for a collection.
pub(crate) fn left() -> bool {
    state().roots.len > 0
}

/// Run a whole collection, if the program linked the collector.
pub(crate) fn collect_if_linked() {
    run(Run::All);
}

/// The program makes an object that must be closed, which the compiler
/// takes for code that may do anything: the cycles that wait for such a
/// place are closed and freed.
#[inline]
pub(crate) fn close_waiting() {
    if state().waiting {
        run(Run::All);
    }
}

/// What `COLLECT` holds.
fn work(what: Run) {
    match what {
        Run::Purge => purge(),
        Run::NoClose => collect(false),
        Run::All => collect(true),
    }
}

/// Free every garbage cycle reachable from the candidates; those that hold
/// an object to close only when `closes`.
fn collect(closes: bool) {
    // SAFETY: every block handled is live, or kept by the candidate's weak
    // reference.
    unsafe {
        if state().collecting {
            return;
        }
        if state().roots.len == 0 {
            // What waited was used again, or died.
            state().waiting = false;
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
        let mut marked = 0;
        for i in 0..candidates.len {
            marked += mark_gray(candidates.get(i), &mut stack);
        }
        for i in 0..candidates.len {
            scan(candidates.get(i), &mut stack);
        }
        let mut kept = Blocks::new();
        let garbage = if closes || !crate::to_close() {
            WHITE
        } else {
            for i in 0..candidates.len {
                let b = candidates.get(i);
                if keep_closing(b, &mut stack) {
                    crate::dovy_rt_weak_retain(b);
                    kept.push(b);
                }
            }
            GRAY
        };
        for i in 0..candidates.len {
            (*header(candidates.get(i))).count &= !BUFFERED;
        }
        let mut white = Blocks::new();
        for i in 0..candidates.len {
            collect_garbage(candidates.get(i), garbage, &mut white, &mut stack);
        }
        let freed = white.len as u64;
        if crate::watch::heap_on() {
            note_cycles(&white, &mut stack);
        }
        free_white(&white, &mut stack);
        for i in 0..candidates.len {
            crate::dovy_rt_weak_release(candidates.get(i));
        }
        state().waiting = kept.len > 0;
        while let Some(b) = kept.pop() {
            if strong(b) > 0 && (*header(b)).count & BUFFERED == 0 {
                // A candidate still.
                set_color(b, PURPLE);
                (*header(b)).count |= BUFFERED;
                state().roots.push(b);
            } else {
                crate::dovy_rt_weak_release(b);
            }
        }
        let st = state();
        st.limit = next_limit(st.limit, marked, freed as usize);
        if st.waiting {
            st.limit = st.limit.max(2 * st.roots.len);
        }
        st.collecting = false;
        crate::counters::cycle_run(candidates.len as u64, freed, crate::sys::now().saturating_sub(since));
    }
    // Releases while freeing may have found new candidates.
    if state().roots.len >= state().limit {
        collect(closes);
    }
}

/// Subtract the references from within the graph reachable from `root`:
/// how many blocks of it no earlier root reached.
fn mark_gray(root: *mut u8, stack: &mut Blocks) -> usize {
    let mut marked = 0;
    stack.push(root);
    while let Some(b) = stack.pop() {
        if color(b) == GRAY {
            continue;
        }
        set_color(b, GRAY);
        marked += 1;
        let start = stack.len;
        children(b, stack);
        for i in start..stack.len {
            adjust(stack.get(i), -1);
        }
    }
    marked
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

/// Whether `root` is garbage that reaches an object to close: then all it
/// reaches gets its references back. What is garbage and reaches none ends
/// gray.
fn keep_closing(root: *mut u8, stack: &mut Blocks) -> bool {
    let mut found = false;
    stack.push(root);
    while let Some(b) = stack.pop() {
        if found || color(b) != WHITE {
            // Black: kept already, with all it reaches. Gray: reaches none.
            continue;
        }
        // SAFETY: `b` is live, and its type information is the compiler's.
        let info = unsafe { (*header(b)).info };
        // SAFETY: as above.
        found = !info.is_null() && unsafe { (*info).close.is_some() };
        set_color(b, GRAY);
        children(b, stack);
    }
    if found {
        scan_black(root);
    }
    found
}

fn collect_garbage(root: *mut u8, garbage: u64, white: &mut Blocks, stack: &mut Blocks) {
    stack.push(root);
    while let Some(b) = stack.pop() {
        // SAFETY: `b` is live.
        if color(b) != garbage || unsafe { (*header(b)).count } & BUFFERED != 0 {
            continue;
        }
        set_color(b, BLACK);
        white.push(b);
        children(b, stack);
    }
}

/// Tell the recording of the memory which garbage blocks hold each other, by
/// their types: one cycle for each reference that leads back. `kids` is empty
/// and left so.
fn note_cycles(white: &Blocks, kids: &mut Blocks) {
    /// Blocks past this many in one run are not looked at.
    const MOST: usize = 20_000;
    /// What became of a block: not seen, on the way from the first, or left.
    const NEW: u8 = 0;
    const ON_WAY: u8 = 1;
    const LEFT: u8 = 2;
    let mut all: crate::heap::List<(usize, u8)> = crate::heap::List::new();
    for i in 0..white.len.min(MOST) {
        all.push((white.get(i) as usize, NEW));
    }
    all.all_mut().sort_unstable_by_key(|b| b.0);
    let mut way: crate::heap::List<usize> = crate::heap::List::new();
    for i in 0..white.len.min(MOST) {
        kids.push(white.get(i));
        while let Some(b) = kids.pop() {
            if b.is_null() {
                // Every block that the last one of the way holds was seen.
                let last = way.all()[way.len - 1];
                way.len -= 1;
                if let Ok(at) = all.all().binary_search_by_key(&last, |b| b.0) {
                    all.all_mut()[at].1 = LEFT;
                }
                continue;
            }
            let Ok(at) = all.all().binary_search_by_key(&(b as usize), |b| b.0) else { continue };
            match all.all()[at].1 {
                NEW if way.push(b as usize) => {
                    all.all_mut()[at].1 = ON_WAY;
                    kids.push(core::ptr::null_mut());
                    children(b, kids);
                }
                ON_WAY => {
                    let from = way.all().iter().rposition(|w| *w == b as usize).unwrap_or(0);
                    crate::watch::cycle(&way.all()[from..]);
                }
                _ => {}
            }
        }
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
                crate::fiber::shield(1);
                close(header(b));
                crate::fiber::shield(-1);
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
