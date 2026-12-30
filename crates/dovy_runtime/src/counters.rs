// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The runtime's counters (chapter 20.10), always on, in every build.
//!
//! Each carrier counts in its own worker (`Worker::counters`, and the
//! block counts of its pool, `pool::Pool::allocs`): only that thread writes
//! them, with a load and a store and no locked instruction, so counting
//! costs no lock and no shared cache line. A thread that is no carrier
//! counts in `SHARED`, atomically. Reading adds every carrier's counts to
//! the shared ones; `runtime.stats()` reads them as text through `__fs`
//! (`snapshot`), with the gauges the scheduler and the system give at that
//! moment.

use core::sync::atomic::{AtomicU64, Ordering};

/// What a carrier counts.
#[derive(Clone, Copy)]
pub enum C {
    FibersStarted,
    FibersFinished,
    Switches,
    Steals,
    Preemptions,
    /// Blocking calls run on the I/O threads, and the time their fibers
    /// waited for them.
    BlockingCalls,
    BlockingNanos,
    /// Waits for the lock of a `shared` object, and their time.
    LockWaits,
    LockWaitNanos,
    /// Waits on a condition of a `shared` object: channels, `sync`
    /// collections, `await`.
    ConditionWaits,
    BytesRead,
    BytesWritten,
    /// Fibers waiting for a socket or file that the reactor woke.
    ReactorWakeups,
    /// Calls of foreign code from Dovy code, and the ticks they took
    /// ([`crate::sys::ticks`]); a call inside another one is part of it.
    ForeignCalls,
    ForeignTicks,
    /// Turns of an `Atomic`'s loop that another fiber's change undid.
    AtomicRetries,
    /// Bytes of large blocks whose memory went back to the system.
    ReturnedBytes,
    /// Waits by kind, with their ticks: on a channel, on another
    /// `waitUntil` condition, and for a task to end.
    ChannelWaits,
    ChannelTicks,
    OtherWaits,
    OtherTicks,
    TaskWaits,
    TaskTicks,
    CycleRuns,
    CycleExamined,
    CycleFreed,
    CycleNanos,
    /// Blocks from `malloc`, past the largest size class, and their bytes:
    /// read by `pool::totals`, not printed under their own names.
    LargeAllocs,
    LargeAllocBytes,
    LargeFrees,
    LargeFreeBytes,
}

pub const N: usize = C::LargeFreeBytes as usize + 1;

/// The names of the counters printed as they are, the first ones.
const NAMES: [&str; C::CycleNanos as usize + 1] = [
    "fibers.started",
    "fibers.finished",
    "scheduler.switches",
    "scheduler.steals",
    "scheduler.preemptions",
    "scheduler.blockingCalls",
    "scheduler.blockingNanos",
    "locks.waits",
    "locks.waitNanos",
    "locks.conditionWaits",
    "io.bytesRead",
    "io.bytesWritten",
    "io.reactorWakeups",
    "foreign.calls",
    "foreign.nanos",
    "locks.atomicRetries",
    "memory.returnedBytes",
    "locks.channelWaits",
    "locks.channelNanos",
    "locks.otherWaits",
    "locks.otherNanos",
    "locks.taskWaits",
    "locks.taskNanos",
    "cycles.runs",
    "cycles.examined",
    "cycles.freed",
    "cycles.nanos",
];

/// The counts of threads that are no carrier.
static SHARED: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
/// The longest run of the cycle collector, in nanoseconds.
static CYCLE_LONGEST: AtomicU64 = AtomicU64::new(0);
/// When the program started, on the wall clock, in nanoseconds.
static START_WALL: AtomicU64 = AtomicU64::new(0);
/// The monotonic clock and the processor's when the program started: the
/// two now give the length of a tick.
static START_NOW: AtomicU64 = AtomicU64::new(0);
static START_TICKS: AtomicU64 = AtomicU64::new(0);

/// A worker's counters, all zero.
pub const fn new() -> [AtomicU64; N] {
    [const { AtomicU64::new(0) }; N]
}

/// Note when the program started.
pub fn init() {
    START_WALL.store(crate::sys::wall_now().max(0) as u64, Ordering::Relaxed);
    START_NOW.store(crate::sys::now(), Ordering::Relaxed);
    START_TICKS.store(crate::sys::ticks(), Ordering::Relaxed);
}

/// The nanoseconds of `ticks`, at the pace the processor's clock has kept
/// since the program started.
pub fn nanos_of(ticks: u64) -> u64 {
    let nanos = crate::sys::now().saturating_sub(START_NOW.load(Ordering::Relaxed));
    let passed = crate::sys::ticks().saturating_sub(START_TICKS.load(Ordering::Relaxed));
    if passed == 0 { 0 } else { (u128::from(ticks) * u128::from(nanos) / u128::from(passed)) as u64 }
}

/// Count `c` and, in the counter after it, the ticks since `since`.
pub fn waited(c: C, ticks: C, since: u64) {
    count(c);
    let passed = crate::sys::ticks().saturating_sub(since);
    add(ticks, passed);
    if crate::watch::wanted(passed) {
        use crate::watch::Kind;
        let kind = match c {
            C::ChannelWaits => Kind::Channel,
            C::TaskWaits => Kind::Task,
            C::ForeignCalls => Kind::Foreign,
            _ => Kind::Condition,
        };
        crate::watch::waited(kind, nanos_of(passed));
    }
}

