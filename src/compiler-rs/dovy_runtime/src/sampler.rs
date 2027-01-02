// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the diagnostics thread ([`crate::diag`]) answers: the counters, the
//! stack of every fiber, and the CPU profiler (chapters 20.6 and 20.9).
//!
//! The profiler interrupts each carrier that runs something with `SIGPROF`,
//! at the rate asked for. The handler writes the return addresses of the
//! fiber it interrupted into the carrier's own [`Sample`], and the
//! diagnostics thread, which alone reads it, adds it to the recording
//! before it interrupts that carrier again. Nothing is named until the
//! recording is read. A program that is not profiled does none of this.

use crate::diag::{DEPTH, Text, walk};
use crate::{fiber, sys};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// A carrier's place for one interrupted stack.
pub(crate) struct Sample {
    /// [`FREE`], [`ASKED`] once its carrier was interrupted, [`TAKEN`]
    /// when the handler is done.
    state: AtomicU32,
    count: AtomicUsize,
    /// The number of the fiber; 0 for `main`.
    fiber: AtomicUsize,
    /// The interrupted address, then the return addresses.
    stack: [AtomicUsize; DEPTH],
    /// The interrupted address, the stack pointer, the frame pointer and the
    /// end of the stack, then the registers, for a snapshot of the heap.
    state_then: [AtomicUsize; 4 + REGISTERS],
}

/// The most general registers a processor here has.
pub(crate) const REGISTERS: usize = 31;

const FREE: u32 = 0;
const ASKED: u32 = 1;
const TAKEN: u32 = 2;

impl Sample {
    pub(crate) const fn new() -> Sample {
        Sample {
            state: AtomicU32::new(FREE),
            count: AtomicUsize::new(0),
            fiber: AtomicUsize::new(0),
            stack: [const { AtomicUsize::new(0) }; DEPTH],
            state_then: [const { AtomicUsize::new(0) }; 4 + REGISTERS],
        }
    }

    /// Called by the handler, on the carrier: the stack that runs at `pc`,
    /// from `sp` to `high`, with frame pointer `fp` and link register `link`.
    ///
    /// # Safety
    /// The words from `sp` to `high` can be read.
    pub(crate) unsafe fn take(&self, pc: usize, link: usize, sp: usize, fp: usize, high: usize, fiber: u64) {
        if self.state.load(Ordering::Acquire) != ASKED {
            return;
        }
        let mut pcs = [0; DEPTH];
        // As a return address is, one past the instruction it stands for.
        pcs[0] = pc + 1;
        // SAFETY: guaranteed by the caller.
        let n = unsafe {
            pcs[1] = crate::walk::unrecorded(crate::trace::code(), pc, sp, link, high);
            let from = if pcs[1] == 0 { 1 } else { 2 };
            walk(sp, fp, high, &mut pcs, from)
        };
        for (to, from) in self.stack.iter().zip(&pcs[..n]) {
            to.store(*from, Ordering::Relaxed);
        }
        self.count.store(n, Ordering::Relaxed);
        self.fiber.store(fiber as usize, Ordering::Relaxed);
        self.state.store(TAKEN, Ordering::Release);
    }

    /// The same by the diagnostics thread, where it has the stack.
    #[cfg(windows)]
    pub(crate) fn put(&self, stack: &[usize], fiber: u64) {
        for (to, from) in self.stack.iter().zip(stack) {
            to.store(*from, Ordering::Relaxed);
        }
        self.count.store(stack.len(), Ordering::Relaxed);
        self.fiber.store(fiber as usize, Ordering::Relaxed);
        self.state.store(TAKEN, Ordering::Release);
    }

    /// Called by the handler before [`Sample::take`]: where the carrier is,
    /// and its registers.
    pub(crate) fn note(&self, place: [usize; 4], registers: impl Iterator<Item = usize>) {
        if self.state.load(Ordering::Acquire) == ASKED {
            let all = place.into_iter().chain(registers).chain(core::iter::repeat(0));
            for (to, v) in self.state_then.iter().zip(all) {
                to.store(v, Ordering::Relaxed);
            }
        }
    }

