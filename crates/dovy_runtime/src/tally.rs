// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What one fiber allocates and frees, with the fibers it starts meanwhile
//! (chapter 19.14): `perf.assertNoAllocation` counts its own block, and not
//! the tests that run beside it.
//!
//! The allocator counts by carrier, on its fast path, in generated code. A
//! fiber with a tally has what its carrier counted while it ran added to it
//! when it leaves the carrier, when it ends and when the tally is read;
//! other fibers cost a switch one test.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Blocks and bytes allocated, blocks and bytes freed.
pub(crate) type Counts = [u64; 4];

struct Tally {
    /// The fibers that count in it; 0 for one that is free.
    fibers: AtomicU32,
    counts: [AtomicU64; 4],
}

/// The most tallies at once: a fiber that finds none is given the counts
/// of the whole program.
const ROOM: usize = 1024;

static TALLIES: [Tally; ROOM] =
    [const { Tally { fibers: AtomicU32::new(0), counts: [const { AtomicU64::new(0) }; 4] } }; ROOM];

/// A free tally for one fiber, at zero, as its place plus 1; 0 when all are
/// in use.
pub(crate) fn take() -> u32 {
    for (i, t) in TALLIES.iter().enumerate() {
        if t.fibers.load(Ordering::Relaxed) == 0
            && t.fibers.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok()
        {
            for c in &t.counts {
                c.store(0, Ordering::Relaxed);
            }
            return i as u32 + 1;
        }
    }
    0
}

fn at(tally: u32) -> Option<&'static Tally> {
    TALLIES.get((tally as usize).wrapping_sub(1))
}

/// One more fiber counts in `tally`, which a fiber that counts in it
/// starts; gives it back.
pub(crate) fn share(tally: u32) -> u32 {
    if let Some(t) = at(tally) {
        t.fibers.fetch_add(1, Ordering::Relaxed);
    }
    tally
}

/// A fiber that counted in `tally` has ended.
pub(crate) fn leave(tally: u32) {
    if let Some(t) = at(tally) {
        t.fibers.fetch_sub(1, Ordering::Release);
    }
}

/// Add to `tally` what a carrier counted from `since` to `now`.
pub(crate) fn add(tally: u32, since: &Counts, now: &Counts) {
    if let Some(t) = at(tally) {
        for (c, (a, b)) in t.counts.iter().zip(since.iter().zip(now)) {
            c.fetch_add(b.wrapping_sub(*a), Ordering::Relaxed);
        }
    }
}

/// The counts of `tally`.
pub(crate) fn read(tally: u32) -> Option<Counts> {
    at(tally).map(|t| core::array::from_fn(|i| t.counts[i].load(Ordering::Relaxed)))
}
