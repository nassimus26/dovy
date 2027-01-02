// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The profilers of what a fiber does itself, not of where it is
//! interrupted (chapter 20.9): the waits (locks, channels, conditions,
//! tasks, calls to C, a ready fiber's wait for a carrier) and the
//! allocations with the live heap. Each records the stack of the fiber
//! that waited or allocated. Off, a wait and an allocation outside
//! compiled code each cost one load.
//!
//! Compiled code allocates and frees small blocks by itself, without the
//! runtime. While allocations are recorded, each carrier is told that it
//! has no pool (`fiber::apply_mode`), as in a leak check, and compiled code
//! then calls the runtime.

use crate::diag::{DEPTH, Text};
use crate::sampler::Stacks;
use crate::{fiber, sys};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// Guards the two recordings; held for a few hundred instructions.
static BUSY: AtomicBool = AtomicBool::new(false);

/// What a fiber waited for; the first word of its recorded stack.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Lock,
    Channel,
    Condition,
    Task,
    Foreign,
    /// Ready, and no carrier ran it yet.
    Carrier,
    /// Not a wait: the fiber that held a lock another waited for, with the
    /// time it made the first in the queue wait. Its stack is the one where
    /// it let the lock go.
    Holder,
}

const KINDS: [&[u8]; 7] = [b"lock", b"channel", b"condition", b"task", b"foreign", b"carrier", b"holder"];

/// The shortest wait the profiler records, in nanoseconds; `u64::MAX`
/// while it does not run.
static LEAST: AtomicU64 = AtomicU64::new(u64::MAX);
/// The shortest wait anything records, in [`sys::ticks`] and at most: what
/// a wait is compared with first, without a division.
static LEAST_TICKS: AtomicU64 = AtomicU64::new(u64::MAX);
/// No more than the ticks of a millisecond: x86's counter runs at a
/// gigahertz or more, Arm's at 24 MHz or more.
const MILLI_TICKS: u64 = if cfg!(target_arch = "x86_64") { 1_000_000 } else { 20_000 };
static mut WAITS: Stacks = Stacks::new();
static WAITS_FROM: AtomicU64 = AtomicU64::new(0);
static WAITS_FOR: AtomicU64 = AtomicU64::new(0);

/// How many stops a debugger's list holds, the last ones.
const STOPS: usize = 256;

/// When a debugger had the whole program stopped while it was recorded
/// (20.9): how many times so far, then for each of the last [`STOPS`] when
/// it went on, on the clock of [`sys::now`], and how long it had been
/// stopped by then, all stops together. `dovy dap` writes it just before the
/// program goes on.
#[repr(C)]
pub struct DebugStops {
    count: AtomicU64,
    stops: [[AtomicU64; 2]; STOPS],
}

#[unsafe(no_mangle)]
#[used]
pub static dovy_debug_stops: DebugStops =
    DebugStops { count: AtomicU64::new(0), stops: [const { [const { AtomicU64::new(0) }; 2] }; STOPS] };

/// The nanoseconds from `since` to `now`, without those a debugger had the
/// program stopped.
pub(crate) fn lasted(since: u64, now: u64) -> u64 {
    let passed = now.saturating_sub(since);
    let count = dovy_debug_stops.count.load(Ordering::Relaxed) as usize;
    if count == 0 {
        return passed;
    }
    let stop = |i: usize| dovy_debug_stops.stops[i % STOPS].each_ref().map(|v| v.load(Ordering::Relaxed));
    let [_, all] = stop(count - 1);
    // The newest stop that was over by `since` says how long all up to it
    // were; past the end of the list, the oldest one there stands for it.
    let first = count.saturating_sub(STOPS);
    let before = (first..count).rev().map(stop).find(|s| s[0] <= since);
    let before = before.map_or(if first > 0 { stop(first)[1] } else { 0 }, |s| s[1]);
    passed.saturating_sub(all.saturating_sub(before))
}

/// Whether the profiler records waits.
#[inline]
pub(crate) fn waits_on() -> bool {
    LEAST.load(Ordering::Relaxed) != u64::MAX
}

/// Whether a wait of `ticks` may be recorded, by the profiler or the
/// flight recorder.
#[inline]
pub(crate) fn wanted(ticks: u64) -> bool {
    ticks >= LEAST_TICKS.load(Ordering::Relaxed)
}

