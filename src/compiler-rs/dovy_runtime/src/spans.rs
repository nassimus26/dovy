// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The spans of the program (`trace.span`, `@Traced`) in its recordings
//! (chapter 20.9): each that ends is an event of the flight recorder, and
//! while the CPU profiler runs its time is added up by name and by where it
//! was opened.

use crate::diag::{DEPTH, Text};
use crate::sampler::Stacks;
use crate::{fiber, sys};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Whether the CPU profiler runs.
static RECORDED: AtomicBool = AtomicBool::new(false);
/// Guards what follows; held for a few hundred instructions.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The spans of the recording: each stack starts with the number of a name.
static mut SPANS: Stacks = Stacks::new();
/// Past so many names, which a program that puts a number in each would
/// make, the others are one.
const MOST: usize = 1000;
/// The names seen: a hash, and the text, which is kept for as long as the
/// program runs. The first `KNOWN` are written and never change, so they are
/// read without a lock, also when the program crashed.
static mut NAMES: [(u64, *const u8, usize); MOST] = [(0, core::ptr::null(), 0); MOST];
static KNOWN: AtomicUsize = AtomicUsize::new(0);
const LONGEST: usize = 120;

fn hash(name: &[u8]) -> u64 {
    name.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// The names that are known.
fn names() -> &'static [(u64, *const u8, usize)] {
    // SAFETY: the first `KNOWN` are written and never change.
    unsafe { core::slice::from_raw_parts((&raw const NAMES).cast(), KNOWN.load(Ordering::Acquire)) }
}

/// The number of `name`.
///
/// # Safety
/// `BUSY` is held.
unsafe fn number_of(name: &[u8]) -> usize {
    let h = hash(name);
    // SAFETY: a name that was kept.
    let same = |n: &(u64, *const u8, usize)| n.0 == h && unsafe { core::slice::from_raw_parts(n.1, n.2) } == name;
    let known = names();
    if let Some(at) = known.iter().position(same) {
        return at;
    }
    let at = known.len();
    if at >= MOST {
        return MOST;
    }
    let copy = sys::alloc(name.len().max(1));
    if copy.is_null() {
        return MOST;
    }
    // SAFETY: room for the name; the place `at` is read only once `KNOWN` is
    // past it, and `BUSY` keeps others from writing it.
    unsafe {
        core::ptr::copy_nonoverlapping(name.as_ptr(), copy, name.len());
        (&raw mut NAMES).cast::<(u64, *const u8, usize)>().add(at).write((h, copy, name.len()));
    }
    KNOWN.store(at + 1, Ordering::Release);
    at
}

/// The name of a number that [`number_of`] gave.
pub(crate) fn name(number: usize, out: &mut Text) {
    let Some((_, at, len)) = names().get(number).copied() else {
        out.push(b"(other spans)");
        return;
    };
    // SAFETY: a name that was kept.
    for b in unsafe { core::slice::from_raw_parts(at, len) } {
        // What parts a line of a recording.
        out.push(if matches!(b, b'\t' | b'\n') { b" " } else { core::slice::from_ref(b) });
    }
}

/// The running fiber ends a span called `name` after `nanos`.
pub(crate) fn ended(name: &[u8], nanos: u64) {
    let recorded = RECORDED.load(Ordering::Relaxed);
    let noted = crate::flight::on() && crate::flight::room_for_wait();
    if !recorded && !noted {
        return;
    }
    crate::diag::start();
    let mut stack = [0; DEPTH];
    let n = fiber::own_frames(&mut stack, 1);
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe {
        stack[0] = number_of(&name[..name.len().min(LONGEST)]);
        if recorded {
            (*(&raw mut SPANS)).add(&stack[..n], nanos as usize);
        }
    }
    BUSY.store(false, Ordering::Release);
    if noted {
        crate::flight::note(crate::flight::SPAN, nanos, &stack[..n]);
    }
}

/// The CPU profiler starts, with nothing recorded yet, or stops.
pub(crate) fn record(on: bool) {
    if on {
        fiber::short_lock(&BUSY);
        // SAFETY: `BUSY` is held.
        unsafe { (*(&raw mut SPANS)).clear() };
        BUSY.store(false, Ordering::Release);
    }
    RECORDED.store(on, Ordering::Relaxed);
}

/// A line for each name and place: `span COUNT NANOS`, the name, and the
/// frames, after tabs.
pub(crate) fn read(out: &mut Text) {
    fiber::short_lock(&BUSY);
    // SAFETY: `BUSY` is held.
    unsafe { &*(&raw const SPANS) }.each(|_, stack, count, nanos| {
        out.push(b"span ");
        out.int(count as u64);
        out.push(b" ");
        out.int(nanos as u64);
        out.push(b"\t");
        name(stack[0], out);
        crate::sampler::frames_of(&stack[1..], out);
        out.push(b"\n");
    });
    BUSY.store(false, Ordering::Release);
}
