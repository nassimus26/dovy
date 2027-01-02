// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A snapshot of the whole heap (chapter 20.9): every live block by what
//! holds it, from the variables of each fiber down, which is why it is not
//! freed.
//!
//! The program is stopped only while the system makes a copy of it: a
//! child process on Linux and macOS ([`crate::diag::heap`]), a process
//! snapshot on Windows, whose pages are shared until one side writes. The
//! copy is read there at leisure, and through [`Memory`] alone, which
//! refuses an address the system has nothing at.
//!
//! What a block references is every word in it that is the address of
//! another live block: a block needs no description of its fields for
//! that, and a build none that a program without a tool would carry.
//! Blocks without type information (texts, lists of numbers, instances of
//! numbers) reference nothing. The same test finds the variables in a
//! stack, where a word that is no longer used counts as one.

use crate::diag::{DEPTH, Text};
use crate::pool::{self, Small};
use crate::sampler::REGISTERS;
use crate::{IMMORTAL, STRONG, WEAK, fiber, sys};
use core::sync::atomic::{AtomicBool, Ordering};

/// The memory of the program as it was.
pub(crate) trait Memory {
    /// Copy the bytes at `at`; false when there are none to read.
    fn read(&mut self, at: usize, to: &mut [u8]) -> bool;

    /// The `len` bytes from `at` on are known to be there.
    fn readable(&mut self, _at: usize, _len: usize) {}

    fn word(&mut self, at: usize) -> Option<usize> {
        let mut b = [0u8; 8];
        (at != 0 && at.is_multiple_of(8) && self.read(at, &mut b)).then(|| usize::from_ne_bytes(b))
    }
}

/// A growable array outside the counted heap. Without memory for more, it
/// keeps what it has.
pub(crate) struct List<T: Copy> {
    ptr: *mut T,
    pub(crate) len: usize,
    cap: usize,
}

impl<T: Copy> List<T> {
    pub(crate) const fn new() -> List<T> {
        List { ptr: core::ptr::null_mut(), len: 0, cap: 0 }
    }

    pub(crate) fn push(&mut self, v: T) -> bool {
        if self.len == self.cap {
            let cap = (self.cap * 2).max(256);
            let bytes = cap * size_of::<T>();
            // SAFETY: `ptr` is null or came from here.
            let p =
                unsafe { if self.ptr.is_null() { sys::alloc(bytes) } else { sys::realloc(self.ptr.cast(), bytes) } };
            if p.is_null() {
                return false;
            }
            (self.ptr, self.cap) = (p.cast(), cap);
        }
        // SAFETY: `len < cap`.
        unsafe { self.ptr.add(self.len).write(v) };
        self.len += 1;
        true
    }

    /// `n` times `v`; false without memory for them.
    fn fill(&mut self, v: T, n: usize) -> bool {
        let p = sys::alloc((n * size_of::<T>()).max(1)).cast::<T>();
        if p.is_null() {
            return false;
        }
        for i in 0..n {
            // SAFETY: room for `n`.
            unsafe { p.add(i).write(v) };
        }
        (self.ptr, self.len, self.cap) = (p, n, n);
        true
    }

    pub(crate) fn all(&self) -> &[T] {
        // SAFETY: `len` were written.
        if self.ptr.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(self.ptr, self.len) } }
    }

    pub(crate) fn all_mut(&mut self) -> &mut [T] {
        // SAFETY: as above.
        if self.ptr.is_null() { &mut [] } else { unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) } }
    }
}

impl<T: Copy> Drop for List<T> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: from `sys::alloc`, and no longer used.
            unsafe { sys::dealloc(self.ptr.cast()) };
        }
    }
}

/// Numbers for pairs of words: an open-addressing table, at most half full.
pub(crate) struct Table {
    /// The pair, and its number plus one; 0 for a free place.
    places: List<(usize, usize, u32)>,
    used: usize,
}

impl Table {
    pub(crate) const fn new() -> Table {
        Table { places: List::new(), used: 0 }
    }

