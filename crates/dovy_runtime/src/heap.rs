// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A look at the whole heap (chapter 20.9): every live block with its type,
//! and what holds it.
//!
//! The process makes a copy of itself (`fork`), and the copy looks at its
//! memory while the program goes on. The program's threads stand still only
//! until the copy is made, which duplicates page tables, not memory.
//!
//! The walk starts at the roots, the program's global values and then the
//! stacks of its fibers, outermost frame first, and goes from block to block,
//! the nearest first, so that each block counts once, for a shortest path
//! that leads to it. Typed blocks give the blocks they reference by their
//! type's own function, the one the cycle collector uses; that function
//! leaves out texts and lists of numbers, which are found by looking for
//! their addresses among the words of the block. A stack does not say which
//! of its words are references: a word that is the address of a live block
//! counts as one. What no path reaches is held by the runtime or by C, or
//! only by a cycle.
//!
//! Paths are kept by type, not block by block: the answer grows with the
//! number of ways to hold a type, not with the heap.

use crate::diag::Text;
use crate::pool::{self, BLOCK_STEP, CHUNK_BYTES, CHUNK_PAGES, PAGE_BYTES};
use crate::sampler::Place;
use crate::{Header, STRONG, TypeInfo, fiber, sys};
use core::sync::atomic::{AtomicBool, Ordering};

/// Memory straight from the system: where the walk runs in the program
/// itself, its other threads stand still and may hold the allocator's lock.
pub(crate) mod pages {
    #[cfg(unix)]
    pub fn get(bytes: usize) -> *mut u8 {
        use core::ffi::{c_int, c_void};
        unsafe extern "C" {
            fn mmap(at: *mut c_void, n: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
        }
        // Private and of no file.
        const FLAGS: c_int = if cfg!(target_os = "linux") { 0x22 } else { 0x1002 };
        // SAFETY: a new mapping, readable and writable.
        let p = unsafe { mmap(core::ptr::null_mut(), bytes, 3, FLAGS, -1, 0) };
        if p as isize == -1 { core::ptr::null_mut() } else { p.cast() }
    }

    /// # Safety
    /// `p` came from `get(bytes)` and is no longer used.
    #[cfg(unix)]
    pub unsafe fn put(p: *mut u8, bytes: usize) {
        unsafe extern "C" {
            fn munmap(at: *mut core::ffi::c_void, n: usize) -> core::ffi::c_int;
        }
        // SAFETY: guaranteed by the caller.
        unsafe { munmap(p.cast(), bytes) };
    }

    #[cfg(windows)]
    pub fn get(bytes: usize) -> *mut u8 {
        unsafe extern "system" {
            fn VirtualAlloc(at: *mut u8, n: usize, kind: u32, protect: u32) -> *mut u8;
        }
        // SAFETY: new memory (MEM_COMMIT | MEM_RESERVE), PAGE_READWRITE.
        unsafe { VirtualAlloc(core::ptr::null_mut(), bytes, 0x3000, 4) }
    }

    /// # Safety
    /// `p` came from `get` and is no longer used.
    #[cfg(windows)]
    pub unsafe fn put(p: *mut u8, _: usize) {
        unsafe extern "system" {
            fn VirtualFree(at: *mut u8, n: usize, kind: u32) -> i32;
        }
        // SAFETY: guaranteed by the caller; MEM_RELEASE.
        unsafe { VirtualFree(p, 0, 0x8000) };
    }

    #[cfg(not(any(unix, windows)))]
    pub fn get(_: usize) -> *mut u8 {
        core::ptr::null_mut()
    }

    /// # Safety
    /// Nothing is given back here.
    #[cfg(not(any(unix, windows)))]
    pub unsafe fn put(_: *mut u8, _: usize) {}
}

/// A growing array of plain values. Without memory for more, what is added
/// is left out, and `short` says so.
struct Grow<T: Copy> {
    ptr: *mut T,
    len: usize,
    cap: usize,
    short: bool,
}

impl<T: Copy> Grow<T> {
    const fn new() -> Grow<T> {
        Grow { ptr: core::ptr::null_mut(), len: 0, cap: 0, short: false }
    }

    #[inline(never)]
    fn push(&mut self, v: T) {
        if self.len == self.cap {
            let size = core::mem::size_of::<T>();
            let bytes = (self.cap * size * 2).max(1 << 16);
            let p = pages::get(bytes).cast::<T>();
            if p.is_null() {
                self.short = true;
                return;
            }
            // SAFETY: `p` has room for more than `len` values.
            unsafe { core::ptr::copy_nonoverlapping(self.ptr, p, if self.ptr.is_null() { 0 } else { self.len }) };
            self.free();
            (self.ptr, self.cap) = (p, bytes / size);
        }
        // SAFETY: `len` is below `cap`.
        unsafe { self.ptr.add(self.len).write(v) };
        self.len += 1;
    }