    /// What [`Sample::note`] kept of the look that was taken, if there is one.
    pub(crate) fn noted(&self) -> Option<[usize; 4 + REGISTERS]> {
        (self.state.load(Ordering::Acquire) == TAKEN)
            .then(|| core::array::from_fn(|i| self.state_then[i].load(Ordering::Relaxed)))
    }

    /// Called by the diagnostics thread: whether the carrier may be
    /// interrupted, which it is about to be.
    pub(crate) fn ask(&self) -> bool {
        self.state.compare_exchange(FREE, ASKED, Ordering::AcqRel, Ordering::Relaxed).is_ok()
    }

    /// Whether the carrier was interrupted, and its stack not read yet.
    pub(crate) fn asked(&self) -> bool {
        self.state.load(Ordering::Acquire) != FREE
    }

    /// It is not to be taken any more, if it was not yet.
    fn disarm(&self) {
        _ = self.state.compare_exchange(ASKED, FREE, Ordering::AcqRel, Ordering::Relaxed);
    }

    /// The signal could not be sent.
    pub(crate) fn unask(&self) {
        self.state.store(FREE, Ordering::Release);
    }

    /// The length of the stack taken, if there is one.
    pub(crate) fn read(&self, out: &mut [usize; DEPTH]) -> Option<usize> {
        self.read_with_fiber(out).map(|(n, _)| n)
    }

    /// The same, and its fiber.
    fn read_with_fiber(&self, out: &mut [usize; DEPTH]) -> Option<(usize, usize)> {
        if self.state.load(Ordering::Acquire) != TAKEN {
            return None;
        }
        let n = self.count.load(Ordering::Relaxed);
        for (to, from) in out.iter_mut().zip(&self.stack[..n]) {
            *to = from.load(Ordering::Relaxed);
        }
        let fiber = self.fiber.load(Ordering::Relaxed);
        self.state.store(FREE, Ordering::Release);
        Some((n, fiber))
    }
}

/// The stacks of a recording, each once with how often it was seen: a
/// table of `room` places (a power of two) into `words`, where a stack is
/// its count, a sum, its length and its addresses. Place 0 of `words` is
/// unused.
pub(crate) struct Stacks {
    places: *mut usize,
    room: usize,
    used: usize,
    words: *mut usize,
    len: usize,
    cap: usize,
}

/// The most words of stacks a recording keeps: 32 MiB. Past it, stacks not
/// seen before are only counted.
const WORDS_MAX: usize = 4 << 20;

impl Stacks {
    pub(crate) const fn new() -> Stacks {
        let none = core::ptr::null_mut();
        Stacks { places: none, room: 0, used: 0, words: none, len: 1, cap: 0 }
    }

    pub(crate) fn clear(&mut self) {
        for p in [self.places, self.words] {
            if !p.is_null() {
                // SAFETY: from `sys::alloc`, and no longer used.
                unsafe { sys::dealloc(p.cast()) };
            }
        }
        *self = Stacks::new();
    }

    fn hash(stack: &[usize]) -> usize {
        stack.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, a| {
            let h = (h ^ *a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            h ^ (h >> 29)
        }) as usize
    }

    /// Make the table twice as large; false without memory for it.
    fn grow(&mut self) -> bool {
        let room = (self.room * 2).max(256);
        let places = sys::alloc(room * 8).cast::<usize>();
        if places.is_null() {
            return false;
        }
        // SAFETY: `places` holds `room` words; the old table holds places
        // of stacks in `words`.
        unsafe {
            core::ptr::write_bytes(places, 0, room);
            for i in 0..self.room {
                let at = *self.places.add(i);
                if at != 0 {
                    let mut p = Stacks::hash(self.stack(at)) & (room - 1);
                    while *places.add(p) != 0 {
                        p = (p + 1) & (room - 1);
                    }
                    *places.add(p) = at;
                }
            }
            if !self.places.is_null() {
                sys::dealloc(self.places.cast());
            }
        }
        (self.places, self.room) = (places, room);
        true
    }

    /// # Safety
    /// `at` is the place of a stack in `words`.
    pub(crate) unsafe fn stack(&self, at: usize) -> &[usize] {
        // SAFETY: guaranteed by the caller.
        unsafe { core::slice::from_raw_parts(self.words.add(at + 3), *self.words.add(at + 2)) }
    }