    fn place(&self, a: usize, b: usize) -> usize {
        let h = (a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(31) ^ b as u64;
        let mask = self.places.len - 1;
        let mut p = (h.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20) as usize & mask;
        loop {
            let at = self.places.all()[p];
            if at.2 == 0 || (at.0, at.1) == (a, b) {
                return p;
            }
            p = (p + 1) & mask;
        }
    }

    pub(crate) fn get(&self, a: usize, b: usize) -> Option<u32> {
        if self.used == 0 {
            return None;
        }
        self.places.all()[self.place(a, b)].2.checked_sub(1)
    }

    pub(crate) fn put(&mut self, a: usize, b: usize, number: u32) {
        if self.used * 2 >= self.places.len {
            let mut wider = Table { places: List::new(), used: self.used };
            if !wider.places.fill((0, 0, 0), (self.places.len * 2).max(1024)) {
                return;
            }
            for &(x, y, n) in self.places.all().iter().filter(|e| e.2 != 0) {
                let p = wider.place(x, y);
                wider.places.all_mut()[p] = (x, y, n);
            }
            *self = wider;
        }
        let p = self.place(a, b);
        self.used += usize::from(self.places.all()[p].2 == 0);
        self.places.all_mut()[p] = (a, b, number + 1);
    }
}

/// Where a stack was when the program was copied.
#[derive(Clone, Copy)]
pub(crate) struct Stack {
    /// The words in use lie from `sp` to `high`.
    pub sp: usize,
    pub high: usize,
    /// The interrupted address of a fiber that ran, or 0.
    pub pc: usize,
    /// The frame pointer, or 0 to look for the first frame.
    pub fp: usize,
    /// What the fiber's record holds: its context, and what it starts with.
    pub more: [usize; 2],
    /// The registers of one that ran: their number in the list, plus one.
    pub registers: usize,
}

/// What a step of a path is: [`TYPE`] and a type's number, or [`CODE`] and
/// a return address, or [`WORDS`] and the number of a name.
const TYPE: usize = 0;
const CODE: usize = 1;
const WORDS: usize = 2;
/// A block of the type without a name that the type with the number holds.
const DATA: usize = 3;

const NAMES: [&[u8]; 4] = [b"lazy let", b"held outside Dovy's variables", b"held only by each other", b"weakly held"];
const LAZY: usize = 0;
const OUTSIDE: usize = 1;
const CYCLE: usize = 2;
const WEAKLY: usize = 3;

/// A path from a root to blocks: its last step, the path before it, and the
/// blocks it holds.
#[derive(Clone, Copy)]
struct Node {
    up: u32,
    what: usize,
    of: usize,
    blocks: u64,
    bytes: u64,
}

/// The most paths kept: past it, blocks count for the one above them.
const NODES_MAX: usize = 1 << 16;

/// A large block: its address, the bytes of its memory, and how many of them
/// lie before it.
#[derive(Clone, Copy)]
struct Large {
    at: usize,
    size: usize,
    lead: usize,
}

/// In `Heap::large_at`, for a large block that was freed and is kept for the
/// next of its size.
const KEPT: u32 = u32::MAX - 1;

/// What a block is, by its number: free, not reached yet, referenced by one
/// that is not reached (`MET`), or the node it counts for.
const FREE: u32 = u32::MAX;
const LIVE: u32 = u32::MAX - 1;
const MET: u32 = u32::MAX - 2;

struct Heap<'a, M: Memory> {
    mem: &'a mut M,
    small: Small,
    /// Of each small block, then of each large one.
    state: List<u32>,
    large: List<Large>,
    large_at: Table,
    nodes: List<Node>,
    node_at: Table,
    /// The types met: type information, and the name's place in `trace`.
    types: List<(usize, &'static [u8])>,
    type_at: Table,
    queue: List<u32>,
}

impl<M: Memory> Heap<'_, M> {
    /// The number of the live block `a` is the address of, or the address of
    /// a part of it.
    fn block(&mut self, a: usize) -> Option<usize> {
        if let Some(i) = self.small.number(a) {
            return (self.state.all()[i] != FREE).then_some(i);
        }
        // A large block lies at a multiple of 16; a text in one is referenced
        // by its bytes, 16 further.
        if !a.is_multiple_of(16) || self.small.covers(a) {
            return None;
        }
        self.large_block(a).or_else(|| self.large_block(a - 16))
    }

