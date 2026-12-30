// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reference counting and the cycle collector (chapters 10.4 and 10.12),
//! as in the native runtime (`dovy_runtime`: `lib.rs`, `cycles.rs`), for
//! one thread: no count needs an atomic step.

use crate::{W, blocks, fiber, host};
use alloc::vec::Vec;

pub const STRONG: u64 = 0xFFFF_FFFF;
const WEAK_ONE: u64 = 1 << 32;
pub const WEAK: u64 = 0x07FF_FFFF << 32;
/// Set on blocks that other threads could hold on other targets: they
/// stay out of the cycle collector here too, so that a program frees the
/// same blocks at the same time everywhere.
pub const ATOMIC: u64 = 1 << 59;
const COLOR_SHIFT: u32 = 60;
const COLOR: u64 = 3 << COLOR_SHIFT;
pub const BUFFERED: u64 = 1 << 62;
pub const IMMORTAL: u64 = 1 << 63;

/// The header of a block: 16 bytes, as on every target.
#[repr(C)]
pub struct Header {
    pub count: u64,
    pub info: W,
}

/// What the compiler says of a type kept in blocks. An address in constant
/// data is 4 bytes, then 4 zeros.
#[repr(C)]
pub struct TypeInfo {
    pub drop: Option<extern "C" fn(W, W, i64)>,
    pub drop_high: u32,
    pub trace: Option<extern "C" fn(W, W)>,
    pub trace_high: u32,
    pub flags: u64,
    pub close: Option<extern "C" fn(W)>,
    pub close_high: u32,
    pub parent: u32,
    pub parent_high: u32,
}

const CYCLIC: u64 = 1;
const SHALLOW: u64 = 2;

/// Blocks allocated and not freed.
pub static mut LIVE: i64 = 0;

pub fn head(b: W) -> &'static mut Header {
    // SAFETY: `b` is a live block; no two of these are used at once.
    unsafe { &mut *(b as usize as *mut Header) }
}

fn info(b: W) -> Option<&'static TypeInfo> {
    // SAFETY: a block's type information is constant data, or none.
    unsafe { (head(b).info as usize as *const TypeInfo).as_ref() }
}