    /// The stack at the place `at` of the recording that lies at `of` in
    /// `mem`, a copy of this process, into `to`, and its length.
    pub(crate) fn read(mem: &mut impl crate::heap::Memory, of: usize, at: usize, to: &mut [usize; DEPTH]) -> usize {
        let words = mem.word(of + core::mem::offset_of!(Stacks, words)).unwrap_or(0);
        let n = if words == 0 || at == 0 { 0 } else { mem.word(words + (at + 2) * 8).unwrap_or(0).min(DEPTH) };
        for (i, to) in to.iter_mut().take(n).enumerate() {
            *to = mem.word(words + (at + 3 + i) * 8).unwrap_or(0);
        }
        n
    }

    /// Count `stack` once more and add `value` to its sum: its place, or 0
    /// when there is no room for it.
    pub(crate) fn add(&mut self, stack: &[usize], value: usize) -> usize {
        if self.used * 2 >= self.room && !self.grow() {
            return 0;
        }
        let mut p = Stacks::hash(stack) & (self.room - 1);
        // SAFETY: `p` stays in the table, at most half full, and its
        // places are those of stacks.
        unsafe {
            loop {
                let at = *self.places.add(p);
                if at == 0 {
                    break;
                }
                if self.stack(at) == stack {
                    *self.words.add(at) += 1;
                    *self.words.add(at + 1) += value;
                    return at;
                }
                p = (p + 1) & (self.room - 1);
            }
            let end = end_of(self.len, stack.len());
            if end > WORDS_MAX {
                return 0;
            }
            if end > self.cap {
                let cap = (self.cap * 2).max(end).max(8192);
                let words =
                    if self.words.is_null() { sys::alloc(cap * 8) } else { sys::realloc(self.words.cast(), cap * 8) };
                if words.is_null() {
                    return 0;
                }
                (self.words, self.cap) = (words.cast(), cap);
            }
            let to = self.words.add(self.len);
            *to = 1;
            *to.add(1) = value;
            *to.add(2) = stack.len();
            core::ptr::copy_nonoverlapping(stack.as_ptr(), to.add(3), stack.len());
            *self.places.add(p) = self.len;
        }
        let at = self.len;
        self.len = end_of(at, stack.len());
        self.used += 1;
        at
    }

    /// Call `f` with the place, the stack, the count and the sum of each.
    pub(crate) fn each(&self, mut f: impl FnMut(usize, &[usize], usize, usize)) {
        let mut at = 1;
        while at < self.len {
            // SAFETY: stacks follow each other in `words` up to `len`.
            let (stack, count, sum) = unsafe { (self.stack(at), *self.words.add(at), *self.words.add(at + 1)) };
            f(at, stack, count, sum);
            at = end_of(at, stack.len());
        }
    }
}

const fn end_of(at: usize, len: usize) -> usize {
    at + 3 + len
}

/// The recording of the CPU profiler, used by the diagnostics thread alone.
struct Cpu {
    /// Nanoseconds between two samples; 0 while it does not run.
    every: u64,
    next: u64,
    started: u64,
    /// How long it ran, once stopped.
    ran: u64,
    /// Samples taken, and those of them that had no room.
    samples: u64,
    lost: u64,
    stacks: Stacks,
    /// The fibers that do not run are looked at too, as often as that takes
    /// little of the time: a stack is where the name of what its fiber waits
    /// for is, how long that is, and its addresses; its sum is how many
    /// samples it stands for.
    wall: bool,
    off: Stacks,
    /// The samples since the last look at them, and when the next may be.
    since: u64,
    look_at: u64,
    /// A stack goes on with those of the fiber that started its fiber, and so
    /// on, as often as finding them takes little of the time.
    tasks: bool,
    /// The name of the counter that drives it in place of the clock, or
    /// empty: a stack's sum is then how many of its events it stands for.
    event: &'static [u8],
    /// The same of the recording, which stays once it stopped.
    by: &'static [u8],
    /// The processor's counters when it started, and how far they went.
    before: crate::hardware::Counts,
    counted: crate::hardware::Counts,
}

static mut CPU: Cpu = Cpu {
    every: 0,
    next: 0,
    started: 0,
    ran: 0,
    samples: 0,
    lost: 0,
    stacks: Stacks::new(),
    wall: false,
    off: Stacks::new(),
    since: 0,
    look_at: 0,
    tasks: false,
    event: b"",
    by: b"",
    before: [None; crate::hardware::KINDS],
    counted: [None; crate::hardware::KINDS],
};

