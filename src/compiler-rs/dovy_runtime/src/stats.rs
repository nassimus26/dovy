// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Counters of the scheduler's slow paths, written to standard error when
//! the program ends if `DOVY_RUNTIME_STATS` is set. They show where a run
//! spends its time on a machine with no profiler at hand, such as a CI
//! runner: waits for the scheduler's lock, idle carriers, new stacks.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// What is counted; each has a count and, where it is a wait, nanoseconds.
#[derive(Clone, Copy)]
pub enum Stat {
    /// `LOCK` taken only after spinning failed: a wait in the system.
    LockWait,
    /// A carrier sleeping with nothing to run.
    Idle,
    /// A carrier looking for work before it sleeps.
    Spin,
    /// A switch from one fiber to another.
    Switch,
    /// Fibers taken from another carrier's queue.
    Steal,
    /// A simulation's clock moved to its next timer.
    SimJump,
    /// A fiber of a simulation waiting on its carrier for a lock held
    /// outside the simulation.
    Outside,
    /// A fiber stack mapped anew rather than reused.
    StackNew,
    /// An idle carrier running a simulation: it waits for the world
    /// outside it, in real time.
    IdleSim,
    /// An idle carrier woken by a timer due in under 2 ms, which a
    /// system's timer resolution may stretch.
    IdleShort,
    /// `LOCK` held: every hold, and the time.
    Held,
    /// `LOCK` held for more than 100 µs at a time.
    HeldLong,
    /// A carrier that went to sleep without spinning: enough others spun.
    SpinSkipped,
    /// A spin that found nothing to run in its whole budget, and its time.
    SpinMissed,
    /// A look at the sockets by a spinning carrier (a system call).
    SpinPoll,
}

const NAMES: [&str; 15] = [
    "lock waits",
    "idle",
    "spins",
    "switches",
    "steals",
    "sim clock jumps",
    "outside waits",
    "new stacks",
    "idle in a simulation",
    "idle under 2 ms",
    "lock holds",
    "lock holds over 100 us",
    "spins skipped",
    "spins that found nothing",
    "socket polls while spinning",
];

static COUNTS: [AtomicU64; 15] = [const { AtomicU64::new(0) }; 15];
static NANOS: [AtomicU64; 15] = [const { AtomicU64::new(0) }; 15];

pub fn init() {
    ON.store(crate::sys::env_set(b"DOVY_RUNTIME_STATS\0"), Ordering::Relaxed);
}

#[inline]
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The start of a wait, 0 when nothing is counted.
#[inline]
pub fn start() -> u64 {
    if on() { crate::sys::now() } else { 0 }
}

#[inline]
pub fn count(s: Stat) {
    if on() {
        COUNTS[s as usize].fetch_add(1, Ordering::Relaxed);
    }
}

/// Count a wait that began at `since` (from `start`).
#[inline]
pub fn waited(s: Stat, since: u64) {
    if on() {
        COUNTS[s as usize].fetch_add(1, Ordering::Relaxed);
        NANOS[s as usize].fetch_add(crate::sys::now().saturating_sub(since), Ordering::Relaxed);
    }
}

static HELD_SINCE: AtomicU64 = AtomicU64::new(0);
static HELD_MAX: AtomicU64 = AtomicU64::new(0);

/// Where `LOCK` is taken: lines of fiber.rs and how often, in a table of
/// open addressing (a line is never 0).
const SITES: usize = 128;
static SITE_LINE: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
static SITE_COUNT: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
/// Nanoseconds `LOCK` was held from each site, and the holds over 100 µs.
static SITE_HELD: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
static SITE_LONG: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
/// The slot of the site that holds `LOCK` now.
static HOLDER: AtomicU64 = AtomicU64::new(u64::MAX);

/// `LOCK` is being taken at `line`: its slot, for `acquired`.
#[inline]
pub fn taking(line: u32) -> usize {
    if !on() {
        return usize::MAX;
    }
    let line = line as u64;
    let mut i = (line as usize * 31) % SITES;
    for _ in 0..SITES {
        let at = SITE_LINE[i].load(Ordering::Relaxed);
        if at == line
            || (at == 0
                && SITE_LINE[i]
                    .compare_exchange(0, line, Ordering::Relaxed, Ordering::Relaxed)
                    .map_or_else(|v| v == line, |_| true))
        {
            SITE_COUNT[i].fetch_add(1, Ordering::Relaxed);
            return i;
        }
        i = (i + 1) % SITES;
    }
    usize::MAX
}