    fn free(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: from `pages::get`, of the size it was asked for.
            unsafe { pages::put(self.ptr.cast(), (self.cap * core::mem::size_of::<T>()).max(1 << 16)) };
        }
    }

    fn all(&mut self) -> &mut [T] {
        if self.ptr.is_null() {
            return &mut [];
        }
        // SAFETY: `len` values were written.
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl<T: Copy> Drop for Grow<T> {
    fn drop(&mut self) {
        self.free();
    }
}

/// Numbers by address: a table with a free place always.
struct Table {
    places: Grow<(usize, usize)>,
    used: usize,
}

impl Table {
    const fn new() -> Table {
        Table { places: Grow::new(), used: 0 }
    }

    /// The place of `key`, or the free one where it would go.
    fn at(places: &[(usize, usize)], key: usize) -> usize {
        let mask = places.len() - 1;
        let mut p = (key as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) as usize >> 20 & mask;
        while places[p].0 != 0 && places[p].0 != key {
            p = (p + 1) & mask;
        }
        p
    }

    #[inline(never)]
    fn get(&mut self, key: usize) -> Option<usize> {
        let places = self.places.all();
        if places.is_empty() {
            return None;
        }
        let (k, v) = places[Table::at(places, key)];
        (k != 0).then_some(v)
    }

    /// Set `key`, which is not 0, to `value`; false without memory for it.
    #[inline(never)]
    fn set(&mut self, key: usize, value: usize) -> bool {
        if self.used * 2 >= self.places.len {
            let mut wider = Grow::new();
            for _ in 0..(self.places.len * 2).max(4096) {
                wider.push((0, 0));
            }
            if wider.short {
                return false;
            }
            for &(k, v) in self.places.all().iter().filter(|p| p.0 != 0) {
                let to = Table::at(wider.all(), k);
                wider.all()[to] = (k, v);
            }
            self.places = wider;
        }
        let places = self.places.all();
        let p = Table::at(places, key);
        self.used += usize::from(places[p].0 == 0);
        places[p] = (key, value);
        true
    }
}

/// What a step of a path is.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Blocks of a type, by its information.
    Type(usize),
    /// Values of a function's frame, by the return address in it.
    Frame(usize),
    Said(Label),
}

#[derive(Clone, Copy, PartialEq)]
enum Label {
    /// Without type information.
    Plain,
    /// Its last reference is gone; a weak one keeps the memory.
    Ended,
    Large,
    Globals,
    Start,
    Runtime,
    Cycle,
}

impl Label {
    #[inline(never)]
    fn text(self) -> &'static [u8] {
        match self {
            Label::Plain => b"(text or numbers)",
            Label::Ended => b"(ended, kept by weak references)",
            Label::Large => b"(large blocks not looked at)",
            Label::Globals => b"(global values)",
            Label::Start => b"(the fiber itself)",
            Label::Runtime => b"(held by the runtime or C)",
            Label::Cycle => b"(only by a cycle)",
        }
    }
}

/// A step of the paths: the blocks of one kind that the step `up` holds.
/// The steps below it are linked from `down` through `next`; 0 ends.
#[derive(Clone, Copy)]
struct Step {
    up: usize,
    kind: Kind,
    down: usize,
    next: usize,
    count: u64,
    bytes: u64,
}

/// The bytes of marks for a chunk: two bits for each place a block can
/// start at.
const MARKS: usize = CHUNK_BYTES / BLOCK_STEP / 8;