/// The recording.
fn cpu() -> &'static mut Cpu {
    // SAFETY: only the diagnostics thread calls this, and no caller keeps
    // the reference over a call of another.
    unsafe { &mut *(&raw mut CPU) }
}

/// How long the diagnostics thread waits for a request, in milliseconds:
/// until the next sample is due, or for good (-1).
pub(crate) fn wait_millis() -> i32 {
    if crate::diag::held() {
        return -1;
    }
    let c = cpu();
    if c.every != 0 {
        // The rest, less than a millisecond, is waited in `tick`.
        return (c.next.saturating_sub(sys::now()) / 1_000_000) as i32;
    }
    // Rounded up: `poll` would else return at once, again and again, for
    // the last millisecond.
    crate::flight::due().map_or(-1, |t| t.saturating_sub(sys::now()).div_ceil(1_000_000) as i32)
}

/// Take the samples that are due.
pub(crate) fn tick() {
    // Before `main` and after it there is nothing to see.
    if crate::diag::held() {
        return;
    }
    let c = cpu();
    let now = sys::now();
    crate::flight::tick(now, c.every == 0);
    if c.every == 0 {
        return;
    }
    if now < c.next {
        if c.next - now >= 1_000_000 {
            // Woken for something else: `poll` waits for the rest.
            return;
        }
        // Less than a millisecond, which `poll` cannot wait.
        sys::pause(c.next - now);
    }
    if crate::diag::held() {
        return;
    }
    // Samples missed are not made up for: they would all be of one moment.
    c.next = (c.next + c.every).max(sys::now());
    collect();
    if c.event.is_empty() {
        fiber::interrupt_carriers(true);
    } else {
        // The counter interrupts them.
        arm(true);
    }
    if c.wall {
        c.since += 1;
        let now = sys::now();
        if now >= c.look_at {
            look_at_waiting(now);
        }
    }
}

/// Add the stack of every fiber that waits, for all the samples since they
/// were last added.
fn look_at_waiting(now: u64) {
    /// Between two looks passes this many times what one takes.
    const REST: u64 = 20;
    let c = cpu();
    let weight = core::mem::take(&mut c.since);
    if weight == 0 {
        return;
    }
    fiber::each_parked(&mut |_, state, frames, _| {
        let mut stack = [0; DEPTH];
        (stack[0], stack[1]) = (state.as_ptr() as usize, state.len());
        let n = frames.len().min(DEPTH - 2);
        stack[2..n + 2].copy_from_slice(&frames[..n]);
        c.samples += weight;
        if c.off.add(&stack[..n + 2], weight as usize) == 0 {
            c.lost += weight;
        }
    });
    let ended = sys::now();
    c.look_at = ended + (ended - now) * REST;
}

/// The events that can drive the profiler: see [`crate::hardware`].
#[cfg(any(target_os = "linux", target_os = "android"))]
mod driven {
    use super::{DEPTH, cpu};
    use crate::{fiber, hardware};

    /// The event of that name, and what the program calls it.
    pub(super) fn event(name: &[u8]) -> Option<(usize, &'static [u8])> {
        hardware::name_of(name)
    }

    pub(super) fn start(event: usize, hz: u64) -> bool {
        hardware::follow_event(event, hz)
    }

    pub(super) fn stop() {
        hardware::stop_event();
    }

    /// Add the stacks the event took, each for the events since the one
    /// before it on its carrier.
    pub(super) fn collect() {
        let c = cpu();
        fiber::each_sample_and_place(|s, at| {
            let mut stack = [0; DEPTH];
            if let Some(n) = s.read(&mut stack) {
                let events = hardware::events_taken(at);
                if events > 0 {
                    c.samples += events;
                    if c.stacks.add(&stack[..n], events as usize) == 0 {
                        c.lost += events;
                    }
                }
            }
        });
    }
}

/// Only Linux has a counter interrupt the thread that reached it.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod driven {
    pub(super) fn event(_: &[u8]) -> Option<(usize, &'static [u8])> {
        None
    }

    pub(super) fn start(_: usize, _: u64) -> bool {
        false
    }

    pub(super) fn stop() {}

    pub(super) fn collect() {}
}