    fn large_block(&mut self, at: usize) -> Option<usize> {
        if let Some(i) = self.large_at.get(at, 0) {
            // One that was freed and is kept has no number.
            return (i != KEPT).then(|| self.small.count + i as usize);
        }
        let (size, lead) = pool::large_at(self.mem, at)?;
        let count = self.mem.word(at)? as u64;
        let info = self.mem.word(at + 8)?;
        if count & (STRONG | WEAK) == 0 || (info != 0 && self.type_of(info).is_none()) {
            return None;
        }
        let i = self.large.len;
        if i as u32 == KEPT || !self.large.push(Large { at, size, lead }) {
            return None;
        }
        if !self.state.push(LIVE) {
            self.large.len -= 1;
            return None;
        }
        self.large_at.put(at, 0, i as u32);
        Some(self.small.count + i)
    }

    /// The address and the size of a block, and the bytes of its memory that
    /// lie before it.
    fn extent(&self, i: usize) -> (usize, usize, usize) {
        if i < self.small.count {
            let (at, size) = self.small.extent(i);
            (at, size, 0)
        } else {
            let l = self.large.all()[i - self.small.count];
            (l.at, l.size, l.lead)
        }
    }

    /// The number of the type whose information is at `info`.
    fn type_of(&mut self, info: usize) -> Option<usize> {
        if let Some(t) = self.type_at.get(info, 0) {
            return Some(t as usize);
        }
        let (low, high) = crate::trace::code();
        // The runtime's own objects have functions that are not Dovy's, and
        // no name.
        let mut name: &[u8] = b"";
        // Its functions are called `drop T`, `trace T` and `close T`.
        for k in [0, 1, 3] {
            let f = self.mem.word(info + k * 8)?;
            if name.is_empty() && f >= low && f < high {
                let whole = crate::trace::name_of(f);
                let cut = whole.iter().position(|b| *b == b' ').map_or(0, |p| p + 1);
                name = &whole[cut..];
            }
        }
        let t = self.types.len;
        self.types.push((info, name));
        self.type_at.put(info, 0, t as u32);
        Some(t)
    }

    /// The path `up` and one more step. A step that is on the path already
    /// leads back there: a list of a million links is one.
    fn step(&mut self, up: u32, what: usize, of: usize) -> u32 {
        if what == TYPE {
            let mut at = up;
            loop {
                let n = self.nodes.all()[at as usize];
                if (n.what, n.of) == (what, of) {
                    return at;
                }
                if at == 0 || n.what != TYPE {
                    break;
                }
                at = n.up;
            }
        }
        let key = of << 2 | what;
        if let Some(n) = self.node_at.get(up as usize, key) {
            return n;
        }
        if self.nodes.len >= NODES_MAX || !self.nodes.push(Node { up, what, of, blocks: 0, bytes: 0 }) {
            return up;
        }
        let n = self.nodes.len as u32 - 1;
        self.node_at.put(up as usize, key, n);
        n
    }

    /// `block` is held by what the path `up` leads to.
    fn reach(&mut self, block: usize, up: u32) {
        if !matches!(self.state.all()[block], LIVE | MET) {
            return;
        }
        let (at, size, _) = self.extent(block);
        let count = self.mem.word(at).unwrap_or(0) as u64;
        let info = self.mem.word(at + 8).unwrap_or(0);
        // What only weak references keep was destroyed: what it held, others
        // may hold by now.
        let gone = count & (STRONG | IMMORTAL) == 0 && count & WEAK != 0;
        let up = if gone { self.step(0, WORDS, WEAKLY) } else { up };
        let node = match if info == 0 { None } else { self.type_of(info) } {
            Some(t) => self.step(up, TYPE, t),
            None => self.step(up, DATA, 0),
        };
        self.state.all_mut()[block] = node;
        let n = &mut self.nodes.all_mut()[node as usize];
        n.blocks += 1;
        n.bytes += size as u64;
        if info != 0 && !gone {
            self.queue.push(block as u32);
        }
    }

