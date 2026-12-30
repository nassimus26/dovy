// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The flight recorder (chapter 20.9): the last stretch of the program's
//! life, kept in memory in every build. The diagnostics thread
//! ([`crate::diag`]) looks at the running fibers' stacks twenty times a
//! second, less and less often down to once a second while the program only
//! waits, and at the counters once a second, waits of a millisecond or more
//! are noted by the fibers that waited, one allocation for each 512 KiB or
//! more with what it stands for, and runs of the cycle collector as
//! they end. What is oldest gives way to what is new. The record is read by
//! `dovy profile dump`, and written to a file when a program that ran for a
//! while ends with a failure or a crash.
//!
//! `[profile] flight-recorder` in `dovy.toml` turns it off or says how often
//! it looks and how much it keeps. `DOVY_FLIGHT_RECORDER=off` turns it off
//! for one run, as `DOVY_DIAGNOSTICS=off` does, and `on` turns it back on.

use crate::diag::{DEPTH, Text};
use crate::{fiber, sys};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// Nanoseconds between two looks at the stacks, unless `rate` says another
/// number of looks a second.
static EVERY: AtomicU64 = AtomicU64::new(50_000_000);
/// The longest time between two looks.
const SECOND_LONG: u64 = 1_000_000_000;
/// The shortest wait noted.
pub(crate) const WAIT: u64 = 1_000_000;
/// The most waits noted in a second: past it they are only counted, so that
/// a program of a hundred thousand waiting fibers pays no more.
const WAITS_A_SECOND: u64 = 1000;
/// A program that ran for less leaves no file when it fails: its trace
/// says enough.
const WORTH: u64 = 10_000_000_000;

/// The words of the ring, 2 MiB unless `size` says another power of two.
const ROOM: usize = 1 << 18;

/// What an event is; the kinds of waits follow those of `watch`.
pub(crate) const CPU: usize = 0;
pub(crate) const FIRST_WAIT: usize = 1;
const CYCLES: usize = 6;
const FIGURES: usize = 7;
const MEMORY: usize = 8;
const KINDS: [&[u8]; 9] =
    [b"cpu", b"lock", b"channel", b"condition", b"task", b"foreign", b"cycles", b"figures", b"memory"];

static ON: AtomicBool = AtomicBool::new(false);
/// Guards the ring; held for a few hundred instructions.
static BUSY: AtomicBool = AtomicBool::new(false);
static mut RING: Ring = Ring { words: core::ptr::null_mut(), room: ROOM, first: 0, end: 0 };
static STARTED: AtomicU64 = AtomicU64::new(0);
/// The second of the last wait, and how many waits it had.
static SECOND: AtomicU64 = AtomicU64::new(0);
static WAITS: AtomicU64 = AtomicU64::new(0);

/// Events one after the other: a word with the length and the kind, the
/// time, a value, then the words of a stack or more figures. `first` and
/// `end` count words since the start and are taken modulo `room`.
struct Ring {
    words: *mut u64,
    room: usize,
    first: usize,
    end: usize,
}

const HEAD: usize = 3;

impl Ring {
    fn word(&self, at: usize) -> u64 {
        // SAFETY: `words` holds `room` words.
        unsafe { *self.words.add(at & (self.room - 1)) }
    }

    fn set(&mut self, at: usize, v: u64) {
        // SAFETY: as above.
        unsafe { *self.words.add(at & (self.room - 1)) = v };
    }

    fn add(&mut self, kind: usize, value: u64, rest: &[usize]) {
        if self.words.is_null() {
            self.words = sys::alloc(self.room * 8).cast();
            if self.words.is_null() {
                ON.store(false, Ordering::Relaxed);
                return;
            }
        }
        let len = HEAD + rest.len();
        while self.end + len - self.first > self.room {
            self.first += (self.word(self.first) >> 8) as usize;
        }
        self.set(self.end, (len as u64) << 8 | kind as u64);
        self.set(self.end + 1, sys::now());
        self.set(self.end + 2, value);
        for (i, v) in rest.iter().enumerate() {
            self.set(self.end + HEAD + i, *v as u64);
        }
        self.end += len;
    }
}

/// Start with the program, unless the environment or `dovy.toml` says not to.
pub(crate) fn init() {
    // As `dovy_codegen::recorder` packs them.
    let settings = crate::trace::recorder();
    let (off, rate, size) = (settings & 1 != 0, settings >> 1 & 127, settings >> 8 & 7);
    let wanted = match sys::env_value(b"DOVY_FLIGHT_RECORDER\0") {
        Some(b"off") => false,
        Some(b"on") => true,
        _ => !off,
    };
    if wanted {
        if rate != 0 {
            EVERY.store(SECOND_LONG / rate as u64, Ordering::Relaxed);
        }
        if size != 0 {
            // SAFETY: nothing else uses the ring yet.
            unsafe { (*(&raw mut RING)).room = 1 << (16 + size) };
        }
        STARTED.store(sys::now(), Ordering::Relaxed);
        ON.store(true, Ordering::Relaxed);
        crate::watch::least();
    }
}