/// Have the next event of each carrier take its stack or, without `on`, none.
fn arm(on: bool) {
    fiber::each_sample(|s| {
        if on {
            s.ask();
        } else {
            s.disarm();
        }
    });
}

/// A look at every carrier is to come, which signals ask for: a counter that
/// drives the profiler takes none meanwhile.
fn make_way() {
    if !cpu().event.is_empty() {
        arm(false);
    }
}

/// Add the samples the carriers have taken to the recording.
fn collect() {
    let c = cpu();
    if !c.event.is_empty() {
        driven::collect();
        return;
    }
    if c.tasks {
        collect_with_tasks();
        return;
    }
    fiber::each_sample(|s| {
        let mut stack = [0; DEPTH];
        if let Some(n) = s.read(&mut stack) {
            c.samples += 1;
            if c.stacks.add(&stack[..n], 0) == 0 {
                c.lost += 1;
            }
        }
    });
}

/// A stack that a carrier took, and the fiber it is of.
#[derive(Clone, Copy)]
struct Taken {
    stack: [usize; DEPTH],
    count: usize,
    fiber: u64,
}

/// As [`collect`], each stack going on with those of the fibers that its own
/// descends from, which wait for it most of the time.
fn collect_with_tasks() {
    /// The most fibers a stack goes through.
    const DEEP: usize = 16;
    /// Between two searches passes this many times what one takes.
    const REST: u64 = 20;
    let c = cpu();
    let mut taken: crate::heap::List<Taken> = crate::heap::List::new();
    fiber::each_sample(|s| {
        let mut stack = [0; DEPTH];
        if let Some((count, fiber)) = s.read_with_fiber(&mut stack) {
            taken.push(Taken { stack, count, fiber: fiber as u64 });
        }
    });
    let from = sys::now();
    // Each fiber on the way up with the one that started it.
    let mut above: crate::heap::List<(u64, u64)> = crate::heap::List::new();
    let mut stacks: crate::heap::List<Taken> = crate::heap::List::new();
    if from >= c.look_at && taken.all().iter().any(|t| t.fiber != 0) {
        let mut ids: crate::heap::List<u64> = crate::heap::List::new();
        for t in taken.all() {
            ids.push(t.fiber);
        }
        // The newest are first, and a fiber is newer than what started it:
        // one pass finds the whole way.
        fiber::each_parent(&mut |id, parent| {
            if ids.all().contains(&id) && above.push((id, parent as u64)) && !ids.all().contains(&(parent as u64)) {
                ids.push(parent as u64);
            }
        });
        fiber::each_parked_of(ids.all(), &mut |id, frames| {
            let mut stack = [0; DEPTH];
            stack[..frames.len()].copy_from_slice(frames);
            stacks.push(Taken { stack, count: frames.len(), fiber: id as u64 });
        });
        let now = sys::now();
        c.look_at = now + (now - from) * REST;
    }
    for t in taken.all_mut() {
        let mut at = t.fiber;
        for _ in 0..DEEP {
            let Some((_, parent)) = above.all().iter().find(|a| a.0 == at && at != 0) else { break };
            at = *parent;
            if let Some(more) = stacks.all().iter().find(|s| s.fiber == at) {
                let n = more.count.min(DEPTH - t.count);
                t.stack[t.count..t.count + n].copy_from_slice(&more.stack[..n]);
                t.count += n;
            }
        }
        c.samples += 1;
        if c.stacks.add(&t.stack[..t.count], 0) == 0 {
            c.lost += 1;
        }
    }
}

/// A tool left: the profiler it may have started stops, so that a tool
/// that was killed leaves nothing running.
pub(crate) fn left() {
    if OWN.load(Ordering::Relaxed) != 0 {
        return;
    }
    stop();
    crate::watch::stop();
}

/// Stop the CPU profiler, if it runs; what it recorded stays.
pub(crate) fn stop() {
    let c = cpu();
    if c.every != 0 {
        c.ran = crate::watch::lasted(c.started, sys::now());
        c.every = 0;
        crate::spans::record(false);
        let now = crate::hardware::read();
        c.counted = core::array::from_fn(|i| now[i].zip(c.before[i]).map(|(now, before)| now.saturating_sub(before)));
        if !c.event.is_empty() {
            collect();
            arm(false);
            driven::stop();
            c.event = b"";
        }
    }
}