    /// Call `f` with every word of a block after its header.
    fn words(&mut self, block: usize, mut f: impl FnMut(&mut Self, usize)) {
        let (at, size, lead) = self.extent(block);
        let (mut from, mut end) = (at + 16, at + (size - lead) / 8 * 8);
        // Past its elements a list has room, where what was there before may
        // still be. Its type does not say how large an element is: the room
        // for so many of them does, or a little more than that.
        let info = self.mem.word(at + 8).unwrap_or(0);
        if info != 0 && self.type_of(info).is_some_and(|t| self.types.all()[t].1.starts_with(b"List<")) {
            let count = self.mem.word(at + 16).unwrap_or(0);
            let room = self.mem.word(at + 24).unwrap_or(0);
            from = at + crate::LIST_HEAD;
            if room != 0 && count <= room {
                // One that holds references is a multiple of 8 bytes.
                end = end.min(from + (end - from) / room / 8 * 8 * count);
            }
        }
        let mut piece = [0u8; 256];
        while from < end {
            let n = (end - from).min(piece.len());
            if !self.mem.read(from, &mut piece[..n]) {
                return;
            }
            for w in piece[..n].as_chunks::<8>().0 {
                let w = usize::from_ne_bytes(*w);
                if w > 4096 && w.is_multiple_of(8) {
                    f(self, w);
                }
            }
            from += n;
        }
    }

    /// Reach all that the blocks in the queue hold, the nearest first: a
    /// block counts for the shortest path to it.
    fn spread(&mut self) {
        let mut at = 0;
        while at < self.queue.len {
            let b = self.queue.all()[at] as usize;
            at += 1;
            let node = self.state.all()[b];
            self.words(b, |h, w| {
                if let Some(c) = h.block(w) {
                    h.reach(c, node);
                }
            });
        }
        self.queue.len = 0;
    }

    /// The variables of a stack, those of the outermost function first.
    fn stack(&mut self, s: &Stack, registers: &[[usize; REGISTERS]]) {
        let mut up = 0;
        // The stack is read whole: the walk looks back and forth in it.
        let bytes = if s.sp == 0 { 0 } else { s.high.saturating_sub(s.sp) };
        let mut words: List<usize> = List::new();
        if bytes >= 16 && words.fill(0, bytes / 8) {
            // SAFETY: as many bytes as the list holds.
            let to = unsafe { core::slice::from_raw_parts_mut(words.ptr.cast::<u8>(), words.len * 8) };
            // A guard page may lie in between: what can be read of the rest.
            for (i, part) in to.chunks_mut(4096).enumerate() {
                self.mem.read(s.sp + i * 4096, part);
            }
            let (mut code, mut records) = ([0; DEPTH], [0; DEPTH]);
            let base = words.ptr as usize;
            #[cfg(windows)]
            let n = {
                let registers = s.registers.checked_sub(1).and_then(|i| registers.get(i));
                let pc = s.pc.saturating_sub(1);
                crate::look::of_copy(s.sp, pc, registers, words.all(), &mut code, &mut records)
            };
            #[cfg(not(windows))]
            let moved = |a: usize| if a >= s.sp && a < s.high { a - s.sp + base } else { 0 };
            // The saved frame pointers lead through the copy.
            #[cfg(not(windows))]
            for w in words.all_mut() {
                let to = moved(*w);
                if to != 0 && to.is_multiple_of(8) {
                    *w = to;
                }
            }
            // SAFETY: the words of the copy.
            #[cfg(not(windows))]
            let n = unsafe {
                crate::walk::walk_records(
                    crate::trace::code(),
                    base,
                    moved(s.fp),
                    base + words.len * 8,
                    &mut code,
                    Some(&mut records),
                    0,
                )
            };
            let mut end = words.len;
            for k in (0..n).rev() {
                up = self.step(up, CODE, code[k]);
                // What this function has lies below the record of its frame,
                // and above that of the function it called.
                let from = (records[k] - base) / 8 + 2;
                self.variables(&words.all()[from.min(end)..end], up, s, base);
                end = from.saturating_sub(2).min(end);
            }
            if s.pc != 0 && crate::trace::frames_at(s.pc, &mut |_, _, _| {}) {
                up = self.step(up, CODE, s.pc);
            }
            self.variables(&words.all()[..end], up, s, base);
        }
        if let Some(all) = s.registers.checked_sub(1).and_then(|i| registers.get(i)) {
            self.variables(all, up, s, 0);
        }
        for w in s.more {
            if let Some(b) = self.block(w) {
                self.reach(b, 0);
            }
        }
    }

    fn variables(&mut self, words: &[usize], up: u32, s: &Stack, base: usize) {
        for &w in words {
            // One that was an address in the stack is none of a block.
            let inside = w >= base && w < base + (s.high - s.sp);
            if w > 4096
                && !inside
                && w.is_multiple_of(8)
                && let Some(b) = self.block(w)
            {
                self.reach(b, up);
            }
        }
    }
}

