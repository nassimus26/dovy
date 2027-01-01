// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `--timings`: how long each phase of a build took (chapter 21.3), so
//! that the next piece of incremental work goes where the time is.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);
static LOG: Mutex<Vec<(&'static str, Duration)>> = Mutex::new(Vec::new());

pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

/// Run `f` as part of `phase`; phases run more than once add up.
pub fn time<T>(phase: &'static str, f: impl FnOnce() -> T) -> T {
    if !ON.load(Ordering::Relaxed) {
        return f();
    }
    let start = Instant::now();
    let out = f();
    let took = start.elapsed();
    let mut log = LOG.lock().unwrap();
    match log.iter_mut().find(|(p, _)| *p == phase) {
        Some((_, d)) => *d += took,
        None => log.push((phase, took)),
    }
    out
}

/// The phases, in the order they first ran, and their total; empty when
/// timings are off.
pub fn report(name: &str) -> String {
    if !ON.load(Ordering::Relaxed) {
        return String::new();
    }
    let log = LOG.lock().unwrap();
    let total: Duration = log.iter().map(|(_, d)| *d).sum();
    let mut out = format!("Timings of `{name}`:\n");
    for (phase, d) in log.iter().chain([&("total", total)]) {
        let share = if total.is_zero() { 0.0 } else { d.as_secs_f64() / total.as_secs_f64() * 100.0 };
        out += &format!("  {phase:<8} {:>9.1} ms  {share:>5.1}%\n", d.as_secs_f64() * 1000.0);
    }
    out
}