/// Have a recording of the CPU profiler that was just started begin now.
pub(crate) fn restart() {
    let c = cpu();
    if c.every != 0 {
        fiber::each_sample(|s| {
            s.read(&mut [0; DEPTH]);
        });
        c.stacks.clear();
        c.off.clear();
        (c.samples, c.lost, c.since, c.look_at) = (0, 0, 0, 0);
        c.before = crate::hardware::read();
        c.started = sys::now();
        c.next = c.started + c.every;
    }
}

/// The recordings the program itself started (`perf.profile`): a bit each
/// for `cpu`, `waits` and `memory`. A tool does not take them over.
static OWN: AtomicU32 = AtomicU32::new(0);

fn bit_of(what: &[u8]) -> u32 {
    match what {
        b"cpu" => 1,
        b"waits" => 2,
        b"memory" => 4,
        _ => 0,
    }
}

/// Answer one request of the program to itself.
pub(crate) fn own_request(line: &[u8], out: &mut Text) {
    let mut words = line.split(|b| *b == b' ').filter(|w| !w.is_empty());
    let bit = bit_of(words.next().unwrap_or(b""));
    let action = words.next().unwrap_or(b"");
    if action == b"start" {
        let runs = OWN.load(Ordering::Relaxed) & bit != 0;
        let taken = match bit {
            1 => cpu().every != 0,
            2 => crate::watch::waits_on(),
            4 => crate::watch::heap_on(),
            _ => false,
        };
        if runs || taken {
            out.push(if runs { b"!the program records this already\n" } else { b"!a tool records this already\n" });
            return;
        }
    }
    request(line, out);
    match action {
        b"start" if out.bytes().first() != Some(&b'!') => _ = OWN.fetch_or(bit, Ordering::Relaxed),
        b"stop" => _ = OWN.fetch_and(!bit, Ordering::Relaxed),
        _ => {}
    }
}

/// Answer one request of a tool.
pub(crate) fn tool_request(line: &[u8], out: &mut Text) {
    let mut words = line.split(|b| *b == b' ').filter(|w| !w.is_empty());
    let what = words.next().unwrap_or(b"");
    if OWN.load(Ordering::Relaxed) & bit_of(what) != 0 && matches!(words.next(), Some(b"start" | b"stop")) {
        out.push(b"!the program records this itself\n");
        return;
    }
    request(line, out);
}

/// Answer one request.
fn request(line: &[u8], out: &mut Text) {
    let mut words = line.split(|b| *b == b' ').filter(|w| !w.is_empty());
    match (words.next().unwrap_or(b""), words.next().unwrap_or(b"")) {
        (b"stats", _) => crate::fs::stats_text(&mut |b| out.push(b)),
        (b"stacks", _) => stacks(out),
        (b"tasks", _) => tasks(out),
        (b"program", _) => {
            let mut path = [0; 4096];
            let n = sys::exe_path(&mut path);
            out.push(&path[..n]);
        }
        (b"cpu", b"start") => {
            let hz = words.next().and_then(number).unwrap_or(99).clamp(1, 10_000);
            if !sys::handle_profile(fiber::on_profile) {
                out.push(b"!SIGPROF is the program's own\n");
                return;
            }
            // What an earlier use of the samples left is not of this one.
            fiber::each_sample(|s| {
                s.read(&mut [0; DEPTH]);
            });
            let c = cpu();
            c.stacks.clear();
            c.off.clear();
            (c.samples, c.lost, c.ran, c.since, c.look_at) = (0, 0, 0, 0, 0);
            c.by = b"";
            let (how, event) = (words.next(), words.next().unwrap_or(b""));
            c.wall = how == Some(b"wall");
            c.tasks = how == Some(b"tasks");
            if how == Some(b"event") {
                let Some((at, name)) = driven::event(event) else {
                    out.push(
                        b"!only Linux lets a counter of the processor take the stacks; without --event \
                        a recording says the instructions and cycles of the whole, where the system tells them\n",
                    );
                    return;
                };
                if !driven::start(at, hz) {
                    driven::stop();
                    out.push(b"!");
                    out.push(crate::hardware::why());
                    out.push(b"\n");
                    return;
                }
                (c.event, c.by) = (name, name);
            }
            c.before = crate::hardware::read();
            c.started = sys::now();
            c.every = 1_000_000_000 / hz;
            c.next = c.started;
            out.push(if c.wall {
                b"ok wall"
            } else if c.tasks {
                b"ok tasks"
            } else {
                b"ok"
            });
            crate::spans::record(true);
            if !c.by.is_empty() {
                out.push(b" event ");
                out.push(c.by);
            }
            out.push(b"\n");
        }
        (b"cpu", b"stop") => {
            if records_waiting() {
                look_at_waiting(sys::now());
            }
            stop();
            collect();
            out.push(b"ok\n");
        }
        (b"cpu", b"read") => recording(out),
        (b"heap", _) => crate::heap::take(out),
        (b"flight", _) => crate::flight::read(out),
        (what @ (b"waits" | b"memory"), action) => {
            crate::watch::request(what == b"memory", action, words.next().and_then(number), out)
        }
        _ => out.push(b"?"),
    }
}