struct Walk {
    /// The number of each chunk, and its address and pages.
    chunks: Table,
    known: Grow<(usize, &'static [u8; CHUNK_PAGES])>,
    /// The marks of each chunk: free, or reached.
    free: *mut u8,
    reached: *mut u8,
    /// Large blocks: 1 for one reached, 2 for one that is free.
    large: Table,
    large_bytes: u64,
    /// The type informations seen: 1 for one of the compiler's, 0 for a
    /// word that is none.
    infos: Table,
    /// The pages asked about: 1 for one that can be read, 0 for the others.
    probed: Table,
    steps: Grow<Step>,
    /// The blocks reached and not looked into yet, from `first` on.
    queue: Grow<(usize, usize)>,
    first: usize,
    /// The step of the block being looked into.
    from: usize,
    /// While the marks of what is not reached are made: the marks that say
    /// that another such block holds it.
    held: *mut u8,
    /// Whether what those blocks hold is looked into as well.
    deep: bool,
}

/// The walk, for [`visit`], which a type's function calls with no more than
/// a block.
static mut WALK: *mut Walk = core::ptr::null_mut();

/// Called with each block that a typed block references.
unsafe extern "C" fn visit(b: *mut u8) {
    // SAFETY: only the walk calls a type's function, and holds no reference
    // to itself over the call.
    unsafe { (*WALK).reach(b as usize, true) };
}

/// Set the bit of the block at `start` in the marks of its chunk; whether
/// it was not set before.
///
/// # Safety
/// `marks` are those of every chunk, and `start` is in chunk `n`.
unsafe fn mark(marks: *mut u8, n: usize, start: usize) -> bool {
    let i = (start & (CHUNK_BYTES - 1)) / BLOCK_STEP;
    // SAFETY: guaranteed by the caller.
    unsafe {
        let byte = marks.add(n * MARKS + i / 8);
        let fresh = *byte & 1 << (i % 8) == 0;
        *byte |= 1 << (i % 8);
        fresh
    }
}

/// As [`mark`], but only look.
///
/// # Safety
/// As for `mark`.
unsafe fn marked(marks: *mut u8, n: usize, start: usize) -> bool {
    let i = (start & (CHUNK_BYTES - 1)) / BLOCK_STEP;
    // SAFETY: guaranteed by the caller.
    unsafe { *marks.add(n * MARKS + i / 8) & 1 << (i % 8) != 0 }
}

impl Walk {
    /// The word at `a`, or none where there is no memory. A page is asked
    /// about once.
    #[inline(never)]
    fn word(&mut self, a: usize) -> Option<usize> {
        const SYSTEM_PAGE: usize = 4096;
        if a == 0 || !a.is_multiple_of(8) {
            return None;
        }
        let page = a & !(SYSTEM_PAGE - 1);
        let ok = match self.probed.get(page | 1) {
            Some(ok) => ok == 1,
            None => {
                let ok = crate::diag::word_at(a).is_some();
                self.probed.set(page | 1, usize::from(ok));
                ok
            }
        };
        // SAFETY: the page can be read, and nothing unmaps it meanwhile.
        ok.then(|| unsafe { (a as *const usize).read_volatile() })
    }

    /// The small block that holds the address `a`: its chunk, its start and
    /// its size. None for a free one.
    #[inline(never)]
    fn small(&mut self, a: usize) -> Option<(usize, usize, usize)> {
        let n = self.chunks.get(a & !(CHUNK_BYTES - 1))?;
        let page = (a & (CHUNK_BYTES - 1)) / PAGE_BYTES;
        let size = self.known.all()[n].1[page] as usize * BLOCK_STEP;
        // Page 0 holds the chunk's head, whose class is 0.
        if size == 0 {
            return None;
        }
        let at = a & (PAGE_BYTES - 1);
        let start = at / size * size;
        if start + size > PAGE_BYTES {
            return None;
        }
        let start = (a & !(PAGE_BYTES - 1)) + start;
        // SAFETY: the chunk is number `n`.
        (!unsafe { marked(self.free, n, start) }).then_some((n, start, size))
    }

    /// Whether `info` is a type's information: its functions are the
    /// program's.
    #[inline(never)]
    fn typed(&mut self, info: usize) -> bool {
        if let Some(known) = self.infos.get(info) {
            return known == 1;
        }
        let (low, high) = crate::trace::code();
        let mut code = |i: usize| match self.word(info + i * 8) {
            Some(f) => f == 0 || (f >= low && f < high),
            None => false,
        };
        // `drop`, `trace` and `close`; a type without the first has no name
        // to show, and one of small numbers would pass for it.
        let ok = code(0) && code(1) && code(3) && self.word(info).is_some_and(|d| d != 0);
        self.infos.set(info, usize::from(ok));
        ok
    }

    /// The step for `kind` below `up`. A type found again further down the
    /// same path stands for itself: a list of nodes is one step, whatever
    /// its length.
    #[inline(never)]
    fn step(&mut self, up: usize, kind: Kind) -> usize {
        if matches!(kind, Kind::Type(_)) {
            let mut at = up;
            while at != 0 {
                let s = self.steps.all()[at];
                if s.kind == kind {
                    return at;
                }
                at = s.up;
            }
        }
        let mut at = self.steps.all()[up].down;
        while at != 0 {
            let s = self.steps.all()[at];
            if s.kind == kind {
                return at;
            }
            at = s.next;
        }
        let next = self.steps.all()[up].down;
        self.steps.push(Step { up, kind, down: 0, next, count: 0, bytes: 0 });
        if self.steps.short {
            return up;
        }
        let made = self.steps.len - 1;
        self.steps.all()[up].down = made;
        made
    }