/// Set what [`wanted`] compares with.
pub(crate) fn least() {
    let ticks = match (waits_on(), crate::flight::on()) {
        (true, _) => 0,
        (_, true) => MILLI_TICKS,
        _ => u64::MAX,
    };
    LEAST_TICKS.store(ticks, Ordering::Relaxed);
}

/// The running fiber waited `nanos` for `kind`.
#[cold]
pub(crate) fn waited(kind: Kind, nanos: u64) {
    let profiled = waits_on() && nanos >= LEAST.load(Ordering::Relaxed);
    let noted = nanos >= crate::flight::WAIT && crate::flight::on() && crate::flight::room_for_wait();
    if !profiled && !noted {
        return;
    }
    // The thread that looks at the stacks starts with the first wait, and
    // knows where the program's code is.
    crate::diag::start();
    let mut stack = [0; DEPTH];
    stack[0] = kind as usize;
    let n = fiber::own_frames(&mut stack, 1);
    if noted {
        crate::flight::note(crate::flight::FIRST_WAIT + kind as usize, nanos, &stack[1..n]);
    }
    if !profiled {
        return;
    }
    let now = sys::now();
    record(&stack[..n], lasted(now.saturating_sub(nanos).max(WAITS_FROM.load(Ordering::Relaxed)), now));
}

/// The running fiber was ready since `since`.
#[cold]
pub(crate) fn waited_for_carrier(since: u64) {
    profiled(Kind::Carrier, since);
}

/// The running fiber let a lock go that another waited for since `since`.
#[cold]
pub(crate) fn held(since: u64) {
    profiled(Kind::Holder, since);
}

/// Record, for the profiler only, `kind` from `since` until now with the
/// running fiber's stack.
fn profiled(kind: Kind, since: u64) {
    let nanos = lasted(since.max(WAITS_FROM.load(Ordering::Relaxed)), sys::now());
    if !waits_on() || nanos < LEAST.load(Ordering::Relaxed) {
        return;
    }
    let mut stack = [0; DEPTH];
    stack[0] = kind as usize;
    let n = fiber::own_frames(&mut stack, 1);
    record(&stack[..n], nanos);
}

/// Add a wait of `nanos` to the recording; `stack` starts with its kind.
fn record(stack: &[usize], nanos: u64) {
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe { (*(&raw mut WAITS)).add(stack, nanos as usize) };
    BUSY.store(false, Ordering::Release);
}

/// Call `f` on each wait for a lock that has not ended and has lasted for
/// `least` nanoseconds since `from`, with that time; its stack starts with
/// its kind. A fiber that never gets a lock would otherwise not be seen at
/// all.
pub(crate) fn unfinished(from: u64, least: u64, f: &mut dyn FnMut(&[usize], u64)) {
    let now = sys::now();
    fiber::each_parked(&mut |_, _, frames, since| {
        let nanos = lasted(since.max(from), now);
        if since == 0 || nanos < least {
            return;
        }
        let mut stack = [0; DEPTH];
        stack[0] = Kind::Lock as usize;
        let n = frames.len().min(DEPTH - 1);
        stack[1..n + 1].copy_from_slice(&frames[..n]);
        f(&stack[..n + 1], nanos);
    });
}

/// One allocation is recorded for each this many bytes; 0 for none.
static RATE: AtomicUsize = AtomicUsize::new(0);
/// The bytes left before the next.
static LEFT: AtomicUsize = AtomicUsize::new(0);
static mut HEAP: Heap = Heap {
    made: Stacks::new(),
    cycles: Stacks::new(),
    blocks: core::ptr::null_mut(),
    room: 0,
    used: 0,
    live: 0,
    peak: 0,
};
static HEAP_FROM: AtomicU64 = AtomicU64::new(0);

/// A recorded block that is still live; `at` 0 for a free place.
#[derive(Clone, Copy)]
struct Block {
    at: usize,
    size: usize,
    /// The bytes it stands for.
    weight: usize,
    /// Its stack in `Heap::made`.
    stack: usize,
}

struct Heap {
    /// The stacks that allocated, with the bytes each stands for.
    made: Stacks,
    /// The cycles that the collector freed, with how many objects: how many
    /// types, each by its type information, then where the first was made.
    cycles: Stacks,
    /// The live blocks, by address: a table of `room` places, a power of
    /// two, at most half full.
    blocks: *mut Block,
    room: usize,
    used: usize,
    /// The bytes that the live blocks stand for, and the most they did.
    live: usize,
    peak: usize,
}