fn retained_dying() -> ! {
    host::write(2, b"failure: an object being destroyed was stored: its `close()` kept a reference to `self`\n");
    host::exit(crate::FAILURE_STATUS)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_retain(b: W) {
    if b == 0 {
        return;
    }
    let h = head(b);
    if h.count & IMMORTAL != 0 {
        return;
    }
    if h.count & STRONG == 0 {
        retained_dying();
    }
    h.count = (h.count & !COLOR) + 1;
}

/// Give a block's memory back.
fn gone(b: W) {
    // SAFETY: one thread.
    unsafe { LIVE -= 1 };
    blocks::free(b as usize);
}

/// Destroy a block whose last strong reference went. A cascade is a work
/// list of the current fiber, not a recursion; what dies in the body of a
/// `close()` is destroyed there, by a list of its own.
fn destroy(b: W) {
    let f = fiber::current();
    let from = f.dying.len();
    f.dying.push(b);
    if f.destroying {
        return;
    }
    f.destroying = true;
    while f.dying.len() > from
        && let Some(b) = f.dying.pop()
    {
        destroy_one(b);
    }
    f.destroying = false;
}

/// How many `close()` calls of dying objects run one inside the other; what
/// dies in the body of the last waits until it returned.
const CLOSES_INSIDE: u32 = 64;

fn destroy_one(b: W) {
    if let Some(info) = info(b) {
        if let Some(close) = info.close {
            fiber::shield(true);
            let f = fiber::current();
            if f.closing < CLOSES_INSIDE {
                f.destroying = false;
                f.closing += 1;
                close(b);
                f.closing -= 1;
                f.destroying = true;
            } else {
                close(b);
            }
            fiber::shield(false);
        }
        if let Some(drop) = info.drop {
            let f = fiber::current();
            let from = f.dying.len();
            // The list is this fiber's: what the drop function passes back
            // only says that there is one.
            drop(b, 1, 0);
            // Released last to first, popped last first: put them in
            // the order declared, reversed.
            f.dying[from..].reverse();
        }
    }
    dovy_rt_weak_release(b);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_release(b: W) {
    release(b, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_release_into(b: W, list: W) {
    release(b, list != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_release_exact(b: W, list: W, _depth: i64, _drop: W, _class: i64) {
    release(b, list != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_free_dead(b: W) {
    gone(b)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_free_class(b: W, _class: i64) {
    gone(b)
}

fn release(b: W, listed: bool) {
    if b == 0 {
        return;
    }
    let h = head(b);
    let c = h.count;
    if c & IMMORTAL != 0 {
        return;
    }
    if c & STRONG != 1 {
        h.count = c - 1;
        if c & ATOMIC == 0 && info(b).is_some_and(|i| i.flags & CYCLIC != 0) {
            // The rest may be references from within a cycle.
            candidate(b);
        }
        return;
    }
    // The last strong reference turns into a weak one, which keeps the
    // block while its contents are released.
    h.count = c - 1 + WEAK_ONE;
    match info(b) {
        None => dovy_rt_weak_release(b),
        Some(_) if listed => fiber::current().dying.push(b),
        Some(i) if i.flags & SHALLOW != 0 => {
            if let Some(drop) = i.drop {
                drop(b, 0, 0);
            }
            dovy_rt_weak_release(b);
        }
        Some(_) => destroy(b),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_weak_retain(b: W) {
    if b != 0 && head(b).count & IMMORTAL == 0 {
        head(b).count += WEAK_ONE;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_weak_release(b: W) {
    if b == 0 || head(b).count & IMMORTAL != 0 {
        return;
    }
    let h = head(b);
    h.count -= WEAK_ONE;
    if h.count & (STRONG | WEAK) == 0 {
        gone(b);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_weak_load(b: W) -> W {
    if b == 0 || head(b).count & STRONG == 0 {
        return 0;
    }
    dovy_rt_retain(b);
    b
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_weak_peek(b: W) -> W {
    if b == 0 || head(b).count & STRONG == 0 { 0 } else { b }
}

/// The block of a string's bytes: none for an empty or an inline one.
fn str_block(word: W) -> W {
    if word == 0 || word & 1 != 0 { 0 } else { word - 16 }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_retain_str(word: W) {
    dovy_rt_retain(str_block(word))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_release_str(word: W) {
    dovy_rt_release(str_block(word))
}

/// The block of a trait value: its data, less what its table's second
/// word says.
fn dyn_block(data: W, table: W) -> W {
    // SAFETY: `table` is a method table.
    if table == 0 { 0 } else { data.wrapping_sub(unsafe { *((table as usize + 8) as *const u64) }) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_retain_dyn(data: W, table: W) {
    dovy_rt_retain(dyn_block(data, table))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_release_dyn(data: W, table: W) {
    dovy_rt_release(dyn_block(data, table))
}

/// `x is C` on a class instance: walks up from its own type information.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_is_a(b: W, target: W) -> u8 {
    if b == 0 {
        return 0;
    }
    let mut at = head(b).info;
    while at != 0 {
        if at == target {
            return 1;
        }
        // SAFETY: type information, whose chain ends with null.
        at = unsafe { (*(at as usize as *const TypeInfo)).parent } as W;
    }
    0
}

// ----------------------------------------------------------------- cycles

const BLACK: u64 = 0;
const GRAY: u64 = 1;
const WHITE: u64 = 2;
const PURPLE: u64 = 3;
/// Candidates that start a collection.
const THRESHOLD: usize = 10_000;

/// How many candidates start the next collection, after one that started at
/// `limit` looked at `marked` blocks and freed `freed` of them: as in the
/// runtime (`cycles.rs`).
fn next_limit(limit: usize, marked: usize, freed: usize) -> usize {
    if freed >= marked / 8 { THRESHOLD } else { (2 * limit).min(marked - freed).max(THRESHOLD) }
}

const PURGE_EVERY: usize = 1024;

static mut ROOTS: Vec<W> = Vec::new();
static mut FOUND: Vec<W> = Vec::new();
static mut COLLECTING: bool = false;
/// The collector, once a program that needs it asked: the linker leaves
/// it out of the others.
static mut COLLECT: Option<fn(bool)> = None;
/// Garbage cycles that hold an object to close were found, and wait for a
/// place where a `close()` may run ([`close_waiting`]).
static mut WAITING: bool = false;
/// How many candidates start a collection: more than `THRESHOLD` when that
/// many wait, or when the last ones freed little ([`next_limit`]).
static mut LIMIT: usize = THRESHOLD;

fn roots() -> &'static mut Vec<W> {
    // SAFETY: one thread, and never held across a call that uses it.
    unsafe { &mut *(&raw mut ROOTS) }
}

fn color(b: W) -> u64 {
    (head(b).count & COLOR) >> COLOR_SHIFT
}

fn paint(b: W, c: u64) {
    head(b).count = (head(b).count & !COLOR) | c << COLOR_SHIFT;
}

fn strong(b: W) -> u64 {
    head(b).count & STRONG
}

fn adjust(b: W, d: i64) {
    head(b).count = head(b).count.wrapping_add_signed(d);
}

extern "C" fn visit(b: W) {
    if b != 0 && head(b).count & (IMMORTAL | ATOMIC) == 0 {
        // SAFETY: one thread.
        unsafe { (*(&raw mut FOUND)).push(b) };
    }
}

fn children(b: W, out: &mut Vec<W>) {
    if let Some(trace) = info(b).and_then(|i| i.trace) {
        trace(b, visit as extern "C" fn(W) as usize as W);
        // SAFETY: one thread; `trace` is done.
        out.append(unsafe { &mut *(&raw mut FOUND) });
    }
}

fn candidate(b: W) {
    // SAFETY: one thread.
    let collecting = unsafe { COLLECTING };
    if collecting && color(b) == WHITE {
        return;
    }
    paint(b, PURPLE);
    if head(b).count & BUFFERED != 0 {
        return;
    }
    head(b).count |= BUFFERED;
    dovy_rt_weak_retain(b);
    roots().push(b);
    if collecting {
        return;
    }
    // The more there are, the more must have come since the last time.
    let n = roots().len();
    if n % PURGE_EVERY == 0 && (n <= THRESHOLD || n % (n.next_power_of_two() / 8) == 0) {
        roots().retain(|&b| {
            if color(b) == PURPLE && strong(b) > 0 {
                return true;
            }
            unbuffer(b);
            false
        });
    }
    // SAFETY: one thread.
    if roots().len() >= unsafe { LIMIT } {
        // In the middle of a release the program goes on reading what it
        // read before, which a `close()` could change: cycles that hold an
        // object to close wait.
        run(false);
    }
}

fn unbuffer(b: W) {
    head(b).count &= !BUFFERED;
    dovy_rt_weak_release(b);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_use_cycles() {
    // SAFETY: one thread.
    unsafe { COLLECT = Some(core::hint::black_box(collect as fn(bool))) };
}

/// How many times the end of the program collects, at most, while each
/// collection leaves new candidates.
pub const LAST_ROUNDS: usize = 100;

/// Whether candidates wait for a collection.
pub fn left() -> bool {
    !roots().is_empty()
}

pub fn collect_if_linked() {
    run(true);
}

fn run(closes: bool) {
    // SAFETY: one thread.
    if let Some(f) = unsafe { COLLECT } {
        f(closes);
    }
}

/// The program makes an object to close, or waits for a task, where any
/// code may run: the cycles that wait for such a place are closed and
/// freed.
pub fn close_waiting() {
    // SAFETY: one thread.
    if unsafe { WAITING } {
        run(true);
    }
}

/// Free every garbage cycle reachable from the candidates; those that hold
/// an object to close only when `closes`.
fn collect(closes: bool) {
    // SAFETY: one thread.
    unsafe {
        if COLLECTING {
            return;
        }
        if roots().is_empty() {
            // What waited was used again, or died.
            WAITING = false;
            return;
        }
        COLLECTING = true;
    }
    let mut candidates = Vec::new();
    let mut stack = Vec::new();
    for b in core::mem::take(roots()) {
        if color(b) == PURPLE && strong(b) > 0 {
            candidates.push(b);
        } else {
            unbuffer(b);
        }
    }
    let mut marked = 0;
    for &b in &candidates {
        marked += mark_gray(b, &mut stack);
    }
    for &b in &candidates {
        scan(b, &mut stack);
    }
    let mut kept = Vec::new();
    if !closes {
        for &b in &candidates {
            if keep_closing(b, &mut stack) {
                dovy_rt_weak_retain(b);
                kept.push(b);
            }
        }
    }
    let garbage = if closes { WHITE } else { GRAY };
    for &b in &candidates {
        head(b).count &= !BUFFERED;
    }
    let mut white = Vec::new();
    for &b in &candidates {
        stack.push(b);
        while let Some(b) = stack.pop() {
            if color(b) == garbage && head(b).count & BUFFERED == 0 {
                paint(b, BLACK);
                white.push(b);
                children(b, &mut stack);
            }
        }
    }
    free_white(&white, &mut stack);
    for &b in &candidates {
        dovy_rt_weak_release(b);
    }
    let waiting = !kept.is_empty();
    for b in kept {
        if strong(b) > 0 && head(b).count & BUFFERED == 0 {
            // A candidate still.
            paint(b, PURPLE);
            head(b).count |= BUFFERED;
            roots().push(b);
        } else {
            dovy_rt_weak_release(b);
        }
    }
    // SAFETY: one thread.
    unsafe {
        WAITING = waiting;
        LIMIT = next_limit(LIMIT, marked, white.len());
        if waiting {
            LIMIT = LIMIT.max(2 * roots().len());
        }
        COLLECTING = false;
        if roots().len() >= LIMIT {
            collect(closes);
        }
    }
}

/// Whether `root` is garbage that reaches an object to close: then all it
/// reaches gets its references back. What is garbage and reaches none ends
/// gray.
fn keep_closing(root: W, stack: &mut Vec<W>) -> bool {
    let mut found = false;
    stack.push(root);
    while let Some(b) = stack.pop() {
        // Black: kept already, with all it reaches. Gray: reaches none.
        if found || color(b) != WHITE {
            continue;
        }
        found = info(b).is_some_and(|i| i.close.is_some());
        paint(b, GRAY);
        children(b, stack);
    }
    if found {
        give_back(root);
    }
    found
}

fn mark_gray(root: W, stack: &mut Vec<W>) -> usize {
    let mut marked = 0;
    stack.push(root);
    while let Some(b) = stack.pop() {
        if color(b) == GRAY {
            continue;
        }
        paint(b, GRAY);
        marked += 1;
        let start = stack.len();
        children(b, stack);
        for &c in &stack[start..] {
            adjust(c, -1);
        }
    }
    marked
}

fn scan(root: W, stack: &mut Vec<W>) {
    stack.push(root);
    while let Some(b) = stack.pop() {
        if color(b) != GRAY {
            continue;
        }
        if strong(b) == 0 {
            paint(b, WHITE);
            children(b, stack);
            continue;
        }
        // Referenced from outside: it and what it reaches get their
        // references back.
        give_back(b);
    }
}

/// `b` lives: what it reaches gets its references back.
fn give_back(b: W) {
    paint(b, BLACK);
    let (mut black, mut kids) = (alloc::vec![b], Vec::new());
    while let Some(b) = black.pop() {
        children(b, &mut kids);
        while let Some(c) = kids.pop() {
            adjust(c, 1);
            if color(c) != BLACK {
                paint(c, BLACK);
                black.push(c);
            }
        }
    }
}

/// Free garbage blocks, each kept by one reference of the collector while
/// the contents of all of them are released.
fn free_white(white: &[W], kids: &mut Vec<W>) {
    for &b in white {
        paint(b, WHITE);
        children(b, kids);
        while let Some(c) = kids.pop() {
            adjust(c, 1);
        }
    }
    for &b in white {
        adjust(b, 1);
    }
    for &b in white {
        if let Some(close) = info(b).and_then(|i| i.close) {
            fiber::shield(true);
            close(b);
            fiber::shield(false);
        }
    }
    for &b in white {
        if let Some(drop) = info(b).and_then(|i| i.drop) {
            drop(b, 0, 0);
        }
        head(b).info = 0;
    }
    for &b in white {
        paint(b, BLACK);
        dovy_rt_release(b);
    }
}
