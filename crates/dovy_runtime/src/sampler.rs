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
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// A carrier's place for one interrupted stack.
pub(crate) struct Sample {
    /// [`FREE`], [`ASKED`] once its carrier was interrupted, [`TAKEN`]
    /// when the handler is done.
    state: AtomicU32,
    count: AtomicUsize,
    /// The number of the fiber; 0 for `main`.
    fiber: AtomicUsize,
    /// Its stack pointer and frame pointer.
    sp: AtomicUsize,
    fp: AtomicUsize,
    /// Its general registers, when it is to stand still.
    registers: [AtomicUsize; REGISTERS],
    /// The interrupted address, then the return addresses.
    stack: [AtomicUsize; DEPTH],
}

/// The most general registers a processor has.
const REGISTERS: usize = 31;
/// Whether the carriers are to stand still ([`still`]): 0, or the number of
/// the attempt from bit 32 on and how many stand below it.
static STILL: AtomicU64 = AtomicU64::new(0);
/// Whether a carrier went on before it was told to.
static WENT_ON: AtomicBool = AtomicBool::new(false);

/// Where a running fiber is.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub fiber: usize,
    pub sp: usize,
    pub fp: usize,
    /// Where its stack ends, on Windows; 0 elsewhere.
    pub high: usize,
    /// The place of its code, as a return address.
    pub pc: usize,
    pub registers: [usize; REGISTERS],
}

const FREE: u32 = 0;
const ASKED: u32 = 1;
const TAKEN: u32 = 2;

impl Sample {
    pub(crate) const fn new() -> Sample {
        Sample {
            state: AtomicU32::new(FREE),
            count: AtomicUsize::new(0),
            fiber: AtomicUsize::new(0),
            sp: AtomicUsize::new(0),
            fp: AtomicUsize::new(0),
            registers: [const { AtomicUsize::new(0) }; REGISTERS],
            stack: [const { AtomicUsize::new(0) }; DEPTH],
        }
    }

    /// Called by the handler, on the carrier: the stack that runs at `pc`,
    /// from `sp` to `high`, with frame pointer `fp`.
    ///
    /// # Safety
    /// The words from `sp` to `high` can be read.
    pub(crate) unsafe fn take(&self, pc: usize, sp: usize, fp: usize, high: usize, fiber: u64, registers: &[usize]) {
        if self.state.load(Ordering::Acquire) != ASKED {
            return;
        }
        let mut pcs = [0; DEPTH];
        // As a return address is, one past the instruction it stands for.
        pcs[0] = pc + 1;
        // SAFETY: guaranteed by the caller.
        let n = unsafe { walk(sp, fp, high, &mut pcs, 1) };
        self.keep(&pcs[..n], sp, fp, fiber, registers);
    }

    /// Keep the stack `pcs` of the fiber `fiber`, which [`Sample::ask`]
    /// asked for.
    pub(crate) fn keep(&self, pcs: &[usize], sp: usize, fp: usize, fiber: u64, registers: &[usize]) {
        for (to, from) in self.stack.iter().zip(pcs) {
            to.store(*from, Ordering::Relaxed);
        }
        self.count.store(pcs.len(), Ordering::Relaxed);
        self.fiber.store(fiber as usize, Ordering::Relaxed);
        self.sp.store(sp, Ordering::Relaxed);
        self.fp.store(fp, Ordering::Relaxed);
        if STILL.load(Ordering::Relaxed) != 0 {
            for (to, from) in self.registers.iter().zip(registers) {
                to.store(*from, Ordering::Relaxed);
            }
        }
        self.state.store(TAKEN, Ordering::Release);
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

    /// The signal could not be sent.
    pub(crate) fn unask(&self) {
        self.state.store(FREE, Ordering::Release);
    }

    /// The length of the stack taken, if there is one.
    pub(crate) fn read(&self, out: &mut [usize; DEPTH]) -> Option<usize> {
        self.read_with_fiber(out).map(|(n, _)| n)
    }

    /// Where the interrupted fiber was.
    fn read_place(&self) -> Option<Place> {
        if self.state.load(Ordering::Acquire) != TAKEN {
            return None;
        }
        let word = |a: &AtomicUsize| a.load(Ordering::Relaxed);
        let place = Place {
            fiber: word(&self.fiber),
            sp: word(&self.sp),
            fp: word(&self.fp),
            high: 0,
            pc: word(&self.stack[0]),
            registers: core::array::from_fn(|i| word(&self.registers[i])),
        };
        self.state.store(FREE, Ordering::Release);
        Some(place)
    }

    /// The same as [`Sample::read`], and its fiber.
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
}

static mut CPU: Cpu = Cpu { every: 0, next: 0, started: 0, ran: 0, samples: 0, lost: 0, stacks: Stacks::new() };

/// The recording.
fn cpu() -> &'static mut Cpu {
    // SAFETY: only the diagnostics thread calls this, and no caller keeps
    // the reference over a call of another.
    unsafe { &mut *(&raw mut CPU) }
}