impl Heap {
    fn place(&self, at: usize) -> usize {
        ((at >> 4) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) as usize >> 20 & (self.room - 1)
    }

    /// The place of `at`, or the free one where it would go.
    ///
    /// # Safety
    /// The table has a free place.
    unsafe fn find(&self, at: usize) -> usize {
        let mut p = self.place(at);
        // SAFETY: `p` stays in the table.
        unsafe {
            while (*self.blocks.add(p)).at != 0 && (*self.blocks.add(p)).at != at {
                p = (p + 1) & (self.room - 1);
            }
        }
        p
    }

    fn put(&mut self, b: Block) {
        if self.used * 2 >= self.room {
            let (old, room) = (self.blocks, self.room);
            let wider = (room * 2).max(1024);
            let fresh = sys::alloc(wider * core::mem::size_of::<Block>()).cast::<Block>();
            if fresh.is_null() {
                return;
            }
            // SAFETY: `fresh` has room for `wider` blocks, `old` holds
            // `room`.
            unsafe {
                core::ptr::write_bytes(fresh, 0, wider);
                (self.blocks, self.room) = (fresh, wider);
                for i in 0..room {
                    let b = *old.add(i);
                    if b.at != 0 {
                        *fresh.add(self.find(b.at)) = b;
                    }
                }
                if !old.is_null() {
                    sys::dealloc(old.cast());
                }
            }
        }
        // SAFETY: the table is at most half full.
        unsafe {
            let p = self.find(b.at);
            self.used += usize::from((*self.blocks.add(p)).at == 0);
            self.live += b.weight;
            self.peak = self.peak.max(self.live);
            *self.blocks.add(p) = b;
        }
    }

    fn take(&mut self, at: usize) {
        if self.used == 0 {
            return;
        }
        // SAFETY: the table is at most half full; the blocks after the one
        // taken move up, so that each is still found from its place.
        unsafe {
            let mut hole = self.find(at);
            if (*self.blocks.add(hole)).at == 0 {
                return;
            }
            self.used -= 1;
            self.live = self.live.saturating_sub((*self.blocks.add(hole)).weight);
            let mut p = hole;
            loop {
                p = (p + 1) & (self.room - 1);
                let b = *self.blocks.add(p);
                if b.at == 0 {
                    break;
                }
                let from = self.place(b.at);
                if (p.wrapping_sub(from) & (self.room - 1)) >= (p.wrapping_sub(hole) & (self.room - 1)) {
                    *self.blocks.add(hole) = b;
                    hole = p;
                }
            }
            (*self.blocks.add(hole)).at = 0;
        }
    }

    fn clear(&mut self) {
        self.made.clear();
        self.cycles.clear();
        (self.live, self.peak) = (0, 0);
        if !self.blocks.is_null() {
            // SAFETY: from `sys::alloc`, and no longer used.
            unsafe { sys::dealloc(self.blocks.cast()) };
        }
        (self.blocks, self.room, self.used) = (core::ptr::null_mut(), 0, 0);
    }
}

/// Whether allocations are recorded.
#[inline]
pub(crate) fn heap_on() -> bool {
    RATE.load(Ordering::Relaxed) != 0
}

/// Whether allocations go through the runtime: the profiler records them, or
/// the flight recorder waits for one.
#[inline]
pub(crate) fn sees_allocations() -> bool {
    heap_on() || crate::flight::picking()
}

/// `size` bytes were allocated at `p`.
#[cold]
pub(crate) fn allocated(p: *mut u8, size: usize) {
    if crate::flight::picking() {
        crate::flight::pick();
    }
    if !heap_on() {
        return;
    }
    let rate = RATE.load(Ordering::Relaxed);
    let left = LEFT.fetch_sub(size, Ordering::Relaxed);
    if rate == 0 || (left > size && left <= rate) {
        return;
    }
    LEFT.store(rate, Ordering::Relaxed);
    let mut stack = [0; DEPTH];
    let n = fiber::own_frames(&mut stack, 0);
    let weight = size.max(rate);
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe {
        let heap = &mut *(&raw mut HEAP);
        // The block may be one whose release was not seen.
        heap.take(p as usize);
        let at = heap.made.add(&stack[..n], weight);
        if at != 0 {
            heap.put(Block { at: p as usize, size, weight, stack: at });
        }
    }
    BUSY.store(false, Ordering::Release);
}