    /// The block at `b` is referenced by the one being looked into, or by a
    /// root: count it and look into it later, once. `typed` when a type's
    /// function named it; a word that only looks like the address of a typed
    /// block is a weak reference, or none.
    #[inline(never)]
    fn reach(&mut self, b: usize, typed: bool) {
        let (small, size) = match self.small(b) {
            Some((n, start, size)) if start == b => (Some(n), size),
            Some(_) => return,
            None => {
                if self.chunks.get(b & !(CHUNK_BYTES - 1)).is_some() {
                    return;
                }
                match self.large.get(b) {
                    // Seen by a look of `rest` before this one.
                    Some(3) if self.held.is_null() || self.deep => {}
                    Some(4) if self.held.is_null() => {}
                    Some(_) => return,
                    None => {}
                }
                let Some(size) = pool::large_at(b, &mut |a| self.word(a)) else { return };
                (None, size)
            }
        };
        let (Some(count), Some(info)) = (self.word(b), self.word(b + 8)) else { return };
        let known = info != 0 && self.typed(info);
        if !typed && known {
            return;
        }
        let dead = count as u64 & STRONG == 0;
        if small.is_none() {
            // A block given back keeps the word before it: a live one has a
            // count that can be, and a type that is one.
            if dead || (info != 0 && !known) || count as u64 & STRONG > 1 << 28 {
                return;
            }
        }
        if !self.held.is_null() {
            let into = match small {
                // SAFETY: the chunk is number `n`.
                Some(n) => unsafe {
                    !marked(self.reached, n, b) && mark(self.held, n, b) && self.deep && known && !dead
                },
                // `left` does not come to a large block: what it holds is
                // held too.
                None => {
                    self.large.set(b, if self.deep { 4 } else { 3 });
                    known
                }
            };
            if into {
                self.queue.push((b, 0));
            }
            return;
        }
        match small {
            // SAFETY: as above.
            Some(n) if !unsafe { mark(self.reached, n, b) } => return,
            Some(_) => {}
            None => {
                self.large.set(b, 1);
                self.large_bytes += size as u64;
            }
        }
        let kind = match (dead, known) {
            (true, _) => Kind::Said(Label::Ended),
            (_, true) => Kind::Type(info),
            _ => Kind::Said(Label::Plain),
        };
        let step = self.step(self.from, kind);
        let s = &mut self.steps.all()[step];
        s.count += 1;
        s.bytes += size as u64;
        if known && !dead {
            self.queue.push((b, step));
        }
    }

    /// Reach what the block at `b` references.
    #[inline(never)]
    fn look_into(&mut self, b: usize) {
        // SAFETY: a live block with type information; no reference to the
        // walk is used again before the type's function is done.
        unsafe {
            let info: *const TypeInfo = (*(b as *const Header)).info;
            if let Some(trace) = (*info).trace {
                let me: *mut Walk = self;
                WALK = me;
                trace(b as *mut u8, visit);
            }
        }
        let size = match self.small(b) {
            Some((_, _, size)) => size,
            None => pool::large_at(b, &mut |a| self.word(a)).unwrap_or(0),
        };
        self.words(b + 16, b + size, false);
    }

    /// Reach the blocks whose addresses are among the words from `low` to
    /// `high`; `any` for those with a type too, and for an address inside a
    /// block, as a stack may hold one of a value read through a trait.
    #[inline(never)]
    fn words(&mut self, low: usize, high: usize, any: bool) {
        let mut a = low.next_multiple_of(8);
        while a + 8 <= high {
            // SAFETY: the caller's words can be read.
            let v = unsafe { (a as *const usize).read_volatile() };
            a += 8;
            // No block is that low, and the text of a short string is odd.
            if v < 1 << 16 || v & 7 != 0 {
                continue;
            }
            if any && let Some((_, start, _)) = self.small(v) {
                self.reach(start, true);
            } else {
                self.reach(v, any);
                // A text is held by the address of its first byte.
                self.reach(v - 16, any);
            }
        }
    }

    /// Look into all that was reached, the nearest first.
    #[inline(never)]
    fn drain(&mut self) {
        while self.first < self.queue.len {
            let (b, step) = self.queue.all()[self.first];
            self.first += 1;
            self.from = step;
            self.look_into(b);
        }
        self.queue.len = 0;
        self.first = 0;
    }