/// `LOCK` was just taken, at the site `taking` gave.
#[inline]
pub fn acquired(site: usize) {
    if on() {
        HELD_SINCE.store(crate::sys::now(), Ordering::Relaxed);
        HOLDER.store(site as u64, Ordering::Relaxed);
    }
}

/// `LOCK` is about to be let go.
#[inline]
pub fn releasing() {
    if on() {
        let since = HELD_SINCE.load(Ordering::Relaxed);
        let held = crate::sys::now().saturating_sub(since);
        waited_for(Stat::Held, held);
        if held > 100_000 {
            waited_for(Stat::HeldLong, held);
        }
        HELD_MAX.fetch_max(held, Ordering::Relaxed);
        let site = HOLDER.load(Ordering::Relaxed) as usize;
        if site < SITES {
            SITE_HELD[site].fetch_add(held, Ordering::Relaxed);
            if held > 100_000 {
                SITE_LONG[site].fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn waited_for(s: Stat, nanos: u64) {
    COUNTS[s as usize].fetch_add(1, Ordering::Relaxed);
    NANOS[s as usize].fetch_add(nanos, Ordering::Relaxed);
}

/// Write the counters, once.
pub fn report() {
    if !on() || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let mut line = [0u8; 128];
    for (i, name) in NAMES.iter().enumerate() {
        let mut n = 0;
        let mut put = |b: &[u8]| {
            for &c in b {
                if n < line.len() {
                    line[n] = c;
                    n += 1;
                }
            }
        };
        put(b"runtime: ");
        put(name.as_bytes());
        put(b" ");
        let (d, k) = decimal(COUNTS[i].load(Ordering::Relaxed));
        put(&d[..k]);
        let ns = NANOS[i].load(Ordering::Relaxed);
        if ns > 0 {
            put(b", ");
            let (d, k) = decimal(ns / 1_000_000);
            put(&d[..k]);
            put(b" ms");
        }
        put(b"\n");
        crate::sys::write_stderr(&line[..n]);
    }
    let (d, k) = decimal(HELD_MAX.load(Ordering::Relaxed) / 1000);
    crate::sys::write_stderr(b"runtime: longest lock hold ");
    crate::sys::write_stderr(&d[..k]);
    crate::sys::write_stderr(b" us\n");
    // The sites that take `LOCK` most.
    let mut shown = [usize::MAX; 16];
    for slot in 0..shown.len() {
        let mut best = usize::MAX;
        for i in 0..SITES {
            let c = SITE_COUNT[i].load(Ordering::Relaxed);
            if c == 0 || shown.contains(&i) {
                continue;
            }
            if best == usize::MAX || c > SITE_COUNT[best].load(Ordering::Relaxed) {
                best = i;
            }
        }
        if best == usize::MAX {
            break;
        }
        shown[slot] = best;
        let (d, k) = decimal(SITE_LINE[best].load(Ordering::Relaxed));
        crate::sys::write_stderr(b"runtime: lock taken at fiber.rs:");
        crate::sys::write_stderr(&d[..k]);
        let (d, k) = decimal(SITE_COUNT[best].load(Ordering::Relaxed));
        crate::sys::write_stderr(b" ");
        crate::sys::write_stderr(&d[..k]);
        crate::sys::write_stderr(b" times, held ");
        let (d, k) = decimal(SITE_HELD[best].load(Ordering::Relaxed) / 1_000_000);
        crate::sys::write_stderr(&d[..k]);
        crate::sys::write_stderr(b" ms, ");
        let (d, k) = decimal(SITE_LONG[best].load(Ordering::Relaxed));
        crate::sys::write_stderr(&d[..k]);
        crate::sys::write_stderr(b" times over 100 us\n");
    }
}

fn decimal(mut v: u64) -> ([u8; 20], usize) {
    let mut digits = [0u8; 20];
    let mut n = 0;
    loop {
        digits[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    digits[..n].reverse();
    (digits, n)
}