/// The block at `p` is about to be freed.
#[cold]
pub(crate) fn freed(p: *mut u8) {
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe { (*(&raw mut HEAP)).take(p as usize) };
    BUSY.store(false, Ordering::Release);
}

/// Answer `waits` and `memory` requests: `start [NUMBER]`, `read`, `stop`.
pub(crate) fn request(memory: bool, what: &[u8], number: Option<u64>, out: &mut Text) {
    match (memory, what) {
        (false, b"start") => {
            fiber::short_lock(&BUSY);
            // SAFETY: `BUSY` is held.
            unsafe { (*(&raw mut WAITS)).clear() };
            BUSY.store(false, Ordering::Release);
            WAITS_FROM.store(sys::now(), Ordering::Relaxed);
            LEAST.store(number.unwrap_or(0).min(u64::MAX - 1), Ordering::Relaxed);
            least();
            out.push(b"ok\n");
        }
        (false, b"read") => read_waits(out),
        (true, b"start") => {
            stop_heap();
            fiber::short_lock(&BUSY);
            // SAFETY: `BUSY` is held.
            unsafe { (*(&raw mut HEAP)).clear() };
            BUSY.store(false, Ordering::Release);
            let rate = number.unwrap_or(512 * 1024).clamp(1, 1 << 30) as usize;
            LEFT.store(rate, Ordering::Relaxed);
            HEAP_FROM.store(sys::now(), Ordering::Relaxed);
            RATE.store(rate, Ordering::Relaxed);
            fiber::tell_mode();
            out.push(b"ok\n");
        }
        (true, b"read") => read_heap(out),
        (true, b"peak") => {
            // SAFETY: a racy read of a word, of one's own recording.
            out.int(unsafe { (&raw const HEAP.peak).read_volatile() } as u64);
            out.push(b"\n");
        }
        (_, b"stop") => {
            if memory {
                stop_heap()
            } else {
                stop_waits()
            }
            out.push(b"ok\n");
        }
        _ => out.push(b"?"),
    }
}

/// Stop both recordings; what they hold can still be read.
pub(crate) fn stop() {
    stop_waits();
    stop_heap();
}

fn stop_waits() {
    if waits_on() {
        unfinished(WAITS_FROM.load(Ordering::Relaxed), LEAST.load(Ordering::Relaxed), &mut record);
        LEAST.store(u64::MAX, Ordering::Relaxed);
        least();
        WAITS_FOR.store(lasted(WAITS_FROM.load(Ordering::Relaxed), sys::now()), Ordering::Relaxed);
    }
}

fn stop_heap() {
    if RATE.swap(0, Ordering::Relaxed) != 0 {
        fiber::tell_mode();
    }
}

/// `waits NANOS`, then a line for each stack: `KIND COUNT NANOS` and its
/// frames, as in a CPU recording.
fn read_waits(out: &mut Text) {
    fn line(out: &mut Text, stack: &[usize], count: usize, nanos: u64) {
        out.push(KINDS[stack[0]]);
        out.push(b" ");
        out.int(count as u64);
        out.push(b" ");
        out.int(nanos);
        crate::sampler::frames_of(&stack[1..], out);
        out.push(b"\n");
    }
    let ran = if waits_on() {
        lasted(WAITS_FROM.load(Ordering::Relaxed), sys::now())
    } else {
        WAITS_FOR.load(Ordering::Relaxed)
    };
    out.push(b"waits ");
    out.int(ran);
    out.push(b"\n");
    if waits_on() {
        let (from, least) = (WAITS_FROM.load(Ordering::Relaxed), LEAST.load(Ordering::Relaxed));
        unfinished(from, least, &mut |stack, nanos| line(out, stack, 1, nanos));
    }
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe { &*(&raw const WAITS) }.each(|_, stack, count, nanos| line(out, stack, count, nanos as u64));
    BUSY.store(false, Ordering::Release);
}