    /// Reach what the fiber's stack holds, by the function whose frame it
    /// is in, the outermost first.
    #[inline(never)]
    fn stack(&mut self, s: &fiber::Stack, running: &[Place]) {
        let start = self.step(0, Kind::Said(Label::Start));
        self.from = start;
        self.words(s.record.0, s.record.1, true);
        self.words(s.rest.0, s.rest.1, true);
        #[cfg(windows)]
        let s = &match running.iter().find(|r| s.sp == 0 && r.fiber as u64 == s.id && r.high > r.sp) {
            // It runs: its stack is its thread's.
            Some(r) => fiber::Stack { low: r.sp, high: r.high, ..*s },
            None => *s,
        };
        if s.high <= s.low {
            return;
        }
        let mut sp = s.sp;
        #[cfg(not(windows))]
        let mut fp = s.fp;
        let mut now = None;
        if sp == 0 {
            // It runs: where it was a moment ago.
            now = running.iter().find(|r| r.fiber as u64 == s.id && r.sp >= s.low && r.sp < s.high);
            if let Some(at) = now {
                sp = at.sp;
                #[cfg(not(windows))]
                {
                    fp = at.fp;
                }
            }
        }
        // The stack above the first page from the top that is not there.
        let mut low = s.high;
        while low > s.low && self.word((low - 1) & !4095).is_some() {
            low = (low - 1) & !4095;
        }
        let low = low.max(s.low);
        let mut frames = Grow::new();
        #[cfg(windows)]
        if sp >= low && sp != 0 {
            let mut r = s.registers;
            if let Some(at) = now {
                (r.pc, r.sp, r.general) = (at.pc - 1, at.sp, at.registers);
            }
            // In a copy with room after it: the unwinder reads what a
            // function saved without a look at where the stack ends.
            let bytes = s.high - r.sp;
            let copy = pages::get(bytes + 4096);
            if !copy.is_null() {
                // SAFETY: the words from `low` on can be read, and stay as
                // they are while the carriers stand.
                unsafe {
                    core::ptr::copy_nonoverlapping(r.sp as *const u8, copy, bytes);
                    crate::stacks_windows::unwind(&r, s.high, copy as usize, &mut |at, ret| {
                        frames.push((at, ret));
                        true
                    });
                    pages::put(copy, bytes + 4096);
                }
            }
        }
        #[cfg(not(windows))]
        if sp >= low && sp != 0 {
            // SAFETY: the words from `low` on can be read.
            unsafe {
                crate::walk::records(crate::trace::code(), sp, fp, s.high, &mut |at, ret| {
                    frames.push((at, ret));
                    true
                });
            }
        }
        let mut high = s.high;
        for i in (0..frames.len).rev() {
            let (at, ret) = frames.all()[i];
            self.from = self.step(0, Kind::Frame(ret));
            // Above the record are the function's own values.
            self.words(at + 16, high, true);
            high = at;
        }
        // Below the last record are the values of the function that runs, or
        // what the runtime or C keeps for the innermost one.
        let (code, end) = crate::trace::code();
        if let Some(at) = now.filter(|at| at.pc > code && at.pc <= end) {
            self.from = self.step(0, Kind::Frame(at.pc));
        } else if frames.len == 0 {
            self.from = start;
        }
        self.words(low, high, true);
        if let Some(at) = now {
            let first = at.registers.as_ptr() as usize;
            self.words(first, first + core::mem::size_of_val(&at.registers), true);
        }
    }

    /// Call `f` with each live small block that was not reached.
    #[inline(never)]
    fn left(&mut self, f: &mut dyn FnMut(&mut Walk, usize, usize)) {
        for n in 0..self.known.len {
            let (chunk, classes) = self.known.all()[n];
            for (page, &class) in classes.iter().enumerate().skip(1) {
                let size = class as usize * BLOCK_STEP;
                if size == 0 {
                    continue;
                }
                let mut b = chunk + page * PAGE_BYTES;
                let end = b + PAGE_BYTES / size * size;
                while b < end {
                    // SAFETY: the chunk is number `n`.
                    if unsafe { !marked(self.free, n, b) && !marked(self.reached, n, b) } {
                        f(self, n, b);
                    }
                    b += size;
                }
            }
        }
    }