#[inline]
pub(crate) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Note an event with its stack.
pub(crate) fn note(kind: usize, value: u64, stack: &[usize]) {
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe { (*(&raw mut RING)).add(kind, value, stack) };
    BUSY.store(false, Ordering::Release);
}

/// Whether one more wait may be noted this second.
pub(crate) fn room_for_wait() -> bool {
    let second = sys::now() / 1_000_000_000;
    if SECOND.load(Ordering::Relaxed) != second && SECOND.swap(second, Ordering::Relaxed) != second {
        WAITS.store(0, Ordering::Relaxed);
    }
    // Only read once the room is taken, and the rest counted by each carrier
    // for itself: fibers that all wait would otherwise pass one cache line
    // from carrier to carrier at every wait.
    if WAITS.load(Ordering::Relaxed) < WAITS_A_SECOND && WAITS.fetch_add(1, Ordering::Relaxed) < WAITS_A_SECOND {
        return true;
    }
    crate::counters::count(crate::counters::C::WaitsNotNoted);
    false
}

/// A run of the cycle collector ended.
pub(crate) fn cycle_run(freed: u64, nanos: u64) {
    if on() {
        note(CYCLES, nanos, &[freed as usize]);
    }
}

/// One allocation is noted for each this many bytes, at the most one at each
/// look.
const MEMORY_EVERY: u64 = 512 * 1024;
/// The allocations until the one to note; 0 when none is waited for.
static PICK: AtomicUsize = AtomicUsize::new(0);
/// The bytes it stands for.
static PICK_BYTES: AtomicU64 = AtomicU64::new(0);

/// Whether the next allocations are watched for the one to note.
#[inline]
pub(crate) fn picking() -> bool {
    PICK.load(Ordering::Relaxed) != 0
}

/// The running fiber allocated while [`picking`]: note its stack when this is
/// the allocation waited for, and let compiled code use its pool again.
#[cold]
pub(crate) fn pick() {
    let last = PICK.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
    if last != Ok(1) {
        return;
    }
    fiber::tell_mode();
    if on() {
        let mut stack = [0; DEPTH];
        let n = fiber::own_frames(&mut stack, 0);
        note(MEMORY, PICK_BYTES.load(Ordering::Relaxed), &stack[..n]);
    }
}

/// Ask for the stack of an allocation when enough was allocated since the
/// last one. Compiled code allocates without a call, so it is only told to
/// come through the runtime until then; which allocation it is changes, so
/// that a loop does not always show the same one.
fn ask_for_allocation(c: &mut Clock) {
    let bytes = crate::pool::totals().bytes();
    let more = bytes.wrapping_sub(c.bytes);
    if more < MEMORY_EVERY || picking() {
        return;
    }
    c.bytes = bytes;
    PICK_BYTES.store(more, Ordering::Relaxed);
    c.turn = c.turn.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(0x1234_5678_9abc_def1);
    PICK.store(1 + (c.turn >> 58) as usize, Ordering::Relaxed);
    fiber::tell_mode();
}

/// When the diagnostics thread last looked, and is to look again.
struct Clock {
    next: u64,
    /// The bytes allocated when an allocation was last asked for.
    bytes: u64,
    /// Which allocation is asked for next, at random.
    turn: u64,
    figures: u64,
    /// The looks in a row that found every carrier idle.
    idle: u32,
}

static mut CLOCK: Clock = Clock { next: 0, bytes: 0, turn: 0, figures: 0, idle: 0 };

/// When the diagnostics thread is to call [`tick`] next.
pub(crate) fn due() -> Option<u64> {
    // SAFETY: only the diagnostics thread uses `CLOCK`.
    on().then(|| unsafe { (*(&raw const CLOCK)).next })
}

/// Look at what runs; `stacks` when the CPU profiler does not itself.
pub(crate) fn tick(now: u64, stacks: bool) {
    // SAFETY: as in `due`.
    let c = unsafe { &mut *(&raw mut CLOCK) };
    if !on() || now < c.next {
        return;
    }
    let mut busy = 0;
    if stacks && sys::handle_profile(fiber::on_profile) {
        fiber::each_sample(|s| {
            let mut stack = [0; DEPTH];
            if let Some(n) = s.read(&mut stack) {
                note(CPU, 0, &stack[..n]);
            }
        });
        // Not a carrier in C: a library may not expect the signal.
        busy = fiber::interrupt_carriers(false);
    }
    ask_for_allocation(c);
    c.idle = if busy > 0 { 0 } else { c.idle.saturating_add(1) };
    // A program that waits is soon left alone: each look that finds it
    // idle, after the first two, doubles the time to the next, up to a
    // second.
    c.next = now + (EVERY.load(Ordering::Relaxed) << c.idle.saturating_sub(2).min(7)).min(SECOND_LONG);
    if now >= c.figures && c.idle < 60 {
        c.figures = now + 1_000_000_000;
        let mem = crate::pool::totals();
        let t = crate::counters::totals();
        use crate::counters::C;
        let fibers = t[C::FibersStarted as usize].saturating_sub(t[C::FibersFinished as usize]);
        let ready = fiber::scheduler_now().ready as usize;
        note(FIGURES, mem.bytes().wrapping_sub(mem.freed_bytes()), &[fibers as usize, ready, mem.bytes() as usize]);
    }
}

