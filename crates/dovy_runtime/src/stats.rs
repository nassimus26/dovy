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
}

const NAMES: [&str; 10] = [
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
];

static COUNTS: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
static NANOS: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];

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