    /// Reach what is left: first the blocks that no other of them holds,
    /// which something the walk does not see must hold, then the cycles.
    #[inline(never)]
    fn rest(&mut self) {
        let bytes = (self.known.len * MARKS).max(1);
        let (held, seen) = (pages::get(bytes), pages::get(bytes));
        if held.is_null() || seen.is_null() {
            return;
        }
        self.held = held;
        self.left(&mut |w, _, b| {
            if let Some(info) = w.word(b + 8).filter(|i| *i != 0)
                && w.typed(info)
                && w.word(b).is_some_and(|c| c as u64 & STRONG != 0)
            {
                w.look_into(b);
                w.drain();
            }
        });
        self.held = core::ptr::null_mut();
        self.from = self.step(0, Kind::Said(Label::Runtime));
        let from = self.from;
        self.left(&mut |w, n, b| {
            // SAFETY: the chunk is number `n`.
            if !unsafe { marked(held, n, b) } {
                w.from = from;
                w.reach(b, true);
                w.drain();
            }
        });
        // What is left is in a cycle or held by one. A look from each block
        // not seen before gives starts that no earlier one leads to; from the
        // last back, those that no other leads to at all. What a cycle holds
        // is then found from the cycle, whatever its address.
        let mut starts = Grow::new();
        (self.held, self.deep) = (seen, true);
        self.left(&mut |w, n, b| {
            // SAFETY: the chunk is number `n`.
            if !unsafe { marked(seen, n, b) } {
                starts.push(b);
                w.reach(b, true);
                w.drain();
            }
        });
        (self.held, self.deep) = (core::ptr::null_mut(), false);
        let from = self.step(0, Kind::Said(Label::Cycle));
        for i in (0..starts.len).rev() {
            self.from = from;
            self.reach(starts.all()[i], true);
            self.drain();
        }
        // SAFETY: from `pages::get`, and no longer used.
        unsafe {
            pages::put(held, bytes);
            pages::put(seen, bytes);
        }
    }

    /// Look at the whole heap; false without the memory for it. No thread of
    /// the program runs. `running` are the places of the fibers that ran just
    /// before, as [`crate::sampler::still`] gives them.
    fn all(&mut self, running: &[Place]) -> bool {
        let none = Step { up: 0, kind: Kind::Said(Label::Start), down: 0, next: 0, count: 0, bytes: 0 };
        self.steps.push(none);
        pool::each_chunk(&mut |chunk, classes| {
            self.known.push((chunk, classes));
            self.chunks.set(chunk, self.known.len - 1);
        });
        let bytes = (self.known.len * MARKS).max(1);
        (self.free, self.reached) = (pages::get(bytes), pages::get(bytes));
        if self.free.is_null() || self.reached.is_null() || self.steps.short || self.known.short {
            return false;
        }
        let mut registers = Grow::new();
        for place in running {
            for r in place.registers {
                registers.push(r);
            }
        }
        pool::each_free(registers.all(), &mut |b, class| {
            let size = class * BLOCK_STEP;
            // `small` finds only blocks not marked free yet.
            match self.small(b) {
                // SAFETY: the chunk is number `n`.
                Some((n, start, s)) if start == b && s == size => unsafe { mark(self.free, n, b) },
                _ => false,
            }
        });
        pool::each_large_free(&mut |b| {
            self.large.set(b, 2);
        });
        self.from = self.step(0, Kind::Said(Label::Globals));
        globals(&mut |low, high| self.words(low, high, true));
        fiber::each_stack(&mut |s| self.stack(s, running));
        self.drain();
        self.rest();
        !(self.steps.short || self.queue.short)
    }

    /// `heap PAUSE BLOCKS BYTES SHORT`: the nanoseconds the program stood
    /// still, what was found, and 1 when memory ran out on the way. Then
    /// for each path `held COUNT BYTES` and its steps after a tab each: the
    /// type of the blocks, what holds them, and so on up to the root.
    fn write(&mut self, pause: u64, whole: bool, out: &mut Text) {
        let (mut count, mut bytes) = (0, 0);
        for s in self.steps.all() {
            count += s.count;
            bytes += s.bytes;
        }
        let t = pool::totals();
        let large = t.large_bytes.saturating_sub(t.large_freed_bytes).saturating_sub(self.large_bytes);
        out.push(b"heap ");
        out.int(pause);
        out.push(b" ");
        out.int(count);
        out.push(b" ");
        out.int(bytes);
        out.push(if whole { b" 0\n" } else { b" 1\n" });
        if large > 0 {
            out.push(b"held 0 ");
            out.int(large);
            out.push(b"\t");
            out.push(Label::Large.text());
            out.push(b"\t");
            out.push(Label::Runtime.text());
            out.push(b"\n");
        }
        for i in 1..self.steps.len {
            let s = self.steps.all()[i];
            if s.count == 0 {
                continue;
            }
            out.push(b"held ");
            out.int(s.count);
            out.push(b" ");
            out.int(s.bytes);
            let mut at = i;
            while at != 0 {
                let s = self.steps.all()[at];
                match s.kind {
                    Kind::Frame(ret) => {
                        crate::sampler::frames(ret, out);
                    }
                    Kind::Said(label) => {
                        out.push(b"\t");
                        out.push(label.text());
                    }
                    Kind::Type(info) => {
                        out.push(b"\t");
                        // SAFETY: `typed` took it for type information.
                        let name = unsafe { crate::type_name(info as *const TypeInfo) };
                        // Spaces of a type such as `Map<String, Int>` go.
                        for part in name.split(|c| *c == b' ') {
                            out.push(part);
                        }
                        if name.is_empty() {
                            out.push(b"(object)");
                        }
                    }
                }
                at = s.up;
            }
            out.push(b"\n");
        }
    }