/// `memory NANOS RATE`, then for each stack that allocated `made SAMPLES
/// BYTES` and its frames, and for each recorded block still live `live SIZE
/// BYTES TYPE`, a tab, and its frames; the type is `-` when the block does
/// not say (text, lists of numbers). Before the live blocks, for each cycle of
/// objects that the collector freed meanwhile, `cycle COUNT OBJECTS`, the types
/// in brackets, each holding the next and the last the first, and the frames
/// of where an object of it was made, if that was recorded.
fn read_heap(out: &mut Text) {
    out.push(b"memory ");
    out.int(lasted(HEAP_FROM.load(Ordering::Relaxed), sys::now()));
    out.push(b" ");
    out.int(RATE.load(Ordering::Relaxed) as u64);
    out.push(b"\n");
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held: no recorded block is freed meanwhile.
    unsafe {
        let heap = &*(&raw const HEAP);
        heap.made.each(|_, stack, count, bytes| {
            out.push(b"made ");
            out.int(count as u64);
            out.push(b" ");
            out.int(bytes as u64);
            crate::sampler::frames_of(stack, out);
            out.push(b"\n");
        });
        heap.cycles.each(|_, stack, count, objects| {
            out.push(b"cycle ");
            out.int(count as u64);
            out.push(b" ");
            out.int(objects as u64);
            let types = stack[0];
            for info in &stack[1..=types] {
                out.push(b"\t[");
                out.push(type_words(*info));
                out.push(b"]");
            }
            crate::sampler::frames_of(&stack[types + 1..], out);
            out.push(b"\n");
        });
        for i in 0..heap.room {
            let b = *heap.blocks.add(i);
            if b.at == 0 {
                continue;
            }
            out.push(b"live ");
            out.int(b.size as u64);
            out.push(b" ");
            out.int(b.weight as u64);
            out.push(b" ");
            // Spaces of a type such as `Map<String, Int>` go.
            let name = type_of(b.at);
            for part in name.split(|c| *c == b' ') {
                out.push(part);
            }
            if name.is_empty() {
                out.push(b"-");
            }
            crate::sampler::frames_of(heap.made.stack(b.stack), out);
            out.push(b"\n");
        }
    }
    BUSY.store(false, Ordering::Release);
}

/// Run `f` while no allocation is recorded, with what calls its argument on
/// the address, the weight and the stack of each recorded block.
pub(crate) fn with_blocks<R>(f: impl FnOnce() -> R) -> R {
    fiber::short_lock(&BUSY);
    let r = f();
    BUSY.store(false, Ordering::Release);
    r
}

/// How many recorded blocks there may be in `mem`, a copy of this process
/// that was made in [`with_blocks`].
pub(crate) fn blocks(mem: &mut impl crate::heap::Memory) -> usize {
    mem.word(&raw const HEAP as usize + core::mem::offset_of!(Heap, room)).unwrap_or(0)
}

/// The address, the weight and the length of the allocating stack of the
/// recorded block `i` in such a copy, if there is one that lives; its stack
/// into `stack`.
pub(crate) fn block(
    mem: &mut impl crate::heap::Memory,
    i: usize,
    stack: &mut [usize; DEPTH],
) -> Option<(usize, usize, usize)> {
    use core::mem::offset_of;
    let heap = &raw const HEAP as usize;
    let b = mem.word(heap + offset_of!(Heap, blocks))? + i * size_of::<Block>();
    let at = mem.word(b + offset_of!(Block, at)).filter(|at| *at != 0)?;
    let weight = mem.word(b + offset_of!(Block, weight))?;
    let place = mem.word(b + offset_of!(Block, stack))?;
    let n = Stacks::read(mem, heap + offset_of!(Heap, made), place, stack);
    Some((at, weight, n))
}

/// The name of the type of the block at `at`, from its header, which may
/// not have been written yet: each address is one the system can read
/// before it is followed.
fn type_of(at: usize) -> &'static [u8] {
    let word = |a: usize| if a != 0 && a.is_multiple_of(8) { crate::diag::word_at(a) } else { None };
    let Some(info) = word(at + 8) else { return b"" };
    let Some(drop) = word(info) else { return b"" };
    let (low, high) = crate::trace::code();
    if drop < low || drop >= high {
        return b"";
    }
    crate::trace::name_of(drop).strip_prefix(b"drop ").unwrap_or(b"")
}

/// The most types of a cycle that are kept.
const CYCLE: usize = 12;