/// `flight NANOS DROPPED EVERY`, how long the program ran, how many waits
/// were only counted and the nanoseconds between two looks, then a line for
/// each event, oldest first: its kind, how many nanoseconds ago it ended,
/// its value, and its frames after tabs, or its figures after spaces.
pub(crate) fn read(out: &mut Text) {
    if since(0, out) {
        // The waits for a lock that go on, as if they ended now. Not in a
        // file written at a crash: finding them allocates.
        crate::watch::unfinished(0, WAIT, &mut |stack, nanos| {
            out.push(KINDS[FIRST_WAIT + stack[0]]);
            out.push(b" 0 ");
            out.int(nanos);
            crate::sampler::frames_of(&stack[1..], out);
            out.push(b"\n");
        });
    } else {
        out.push(b"!the flight recorder is off (DOVY_FLIGHT_RECORDER, or flight-recorder in dovy.toml)\n");
    }
}

/// The record of what ended more than `after` nanoseconds after the start,
/// as [`read`] writes it; false when the recorder is off. The events are
/// copied under the lock and named after it, so that a program that exports
/// its profile all the time does not hold up the fibers that note.
pub(crate) fn since(after: u64, out: &mut Text) -> bool {
    if !on() {
        return false;
    }
    let after = STARTED.load(Ordering::Relaxed).saturating_add(after);
    fiber::short_lock(&BUSY);
    let now = sys::now();
    // SAFETY: `BUSY` is held.
    let ring = unsafe { &*(&raw const RING) };
    let mut first = ring.first;
    while first < ring.end && ring.word(first + 1) <= after {
        first += (ring.word(first) >> 8) as usize;
    }
    let len = ring.end - first;
    let room = len.next_power_of_two();
    let words: *mut u64 = if len == 0 { core::ptr::null_mut() } else { sys::alloc(room * 8).cast() };
    let mut copy = Ring { words, room, first, end: first };
    if !words.is_null() {
        for at in first..ring.end {
            copy.set(at, ring.word(at));
        }
        copy.end = ring.end;
    }
    BUSY.store(false, Ordering::Release);
    write_ring(&copy, now, out);
    if !words.is_null() {
        // SAFETY: from `sys::alloc`, and no longer used.
        unsafe { sys::dealloc(words.cast()) };
    }
    true
}

fn write(out: &mut Text) {
    // SAFETY: the program crashed or fails: nothing else is written.
    write_ring(unsafe { &*(&raw const RING) }, sys::now(), out);
}

fn write_ring(ring: &Ring, now: u64, out: &mut Text) {
    out.push(b"flight ");
    out.int(now - STARTED.load(Ordering::Relaxed));
    out.push(b" ");
    out.int(crate::counters::total(crate::counters::C::WaitsNotNoted));
    out.push(b" ");
    out.int(EVERY.load(Ordering::Relaxed));
    out.push(b"\n");
    let mut at = ring.first;
    while at < ring.end {
        let head = ring.word(at);
        let (len, kind) = ((head >> 8) as usize, (head & 0xff) as usize);
        if len < HEAD || len > HEAD + DEPTH || kind >= KINDS.len() {
            return;
        }
        out.push(KINDS[kind]);
        out.push(b" ");
        out.int(now.saturating_sub(ring.word(at + 1)));
        out.push(b" ");
        out.int(ring.word(at + 2));
        let mut rest = [0usize; DEPTH];
        for (i, r) in rest[..len - HEAD].iter_mut().enumerate() {
            *r = ring.word(at + HEAD + i) as usize;
        }
        let rest = &rest[..len - HEAD];
        match kind {
            CYCLES | FIGURES => {
                for v in rest {
                    out.push(b" ");
                    out.int(*v as u64);
                }
            }
            CPU => crate::sampler::frames_from(rest, out),
            _ => crate::sampler::frames_of(rest, out),
        }
        out.push(b"\n");
        at += len;
    }
}

/// The program ends with a failure or a crash: write the record beside the
/// diagnostics socket and say where. In a signal handler too: it allocates
/// nothing, and waits only a moment for the ring's lock.
pub(crate) fn ended() {
    // Once: a failure while it is written ends here.
    if !ON.swap(false, Ordering::SeqCst) || sys::now() - STARTED.load(Ordering::Relaxed) < WORTH {
        return;
    }
    for _ in 0..100_000 {
        if !BUSY.swap(true, Ordering::Acquire) {
            break;
        }
        core::hint::spin_loop();
    }
    crate::diag::file(b".dovyrec", write);
}