    /// Give back the marks; the rest gives itself back.
    #[cfg(windows)]
    fn done(&mut self) {
        let bytes = (self.known.len * MARKS).max(1);
        for marks in [self.free, self.reached] {
            if !marks.is_null() {
                // SAFETY: from `pages::get`, and no longer used.
                unsafe { pages::put(marks, bytes) };
            }
        }
    }

    fn new() -> Walk {
        Walk {
            chunks: Table::new(),
            known: Grow::new(),
            free: core::ptr::null_mut(),
            reached: core::ptr::null_mut(),
            large: Table::new(),
            large_bytes: 0,
            infos: Table::new(),
            probed: Table::new(),
            steps: Grow::new(),
            queue: Grow::new(),
            first: 0,
            from: 0,
            held: core::ptr::null_mut(),
            deep: false,
        }
    }
}

/// Call `f` with the bounds of each writable part of the executable: the
/// program's global values, and the runtime's.
#[cfg(target_os = "linux")]
fn globals(f: &mut dyn FnMut(usize, usize)) {
    #[repr(C)]
    struct Info {
        base: usize,
        name: *const core::ffi::c_char,
        headers: *const Part,
        count: u16,
    }
    #[repr(C)]
    struct Part {
        kind: u32,
        flags: u32,
        offset: usize,
        at: usize,
        physical: usize,
        in_file: usize,
        size: usize,
        align: usize,
    }
    unsafe extern "C" {
        fn dl_iterate_phdr(
            f: unsafe extern "C" fn(*mut Info, usize, *mut core::ffi::c_void) -> core::ffi::c_int,
            data: *mut core::ffi::c_void,
        ) -> core::ffi::c_int;
    }
    /// The first object is the executable.
    unsafe extern "C" fn first(i: *mut Info, _: usize, to: *mut core::ffi::c_void) -> core::ffi::c_int {
        // SAFETY: the loader's description; `to` is the array below.
        unsafe {
            let to = &mut *to.cast::<[(usize, usize); 4]>();
            let mut n = 0;
            for k in 0..(*i).count as usize {
                let p = &*(*i).headers.add(k);
                // PT_LOAD, and PF_W.
                if p.kind == 1 && p.flags & 2 != 0 && n < to.len() {
                    to[n] = ((*i).base + p.at, (*i).base + p.at + p.size);
                    n += 1;
                }
            }
        }
        1
    }
    let mut parts = [(0, 0); 4];
    // SAFETY: `first` is called once, before the call returns.
    unsafe { dl_iterate_phdr(first, (&raw mut parts).cast()) };
    for (low, high) in parts {
        if high > low {
            f(low, high);
        }
    }
}

#[cfg(target_os = "macos")]
fn globals(f: &mut dyn FnMut(usize, usize)) {
    unsafe extern "C" {
        fn _dyld_get_image_header(i: u32) -> *const u8;
        fn getsegmentdata(header: *const u8, name: *const core::ffi::c_char, size: *mut usize) -> *const u8;
    }
    let mut size = 0;
    // SAFETY: image 0 is the executable.
    let data = unsafe { getsegmentdata(_dyld_get_image_header(0), c"__DATA".as_ptr(), &mut size) };
    if !data.is_null() {
        f(data as usize, data as usize + size);
    }
}

#[cfg(windows)]
fn globals(f: &mut dyn FnMut(usize, usize)) {
    unsafe extern "C" {
        #[link_name = "__ImageBase"]
        static IMAGE: u8;
    }
    // SAFETY: the headers of this executable, which every image starts with.
    unsafe {
        let base = &raw const IMAGE as usize;
        let word = |at: usize| (at as *const u32).read_unaligned() as usize;
        let headers = base + word(base + 0x3c);
        let count = word(headers + 4) >> 16;
        let sections = headers + 24 + (word(headers + 20) & 0xffff);
        for i in 0..count {
            let at = sections + i * 40;
            // IMAGE_SCN_MEM_WRITE.
            if word(at + 36) >> 31 != 0 {
                let low = base + word(at + 12);
                f(low, low + word(at + 8));
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn globals(_: &mut dyn FnMut(usize, usize)) {}

/// Answer the request `heap` of the tool at the descriptor `fd`, from a copy
/// of the process; false, with why in `out`, when there can be none. The
/// copy has the connection from then on, and the program closes its own end.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn answer(fd: core::ffi::c_int, out: &mut Text) -> bool {
    use core::ffi::c_int;
    unsafe extern "C" {
        #[cfg(target_os = "macos")]
        fn fork() -> c_int;
        fn _exit(status: c_int) -> !;
        fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn alarm(seconds: core::ffi::c_uint) -> core::ffi::c_uint;
        fn signal(sig: c_int, handler: usize) -> usize;
    }
    #[cfg(target_os = "linux")]
    unsafe fn fork() -> c_int {
        unsafe extern "C" {
            fn syscall(n: core::ffi::c_long, ...) -> core::ffi::c_long;
        }
        // `clone` with `SIGCHLD` and nothing shared. The C library's `fork`
        // waits for its locks, which a carrier that stands still may hold.
        const CLONE: core::ffi::c_long = if cfg!(target_arch = "x86_64") { 56 } else { 220 };
        // SAFETY: the copy goes on with a copy of this stack.
        unsafe { syscall(CLONE, 17usize, 0usize, 0usize, 0usize, 0usize) as c_int }
    }
    crate::trace::find_code();
    let mut places = [const { Place { fiber: 0, sp: 0, fp: 0, high: 0, pc: 0, registers: [0; 31] } }; 64];
    let mut copied = |last: bool| {
        // SAFETY: the copy's only thread is this one. It takes no lock that
        // another may have held and uses only memory of its own
        // ([`own_memory`]), and it ends with `_exit`.
        crate::sampler::still(&mut places, |running, since| unsafe {
            let child = fork();
            if child != 0 {
                return child;
            }
            let pause = sys::now().saturating_sub(since);
            if crate::sampler::went_on() && !last {
                // The program changed its heap while it was copied.
                _exit(1);
            }
            if fork() != 0 {
                _exit(0);
            }
            // Nothing of the program's: no signal handler, no file and no
            // port. A walk that does not end is ended.
            for sig in 1..32 {
                signal(sig, 0);
            }
            alarm(300);
            for other in 0..65536 {
                if other != fd {
                    close(other);
                }
            }
            OWN_MEMORY.store(true, Ordering::Relaxed);
            fiber::alone();
            crate::diag::alone();
            let mut walk = Walk::new();
            let whole = walk.all(running);
            let mut text = Text::new();
            walk.write(pause, whole, &mut text);
            crate::diag::send_answer(fd, &text);
            _exit(0);
        })
    };
    for attempt in 1..=5 {
        let child = copied(attempt == 5);
        if child < 0 {
            break;
        }
        // It ends at once: its own child is no one's to wait for.
        let mut status = 0;
        // SAFETY: a child of this process, and a writable word.
        unsafe { while waitpid(child, &mut status, 0) < 0 && *sys::errno_location() == 4 {} }
        if status == 0 {
            return true;
        }
    }
    out.push(b"!no copy of the process can be made to look at its heap (too little memory, or too many processes)\n");
    false
}

/// Answer the request `heap` of a tool. The system makes no copy of a
/// process here: the walk runs in the program itself, whose carriers stand
/// still until it is done.
#[cfg(windows)]
pub(crate) fn answer(out: &mut Text) {
    crate::trace::find_code();
    let mut places = [const { Place { fiber: 0, sp: 0, fp: 0, high: 0, pc: 0, registers: [0; 31] } }; 64];
    let mut walk = Walk::new();
    let (whole, pause) = crate::sampler::still(&mut places, |running, since| {
        let whole = walk.all(running);
        (whole, sys::now().saturating_sub(since))
    });
    walk.write(pause, whole, out);
    walk.done();
}

/// Whether this process is the copy made to look at the heap: a thread the
/// copy does not have may have held the locks of the C library's `malloc`.
static OWN_MEMORY: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_copy() -> bool {
    OWN_MEMORY.load(Ordering::Relaxed)
}

/// `size` bytes for the copy, or `None` in the program itself. They are
/// never given back.
pub(crate) fn own_memory(size: usize) -> Option<*mut u8> {
    if !is_copy() {
        return None;
    }
    let p = pages::get(size + 16);
    if p.is_null() {
        return Some(p);
    }
    // SAFETY: the first word and what follows it are inside.
    unsafe {
        p.cast::<usize>().write(size);
        Some(p.add(16))
    }
}

/// `p`, from [`own_memory`], with `size` bytes.
///
/// # Safety
/// `p` came from [`own_memory`].
pub(crate) unsafe fn own_memory_grown(p: *mut u8, size: usize) -> Option<*mut u8> {
    let new = own_memory(size)?;
    // SAFETY: guaranteed by the caller; both hold the bytes copied.
    unsafe {
        if !new.is_null() {
            core::ptr::copy_nonoverlapping(p, new, p.sub(16).cast::<usize>().read().min(size));
        }
    }
    Some(new)
}
