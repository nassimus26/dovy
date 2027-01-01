// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The frames of a stack that runs meanwhile, for the profiler and the
//! flight recorder. A file of its own, which `dovy_cli`'s `walk.rs` tests.

/// The most frames of a stack that are kept.
pub(crate) const DEPTH: usize = 64;

/// The return addresses in Dovy code, which lies from `low` to `end`, of
/// the stack from `sp` to `high`, innermost first, and how many. `fp` is
/// the frame pointer there, which is only trusted while it stays in the
/// stack and leads to Dovy code: from code that keeps none (the runtime's,
/// C's, where the register may hold any number), the frames are searched
/// for the first frame record of a Dovy function. Safe in a signal
/// handler, and on a stack whose fiber runs on meanwhile, whose addresses
/// may then be wrong but are Dovy code's all the same.
///
/// # Safety
/// The words from `sp` to `high` can be read.
pub(crate) unsafe fn walk(
    (low, end): (usize, usize),
    sp: usize,
    fp: usize,
    high: usize,
    out: &mut [usize; DEPTH],
    from: usize,
) -> usize {
    /// How far a frame record is searched for: the runtime's functions
    /// and C's callbacks below a Dovy frame.
    const SEARCH: usize = 64 * 1024;
    // The last place of a frame record. Compared with, never added to: the
    // register may hold -16, which 16 more would take to 0.
    let Some(last) = high.checked_sub(16).filter(|&last| sp <= last) else { return from };
    let dovy = |a: usize| a > low && a <= end;
    let mut n = from;
    let mut at = sp.next_multiple_of(8);
    let mut fp = fp;
    // SAFETY: only addresses between `sp` and `high` are read.
    let word = |a: usize| unsafe { (a as *const usize).read_volatile() };
    let fits = |fp: usize, at: usize| fp >= at && fp.is_multiple_of(8) && fp <= last;
    while n < out.len() {
        if !(fits(fp, at) && dovy(word(fp + 8))) {
            // The next pair of a frame pointer further up and a return
            // address in Dovy code.
            let stop = last.min(at + SEARCH);
            let mut a = at;
            loop {
                if a > stop {
                    return n;
                }
                let next = word(a);
                if dovy(word(a + 8)) && (next == 0 || (next > a && next < high && next.is_multiple_of(8))) {
                    break;
                }
                a += 8;
            }
            fp = a;
        }
        out[n] = word(fp + 8);
        n += 1;
        at = fp + 16;
        fp = word(fp);
    }
    n
}

/// The frame record of the Dovy function that called the runtime, whose code
/// at `sp` keeps the frame pointer `fp`: the first of the records from there
/// on that returns to Dovy code, or 0 when they lead to none. A search would
/// also find what an earlier call left in the unused parts of the runtime's
/// frames, such as a record of that function's caller.
///
/// # Safety
/// As for [`walk`].
#[cfg_attr(windows, allow(dead_code))]
pub(crate) unsafe fn record((low, end): (usize, usize), sp: usize, fp: usize, high: usize) -> usize {
    let Some(last) = high.checked_sub(16).filter(|&last| sp <= last) else { return 0 };
    // SAFETY: only addresses between `sp` and `high` are read.
    let word = |a: usize| unsafe { (a as *const usize).read_volatile() };
    let (mut at, mut fp) = (sp, fp);
    while fp >= at && fp <= last && fp.is_multiple_of(8) {
        let back = word(fp + 8);
        if back > low && back <= end {
            return fp;
        }
        at = fp + 16;
        fp = word(fp);
    }
    0
}