fn number(word: &[u8]) -> Option<u64> {
    word.iter()
        .try_fold(0u64, |n, b| b.is_ascii_digit().then(|| n.saturating_mul(10).saturating_add(u64::from(b - b'0'))))
}

/// The recording: a line `cpu NANOS SAMPLES LOST`, with the name of the
/// counter that drove it after them, if one did; then
/// `counters INSTRUCTIONS CYCLES CACHE-MISSES BRANCH-MISSES`, 0 for what is not
/// known, once it stopped; then the spans that ended ([`crate::spans`]), and a line for each stack: its count, and its
/// frames, innermost first, after a tab each: `function` or
/// `function file:line`.
fn recording(out: &mut Text) {
    let c = cpu();
    out.push(b"cpu ");
    out.int(if c.every != 0 { crate::watch::lasted(c.started, sys::now()) } else { c.ran });
    out.push(b" ");
    out.int(c.samples);
    out.push(b" ");
    out.int(c.lost);
    if !c.by.is_empty() {
        out.push(b" ");
        out.push(c.by);
    }
    out.push(b"\n");
    if c.every == 0 && c.counted.iter().any(Option::is_some) {
        out.push(b"counters");
        for n in c.counted {
            out.push(b" ");
            out.int(n.unwrap_or(0));
        }
        out.push(b"\n");
    }
    crate::spans::read(out);
    c.stacks.each(|_, stack, count, sum| {
        out.int(if c.by.is_empty() { count } else { sum } as u64);
        frames_from(stack, out);
        out.push(b"\n");
    });
    c.off.each(|_, stack, _, sum| {
        out.int(sum as u64);
        out.push(b"\t(");
        // SAFETY: the names of the states are constants of the runtime.
        out.push(unsafe { core::slice::from_raw_parts(stack[0] as *const u8, stack[1]) });
        out.push(b")");
        frames_of(&stack[2..], out);
        out.push(b"\n");
    });
}

/// Whether the fibers that wait are being recorded.
fn records_waiting() -> bool {
    let c = cpu();
    c.every != 0 && c.wall
}

/// Write the frames of `stack`, whose first address is an interrupted one:
/// it may be C's or the runtime's, which the executable's symbols name.
pub(crate) fn frames_from(stack: &[usize], out: &mut Text) {
    if let Some(pc) = stack.first()
        && !frames(*pc, out)
    {
        let name = crate::diag::symbol(pc - 1);
        out.push(b"\t");
        out.push(if name.is_empty() { b"(native code)" } else { name });
    }
    frames_of(stack.get(1..).unwrap_or(&[]), out);
}

/// Write the frames of the return addresses `stack`.
pub(crate) fn frames_of(stack: &[usize], out: &mut Text) {
    for pc in stack {
        frames(*pc, out);
    }
}

/// Write the frames at the return address `pc`, the inlined ones first;
/// false when it is not in Dovy code.
fn frames(pc: usize, out: &mut Text) -> bool {
    crate::trace::frames_at(pc, &mut |name, file, line| {
        if name.is_empty() {
            return;
        }
        out.push(b"\t");
        out.push(name);
        out.push(b" ");
        place(file, line as u64, out);
    })
}