/// How long the diagnostics thread waits for a request, in milliseconds:
/// until the next sample is due, or for good (-1).
pub(crate) fn wait_millis() -> i32 {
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
    let c = cpu();
    let now = sys::now();
    crate::flight::tick(now, c.every == 0);
    if c.every == 0 {
        return;
    }
    if now < c.next {
        // Less than a millisecond, which `poll` cannot wait.
        sys::pause(c.next - now);
    }
    // Samples missed are not made up for: they would all be of one moment.
    c.next = (c.next + c.every).max(sys::now());
    collect();
    fiber::interrupt_carriers(true);
}

/// Add the samples the carriers have taken to the recording.
fn collect() {
    let c = cpu();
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

/// Whether the profiler `kind` records.
pub(crate) fn records(kind: &[u8]) -> bool {
    match kind {
        b"cpu" => cpu().every != 0,
        b"waits" => crate::watch::waits_on(),
        _ => crate::watch::heap_on(),
    }
}

/// Stop the profiler `kind`; what it recorded can still be read.
pub(crate) fn stop(kind: &[u8]) {
    match kind {
        b"cpu" => stop_cpu(),
        b"waits" => crate::watch::stop_waits(),
        _ => crate::watch::stop_memory(),
    }
}

fn stop_cpu() {
    let c = cpu();
    if c.every != 0 {
        c.ran = sys::now() - c.started;
        c.every = 0;
    }
}

/// Answer one request of a tool.
pub(crate) fn request(line: &[u8], out: &mut Text) {
    let mut words = line.split(|b| *b == b' ').filter(|w| !w.is_empty());
    match (words.next().unwrap_or(b""), words.next().unwrap_or(b"")) {
        // Whether the program can record itself.
        (b"can", _) => out.push(b"ok\n"),
        (b"stats", _) => crate::fs::stats_text(&mut |b| out.push(b)),
        (b"program", _) => {
            let mut path = [0; 4096];
            let n = sys::exe_path(&mut path);
            out.push(&path[..n]);
        }
        (b"stacks", _) => stacks(out),
        (b"tasks", _) => tasks(out),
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
            (c.samples, c.lost, c.ran) = (0, 0, 0);
            c.started = sys::now();
            c.every = 1_000_000_000 / hz;
            c.next = c.started;
            out.push(b"ok\n");
        }
        (b"cpu", b"stop") => {
            stop_cpu();
            collect();
            out.push(b"ok\n");
        }
        (b"cpu", b"read") => recording(out),
        (b"flight", _) => crate::flight::read(out),
        (what @ (b"waits" | b"memory"), action) => {
            let numbers = [words.next().and_then(number), words.next().and_then(number)];
            crate::watch::request(what == b"memory", action, numbers, out)
        }
        _ => out.push(b"?"),
    }
}

fn number(word: &[u8]) -> Option<u64> {
    word.iter()
        .try_fold(0u64, |n, b| b.is_ascii_digit().then(|| n.saturating_mul(10).saturating_add(u64::from(b - b'0'))))
}