/// Write the snapshot of `mem` to `out`: a line `heap BLOCKS BYTES UNSEEN
/// UNSEEN_BYTES`, the last two for the large blocks that nothing leads to,
/// then for each path `held BLOCKS BYTES` and its steps, innermost first,
/// after a tab each: `[TYPE]`, or a frame as in a recording of the
/// processor. While allocations are recorded, `made WEIGHT TYPE` and the
/// stack follow for each recorded block that lives.
pub(crate) fn snapshot<M: Memory>(mem: &mut M, roots: &Roots, out: &mut Text) {
    let mut h = Heap {
        small: Small::new(),
        state: List::new(),
        large: List::new(),
        large_at: Table::new(),
        nodes: List::new(),
        node_at: Table::new(),
        types: List::new(),
        type_at: Table::new(),
        queue: List::new(),
        mem,
    };
    h.small.find(h.mem);
    if !h.state.fill(LIVE, h.small.count) {
        out.push(b"!there is no memory to read the heap with\n");
        return;
    }
    let state = h.state.all_mut();
    let mut free = |i: usize| core::mem::replace(&mut state[i], FREE) != FREE;
    h.small.each_free(h.mem, roots.pools.all(), &mut free);
    if crate::counts_live() {
        // Freed, and kept back by the leak check.
        #[cfg(not(windows))]
        crate::freed::each_kept(|b| _ = h.small.number(b as usize).map(&mut free));
    }
    pool::each_kept_large(h.mem, &mut |p| h.large_at.put(p, 0, KEPT));
    // The path that all start from.
    h.nodes.push(Node { up: 0, what: WORDS, of: usize::MAX, blocks: 0, bytes: 0 });
    let mut stacks = List::new();
    let mut moved = false;
    fiber::each_stack(h.mem, &mut |s| {
        if s.sp == 0 && s.high != 0 {
            // It was waiting when the carriers were looked at, and runs now.
            moved |= !roots.running.all().iter().any(|r| r.high == s.high);
        }
        stacks.push(s);
    });
    if moved && !roots.last {
        out.push(AGAIN);
        return;
    }
    for s in stacks.all().iter().chain(roots.running.all()) {
        h.stack(s, roots.registers.all());
    }
    h.spread();
    let mut cells = List::new();
    fiber::each_lazy(h.mem, &mut |v| _ = cells.push(v));
    rest(&mut h, cells.all());
    write(&mut h, roots, out);
}

/// Everything no variable leads to.
fn rest<M: Memory>(h: &mut Heap<M>, cells: &[usize]) {
    let lazy = h.step(0, WORDS, LAZY);
    for v in cells {
        if let Some(b) = h.block(*v) {
            h.reach(b, lazy);
        }
    }
    h.spread();
    // Those that none of the others references are held by C, by the runtime
    // or in a register; what is left then are cycles.
    for i in 0..h.small.count {
        if matches!(h.state.all()[i], LIVE | MET) && h.mem.word(h.small.extent(i).0 + 8).unwrap_or(0) != 0 {
            h.words(i, |h, w| {
                if let Some(c) = h.block(w)
                    && c != i
                    && h.state.all()[c] == LIVE
                {
                    h.state.all_mut()[c] = MET;
                }
            });
        }
    }
    for (name, which) in [(OUTSIDE, LIVE), (CYCLE, MET)] {
        // Large blocks may be found meanwhile: they are looked at too.
        let mut i = 0;
        while i < h.state.len {
            if h.state.all()[i] == which {
                let up = h.step(0, WORDS, name);
                h.reach(i, up);
                h.spread();
            }
            i += 1;
        }
    }
}

/// The name of a type without the spaces of `Map<String, Int>`.
fn type_name(name: &[u8], out: &mut Text) {
    if name.is_empty() {
        out.push(b"object");
    }
    for part in name.split(|c| *c == b' ') {
        out.push(part);
    }
}