/// Add `n` to `c` for this thread.
#[inline]
pub fn add(c: C, n: u64) {
    let own = crate::fiber::counters();
    if own.is_null() {
        SHARED[c as usize].fetch_add(n, Ordering::Relaxed);
    } else {
        // SAFETY: this thread's worker, whose counters only it writes.
        let v = unsafe { &(*own)[c as usize] };
        v.store(v.load(Ordering::Relaxed).wrapping_add(n), Ordering::Relaxed);
    }
}

/// Add one to `c` for this thread.
#[inline]
pub fn count(c: C) {
    add(c, 1);
}

/// A run of the cycle collector that took `nanos`.
pub fn cycle_run(examined: u64, freed: u64, nanos: u64) {
    count(C::CycleRuns);
    add(C::CycleExamined, examined);
    add(C::CycleFreed, freed);
    add(C::CycleNanos, nanos);
    CYCLE_LONGEST.fetch_max(nanos, Ordering::Relaxed);
    crate::flight::cycle_run(freed, nanos);
}

/// Every counter, summed over the carriers.
pub(crate) fn totals() -> [u64; N] {
    let mut out = [0u64; N];
    for (o, s) in out.iter_mut().zip(SHARED.iter()) {
        *o = s.load(Ordering::Relaxed);
    }
    crate::fiber::each_counters(|c| {
        for (o, v) in out.iter_mut().zip(c.iter()) {
            *o = o.wrapping_add(v.load(Ordering::Relaxed));
        }
    });
    out
}

/// What `perf.measure` reads (19.14), in this order: blocks and bytes
/// allocated, blocks and bytes freed, lock waits and their nanoseconds,
/// condition waits, cycle-collector runs and nanoseconds, fibers started
/// and finished. With `collect`, after a run of the cycle collector, so
/// that the garbage cycles count as freed. With `own`, the blocks and bytes
/// are those of the running fiber and of the fibers it starts from the
/// first time it asks on (see `tally`), and not the program's.
pub fn costs(collect: bool, own: bool) -> [u64; 11] {
    if collect {
        crate::cycles::collect_if_linked();
    }
    let mem = crate::pool::totals();
    let t = totals();
    let program = || [mem.blocks(), mem.bytes(), mem.freed(), mem.freed_bytes()];
    let [blocks, bytes, freed, freed_bytes] =
        if own { crate::fiber::tallied().unwrap_or_else(program) } else { program() };
    [
        blocks,
        bytes,
        freed,
        freed_bytes,
        t[C::LockWaits as usize],
        t[C::LockWaitNanos as usize],
        t[C::ConditionWaits as usize],
        t[C::CycleRuns as usize],
        t[C::CycleNanos as usize],
        t[C::FibersStarted as usize],
        t[C::FibersFinished as usize],
    ]
}

/// Every counter and gauge as `name value` lines, for `runtime.stats()`:
/// the names are those of the fields of `std/runtime`'s `RuntimeStats`.
pub fn snapshot(out: &mut impl FnMut(&[u8], i64)) {
    let mem = crate::pool::totals();
    out(b"memory.allocatedBlocks", mem.blocks() as i64);
    out(b"memory.allocatedBytes", mem.bytes() as i64);
    out(b"memory.freedBlocks", mem.freed() as i64);
    out(b"memory.freedBytes", mem.freed_bytes() as i64);
    out(b"memory.chunkBytes", crate::pool::chunk_bytes() as i64);
    for c in 0..crate::pool::CLASS_COUNT {
        if mem.allocs[c] == 0 {
            continue;
        }
        // `class SIZE ALLOCATED FREED`, the blocks from `malloc` as size 0.
        out(b"class", crate::pool::Totals::class_bytes(c) as i64);
        out(b" ", mem.allocs[c] as i64);
        out(b" ", mem.frees[c] as i64);
    }
    let t = totals();
    const TICKS: [usize; 4] =
        [C::ForeignTicks as usize, C::ChannelTicks as usize, C::OtherTicks as usize, C::TaskTicks as usize];
    for (i, (name, v)) in NAMES.iter().zip(t.iter()).enumerate() {
        out(name.as_bytes(), if TICKS.contains(&i) { nanos_of(*v) } else { *v } as i64);
    }
    out(b"cycles.longestNanos", CYCLE_LONGEST.load(Ordering::Relaxed) as i64);
    let s = crate::fiber::scheduler_now();
    out(b"scheduler.carriers", s.carriers as i64);
    out(b"scheduler.ready", s.ready as i64);
    out(b"scheduler.sleeping", s.sleeping as i64);
    out(b"scheduler.ioThreads", s.io_threads as i64);
    out(b"scheduler.blockingNow", s.blocking as i64);
    out(b"scheduler.fdWaiting", s.fd_waiting as i64);
    out(b"scheduler.stackBytes", s.stack_bytes as i64);
    for q in s.queues.iter().take(s.carriers.min(s.queues.len())) {
        out(b"queue", *q as i64);
    }
    let p = crate::sys::process_stats();
    out(b"process.userNanos", p.user_nanos);
    out(b"process.systemNanos", p.system_nanos);
    out(b"process.residentBytes", p.resident_bytes);
    out(b"process.virtualBytes", p.virtual_bytes);
    out(b"process.peakResidentBytes", p.peak_resident_bytes);
    out(b"process.openFiles", p.open_files);
    out(b"process.threads", p.threads);
    out(b"process.minorFaults", p.minor_faults);
    out(b"process.majorFaults", p.major_faults);
    out(b"process.voluntarySwitches", p.voluntary_switches);
    out(b"process.involuntarySwitches", p.involuntary_switches);
    out(b"process.startWallNanos", START_WALL.load(Ordering::Relaxed) as i64);
}