/// The recording: a line `cpu NANOS SAMPLES LOST`, then one for each stack:
/// its count, and its frames, innermost first, after a tab each:
/// `function` or `function file:line`.
fn recording(out: &mut Text) {
    let c = cpu();
    out.push(b"cpu ");
    out.int(if c.every != 0 { sys::now() - c.started } else { c.ran });
    out.push(b" ");
    out.int(c.samples);
    out.push(b" ");
    out.int(c.lost);
    out.push(b"\n");
    c.stacks.each(|_, stack, count, _| {
        out.int(count as u64);
        frames_from(stack, out);
        out.push(b"\n");
    });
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
pub(crate) fn frames(pc: usize, out: &mut Text) -> bool {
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

/// `tasks MORE`, how many fibers were left out, then a line for each live
/// fiber: its number, that of the fiber that started it, `task` when a call
/// of that one waits for its end or `scope` when it may outlive the call,
/// how many nanoseconds ago it was last ready to run, and its state.
fn tasks(out: &mut Text) {
    let mut lines = Text::new();
    let more = fiber::each_task(&mut |t| {
        lines.int(t.id);
        lines.push(b" ");
        lines.int(t.started_by);
        lines.push(if t.owned { b" task " } else { b" scope " });
        lines.int(t.since);
        lines.push(b" ");
        lines.push(t.state);
        lines.push(b"\n");
    });
    out.push(b"tasks ");
    out.int(more as u64);
    out.push(b"\n");
    out.push(lines.bytes());
}

/// How long the stacks of running fibers are waited for at most, in
/// nanoseconds: a carrier answers its signal once the system runs it, which
/// a busy machine may do hundreds of milliseconds later.
const PATIENCE: u64 = 5_000_000_000;
/// How long a carrier stands still at most, in nanoseconds. On Linux only the
/// thread that asked can wait for one of them, and it does not. On macOS
/// `fork` waits for the C library's locks, which one of them may hold.
const STANDS: u64 = if cfg!(target_os = "macos") { 1_000_000_000 } else { 60_000_000_000 };
/// How long the carriers are waited for in one attempt, those that came
/// standing still meanwhile, and the number of attempts. A carrier answers
/// its signal once the system runs it, which a busy machine may do hundreds
/// of milliseconds later.
const GATHER: u64 = 100_000_000;
const ATTEMPTS: u64 = 20;

/// Called by the handler, on the carrier: stand still when [`still`] asks.
#[cfg(not(windows))]
pub(crate) fn stand() {
    let mut now = STILL.load(Ordering::Acquire);
    let attempt = now >> 32;
    loop {
        if now == 0 || now >> 32 != attempt {
            return;
        }
        match STILL.compare_exchange_weak(now, now + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(other) => now = other,
        }
    }
    let until = sys::now() + STANDS;
    while STILL.load(Ordering::Acquire) >> 32 == attempt {
        if sys::now() > until {
            WENT_ON.store(true, Ordering::SeqCst);
            return;
        }
        sys::pause(20_000);
    }
}

/// Whether a carrier went on since the last [`still`] began.
pub(crate) fn went_on() -> bool {
    WENT_ON.load(Ordering::SeqCst)
}

/// How long an end of the collections of cycles is waited for.
const COLLECTIONS: u64 = 3_000_000_000;

/// Call `f` while the carriers stand still, none of them collecting cycles
/// if that can be, with where each of them is in `places` and since when they
/// stand. `f` takes no lock and uses no memory but its own: a carrier may
/// hold what they need.
#[cfg(windows)]
pub(crate) fn still<R>(places: &mut [Place], f: impl FnOnce(&[Place], u64) -> R) -> R {
    use crate::stacks_windows::{Look, Stopped};
    let mut carriers = [core::ptr::null(); 256];
    let count = fiber::carrier_list(&mut carriers);
    let since = sys::now();
    let collects = || crate::cycles::at_work() && sys::now() - since < COLLECTIONS;
    loop {
        while collects() {
            sys::pause(200_000);
        }
        // Dropped after the threads that stand. Without it the program ends,
        // and this thread with it.
        let Some(look) = Look::begin() else {
            sys::pause(1_000_000);
            continue;
        };
        let mut stopped = [const { None }; 256];
        let at = sys::now();
        let mut n = 0;
        for (to, w) in stopped.iter_mut().zip(&carriers[..count]) {
            // SAFETY: workers live as long as the program.
            let w = unsafe { &**w };
            if let Some((thread, r)) = Stopped::thread(&look, fiber::thread_of(w)) {
                *to = Some(thread);
                if n < places.len() {
                    places[n] = fiber::stopped_place(w, r);
                    n += 1;
                }
            }
        }
        if collects() {
            continue;
        }
        return f(&places[..n], at);
    }
}

/// Call `f` while the carriers stand still, none of them collecting cycles
/// if that can be, with where each of them is in
/// `places`: its fiber's stack and registers, and since when they stand. The last attempt goes on
/// without those that did not answer. `f` takes no lock and uses no memory of
/// the C library: a carrier may hold what they need.
#[cfg(not(windows))]
pub(crate) fn still<R>(places: &mut [Place], f: impl FnOnce(&[Place], u64) -> R) -> R {
    let mut carriers = [core::ptr::null(); 256];
    let count = if sys::handle_profile(fiber::on_profile) { fiber::carrier_list(&mut carriers) } else { 0 };
    let carriers = &carriers[..count];
    WENT_ON.store(false, Ordering::SeqCst);
    let (mut attempt, mut tries) = (0u64, 0);
    let since = sys::now();
    let mut stopped;
    let collects = || crate::cycles::at_work() && sys::now() - since < COLLECTIONS;
    let n = loop {
        while collects() {
            sys::pause(200_000);
        }
        attempt += 1;
        // SAFETY: workers live as long as the program.
        let each = || carriers.iter().map(|w| unsafe { &**w });
        for w in each() {
            w.look().read_place();
        }
        stopped = sys::now();
        STILL.store(attempt << 32, Ordering::SeqCst);
        let asked = each().filter(|w| fiber::interrupt(w)).count() as u64;
        let until = sys::now() + GATHER;
        let stand = || STILL.load(Ordering::Acquire) & 0xffff_ffff;
        while stand() < asked && sys::now() < until {
            sys::pause(20_000);
        }
        let late = stand() < asked;
        tries += u64::from(late);
        if (!late || tries == ATTEMPTS) && !collects() {
            let mut n = 0;
            for w in each() {
                if let Some(at) = w.look().read_place()
                    && n < places.len()
                {
                    places[n] = at;
                    n += 1;
                }
            }
            break n;
        }
        STILL.store(0, Ordering::SeqCst);
        // Those that come late find no attempt, and go on.
        sys::pause(if late { 5_000_000 } else { 200_000 });
    };
    let r = f(&places[..n], stopped);
    STILL.store(0, Ordering::SeqCst);
    r
}

/// The stack of every fiber, as a failure prints one.
pub(crate) fn stacks(out: &mut Text) {
    let mut write = |id: usize, state: &[u8], stack: &[usize]| {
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
    };
    if sys::handle_profile(fiber::on_profile) {
        // A look taken before, by the flight recorder, is in the way. The
        // profiler, when it runs, loses the samples read here.
        fiber::each_sample(|s| {
            s.read(&mut [0; DEPTH]);
        });
        let mut left = fiber::interrupt_carriers(true);
        let until = sys::now() + PATIENCE;
        while left > 0 && sys::now() < until {
            sys::pause(100_000);
            fiber::each_sample(|s| {
                let mut stack = [0; DEPTH];
                if let Some((n, id)) = s.read_with_fiber(&mut stack) {
                    left = left.saturating_sub(1);
                    write(id, b"running", &stack[..n]);
                }
            });
        }
    }
    let more = fiber::each_parked(&mut |id, state, stack, _| write(id, state, stack));
    if more > 0 {
        out.push(b"... ");
        out.int(more as u64);
        out.push(b" more fibers\n");
    }
}