fn write<M: Memory>(h: &mut Heap<M>, roots: &Roots, out: &mut Text) {
    let large = roots.large;
    let (mut blocks, mut bytes) = (0, 0);
    for n in h.nodes.all() {
        (blocks, bytes) = (blocks + n.blocks, bytes + n.bytes);
    }
    let seen = h.large.all().iter().fold(0, |n, l| n + l.size as u64);
    out.push(b"heap ");
    for (i, n) in
        [blocks, bytes, large.0.saturating_sub(h.large.len as u64), large.1.saturating_sub(seen)].iter().enumerate()
    {
        if i > 0 {
            out.push(b" ");
        }
        out.int(*n);
    }
    out.push(b"\n");
    for n in h.nodes.all().iter().filter(|n| n.blocks > 0) {
        out.push(b"held ");
        out.int(n.blocks);
        out.push(b" ");
        out.int(n.bytes);
        let mut at = *n;
        loop {
            match at.what {
                TYPE => {
                    out.push(b"\t[");
                    type_name(h.types.all()[at.of].1, out);
                    out.push(b"]");
                }
                DATA => {
                    let up = h.nodes.all()[at.up as usize];
                    out.push(b"\t[text or numbers");
                    if up.what == TYPE {
                        out.push(b" of ");
                        type_name(h.types.all()[up.of].1, out);
                    }
                    out.push(b"]");
                }
                CODE => crate::sampler::frames_of(&[at.of], out),
                _ if at.of < NAMES.len() => {
                    out.push(b"\t(");
                    out.push(NAMES[at.of]);
                    out.push(b")");
                }
                _ => break,
            }
            at = h.nodes.all()[at.up as usize];
        }
        out.push(b"\n");
    }
    if !crate::watch::heap_on() {
        return;
    }
    let mut stack = [0; DEPTH];
    for i in 0..crate::watch::blocks(h.mem) {
        let Some((at, weight, n)) = crate::watch::block(h.mem, i, &mut stack) else { continue };
        let Some(block) = h.block(at) else { continue };
        out.push(b"made ");
        out.int(weight as u64);
        out.push(b" ");
        let start = h.extent(block).0;
        let info = h.mem.word(start + 8).unwrap_or(0);
        match if info == 0 { None } else { h.type_of(info) } {
            Some(t) => type_name(h.types.all()[t].1, out),
            None => out.push(b"-"),
        }
        crate::sampler::frames_of(&stack[..n], out);
        out.push(b"\n");
    }
}

/// The answer of a copy made while a fiber went on whose variables are then
/// not known.
const AGAIN: &[u8] = b"again";

/// What is known of the program before it is copied.
pub(crate) struct Roots {
    pools: List<usize>,
    /// The fibers that run, where they were a moment before.
    running: List<Stack>,
    registers: List<[usize; REGISTERS]>,
    /// The live large blocks, and their bytes.
    large: (u64, u64),
    /// Answer with what there is: no copy is made after this one.
    last: bool,
}

/// Carriers are asked for their registers too.
static LOOKS: AtomicBool = AtomicBool::new(false);

/// Whether a snapshot is about to be made ([`Roots::find`]).
pub(crate) fn looks() -> bool {
    LOOKS.load(Ordering::Relaxed)
}

impl Roots {
    fn find(last: bool) -> Roots {
        // Found here, where it may take its time.
        crate::trace::code();
        let mut r = Roots { pools: List::new(), running: List::new(), registers: List::new(), large: (0, 0), last };
        pool::each_pool_address(&mut |p| _ = r.pools.push(p));
        LOOKS.store(true, Ordering::SeqCst);
        crate::sampler::look_at_all();
        LOOKS.store(false, Ordering::SeqCst);
        fiber::each_sample(|s| {
            if let Some(n) = s.noted() {
                r.registers.push(core::array::from_fn(|i| n[i + 4]));
                let registers = r.registers.len;
                // One more, as a return address is.
                r.running.push(Stack { pc: n[0] + 1, sp: n[1], fp: n[2], high: n[3], more: [0; 2], registers });
            }
            s.read(&mut [0; DEPTH]);
        });
        let t = pool::totals();
        r.large = (t.allocs[0].saturating_sub(t.frees[0]), t.large_bytes.saturating_sub(t.large_freed_bytes));
        r
    }
}

/// Answer the request `heap` of a tool.
pub(crate) fn take(out: &mut Text) {
    /// How many copies are made at most.
    const TRIES: usize = 20;
    for i in 1..=TRIES {
        let mut text = Text::new();
        crate::diag::with_copy(&Roots::find(i == TRIES), &mut text);
        if text.bytes() != AGAIN {
            out.push(text.bytes());
            return;
        }
    }
}