/// `file:line`, or the file alone where no line is known.
fn place(file: &[u8], line: u64, out: &mut Text) {
    out.push(file);
    out.push(b":");
    if line != 0 {
        out.int(line);
    }
}

/// Have every carrier that runs something look at itself, and wait until
/// they have; the looks stay to be read.
pub(crate) fn look_at_all() {
    if !sys::handle_profile(fiber::on_profile) {
        return;
    }
    make_way();
    fiber::each_sample(|s| {
        s.read(&mut [0; DEPTH]);
    });
    fiber::interrupt_carriers(true);
    let until = sys::now() + PATIENCE;
    loop {
        let mut left = false;
        fiber::each_sample(|s| left |= s.asked() && s.noted().is_none());
        if !left || sys::now() > until {
            return;
        }
        sys::pause(20_000);
    }
}

/// How long the stacks of running fibers are waited for at most, in
/// nanoseconds: a carrier answers its signal once the system runs it, which
/// a busy machine may do hundreds of milliseconds later.
const PATIENCE: u64 = 5_000_000_000;

/// The stack of every fiber, as a failure prints one.
pub(crate) fn stacks(out: &mut Text) {
    let more = each_fiber(&mut |id, state, stack| {
        if id == 0 {
            out.push(b"main");
        } else {
            out.push(b"fiber ");
            out.int(id as u64);
        }
        out.push(b" (");
        out.push(state);
        out.push(b")\n");
        for pc in stack {
            crate::trace::frames_at(*pc, &mut |name, file, line| {
                if !name.is_empty() {
                    out.push(b"  at ");
                    out.push(name);
                    out.push(b"  ");
                    place(file, line as u64, out);
                    out.push(b"\n");
                }
            });
        }
    });
    if more > 0 {
        out.push(b"... ");
        out.int(more as u64);
        out.push(b" more fibers\n");
    }
}

/// A line `tasks FIBERS`, all there are, then one for each whose stack was
/// read: its number, that of the fiber that started it, its state after a
/// tab, and its frames as in a recording.
fn tasks(out: &mut Text) {
    let mut parents: crate::heap::List<(u64, usize)> = crate::heap::List::new();
    fiber::each_parent(&mut |id, parent| _ = parents.push((id, parent)));
    parents.all_mut().sort_unstable_by_key(|p| p.0);
    let mut text = Text::new();
    let mut shown = 0;
    each_fiber(&mut |id, state, stack| {
        shown += 1;
        text.int(id as u64);
        text.push(b" ");
        let all = parents.all();
        let parent = all.binary_search_by_key(&(id as u64), |p| p.0).map_or(0, |i| all[i].1);
        text.int(parent as u64);
        text.push(b"\t");
        text.push(state);
        frames_of(stack, &mut text);
        text.push(b"\n");
    });
    out.push(b"tasks ");
    out.int((parents.len + 1).max(shown) as u64);
    out.push(b"\n");
    out.push(text.bytes());
}

/// Call `f` with the number, the state and the stack of every fiber, the
/// running ones first; how many more there are.
fn each_fiber(f: &mut dyn FnMut(usize, &[u8], &[usize])) -> usize {
    // One that ran may wait by the second look, or run on another thread.
    let mut seen: crate::heap::List<usize> = crate::heap::List::new();
    if sys::handle_profile(fiber::on_profile) {
        // A look taken before, by the flight recorder, is in the way. The
        // profiler, when it runs, loses the samples read here.
        make_way();
        fiber::each_sample(|s| {
            s.read(&mut [0; DEPTH]);
        });
        let mut left = fiber::interrupt_carriers(true);
        let until = sys::now() + PATIENCE;
        while left > 0 {
            fiber::each_sample(|s| {
                let mut stack = [0; DEPTH];
                if let Some((n, id)) = s.read_with_fiber(&mut stack) {
                    left = left.saturating_sub(1);
                    if !seen.all().contains(&(id)) {
                        f(id, b"running", &stack[..n]);
                        seen.push(id);
                    }
                }
            });
            if left == 0 || sys::now() > until {
                break;
            }
            sys::pause(100_000);
        }
    }
    fiber::each_parked(&mut |id, state, stack, _| {
        if !seen.all().contains(&id) {
            f(id, state, stack);
        }
    })
}