/// The collector is about to free `blocks`, each of which holds the next, and
/// the last the first.
pub(crate) fn cycle(blocks: &[usize]) {
    let info = |at: usize| {
        // SAFETY: a live block, whose header is its first two words.
        unsafe { *(at as *const usize).add(1) }
    };
    // The same cycle found from another of its objects is the same: it
    // starts with the type at the lowest address.
    let first = (0..blocks.len()).min_by_key(|i| info(blocks[*i])).unwrap_or(0);
    let n = blocks.len().min(CYCLE);
    let mut stack = [0; DEPTH];
    stack[0] = n;
    for i in 0..n {
        stack[i + 1] = info(blocks[(first + i) % blocks.len()]);
    }
    let mut len = n + 1;
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe {
        let heap = &mut *(&raw mut HEAP);
        if heap.used > 0 {
            let b = *heap.blocks.add(heap.find(blocks[first]));
            if b.at != 0 {
                let made = heap.made.stack(b.stack);
                let more = made.len().min(DEPTH - len);
                stack[len..len + more].copy_from_slice(&made[..more]);
                len += more;
            }
        }
        heap.cycles.add(&stack[..len], blocks.len());
    }
    BUSY.store(false, Ordering::Release);
}

/// The name of a type by its information.
fn type_words(info: usize) -> &'static [u8] {
    if info == 0 {
        return b"object";
    }
    // SAFETY: the information of an object's type, which never goes.
    let name = unsafe { crate::type_name(info as *const crate::TypeInfo) };
    if name.is_empty() { b"object" } else { name }
}

/// Whether the program says at its end which cycles the collector had to
/// free (`DOVY_CHECK_CYCLES`).
static CHECKS: AtomicBool = AtomicBool::new(false);

/// Called before the first allocation: to say where the objects of a cycle
/// were made, all that are made are recorded.
pub(crate) fn check_cycles() {
    if sys::env_set(b"DOVY_CHECK_CYCLES\0") {
        CHECKS.store(true, Ordering::Relaxed);
        LEFT.store(1, Ordering::Relaxed);
        HEAP_FROM.store(sys::now(), Ordering::Relaxed);
        RATE.store(1, Ordering::Relaxed);
    }
}

/// The program ended, and the cycles that were left are freed.
pub(crate) fn cycles_checked() {
    if !CHECKS.load(Ordering::Relaxed) {
        return;
    }
    stop_heap();
    // One place in the source may be several in the code (a loop that was
    // unrolled): what reads the same is added up.
    let mut found: crate::heap::List<Said> = crate::heap::List::new();
    let mut all = Text::new();
    // SAFETY: the program ended: nothing is recorded any more.
    unsafe { &*(&raw const HEAP) }.cycles.each(|_, stack, count, _| {
        let from = all.bytes().len();
        let types = stack[0];
        for info in &stack[1..=types] {
            all.push(type_words(*info));
            all.push(b" -> ");
        }
        all.push(type_words(stack[1]));
        all.push(b" had to be collected: a `weak` field would free them at once\n");
        for pc in &stack[types + 1..] {
            crate::trace::frames_at(*pc, &mut |name, file, line| {
                if !name.is_empty() && !file.is_empty() && !file.starts_with(b"<") {
                    all.push(b"    made in ");
                    all.push(name);
                    all.push(b"  ");
                    all.push(file);
                    all.push(b":");
                    all.int(line as u64);
                    all.push(b"\n");
                }
            });
        }
        let text = all.bytes();
        let same = |s: &Said| text[s.from..s.to] == text[from..];
        match found.all().iter().position(same) {
            Some(at) => found.all_mut()[at].count += count,
            None => {
                found.push(Said { from, to: text.len(), count });
            }
        }
    });
    found.all_mut().sort_unstable_by_key(|s| core::cmp::Reverse(s.count));
    let mut out = Text::new();
    for s in found.all() {
        out.push(b"cycle check: ");
        out.int(s.count as u64);
        out.push(if s.count == 1 { b" cycle of " } else { b" cycles of " });
        out.push(&all.bytes()[s.from..s.to]);
    }
    sys::write_stderr(out.bytes());
}

/// What is said of some cycles, a part of a text, and how many they are.
#[derive(Clone, Copy)]
struct Said {
    from: usize,
    to: usize,
    count: usize,
}
