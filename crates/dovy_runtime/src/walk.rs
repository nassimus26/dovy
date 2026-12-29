// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The frames of a stack that runs meanwhile, for the profiler and the
//! flight recorder. A file of its own, which `dovy_cli`'s `walk.rs` tests.

/// The most frames of a stack that are kept.
pub(crate) const DEPTH: usize = 64;

/// The return addresses in Dovy code, which lies from `low` to `end`, of
/// the stack from `sp` to `high`, innermost first, and how many. `fp` is
/// the frame pointer there, which is only trusted while it stays in the
/// stack and leads to Dovy code, over the frames of the runtime and of C
/// that keep one. From code that keeps none, where the register may hold
/// any number, the stack is searched for the first frame record of a Dovy
/// function, which may be one that a call that ended left. Safe in a signal
/// handler, and on a stack whose fiber runs on meanwhile, whose addresses
/// may then be wrong but are Dovy code's all the same.
///
/// # Safety
/// The words from `sp` to `high` can be read.
pub(crate) unsafe fn walk(
    code: (usize, usize),
    sp: usize,
    fp: usize,
    high: usize,
    out: &mut [usize; DEPTH],
    from: usize,
) -> usize {
    let mut n = from;
    if n < out.len() {
        // SAFETY: guaranteed by the caller.
        unsafe {
            records(code, sp, fp, high, &mut |_, ret| {
                out[n] = ret;
                n += 1;
                n < out.len()
            });
        }
    }
    n
}

/// Call `f` with the place of each frame record that [`walk`] finds and the
/// return address there, until `f` says that it is enough.
///
/// # Safety
/// As for [`walk`].
pub(crate) unsafe fn records(
    (low, end): (usize, usize),
    sp: usize,
    fp: usize,
    high: usize,
    f: &mut dyn FnMut(usize, usize) -> bool,
) {
    /// How far a frame record is searched for: the runtime's functions
    /// and C's callbacks below a Dovy frame.
    const SEARCH: usize = 64 * 1024;
    // The last place of a frame record. Compared with, never added to: the
    // register may hold -16, which 16 more would take to 0.
    let Some(last) = high.checked_sub(16).filter(|&last| sp <= last) else { return };
    let dovy = |a: usize| a > low && a <= end;
    let mut at = sp.next_multiple_of(8);
    let mut fp = fp;
    // SAFETY: only addresses between `sp` and `high` are read.
    let word = |a: usize| unsafe { (a as *const usize).read_volatile() };
    let fits = |fp: usize, at: usize| fp >= at && fp.is_multiple_of(8) && fp <= last;
    loop {
        // The frames of other code, each further up than the last.
        let (mut to, mut from) = (fp, at);
        while fits(to, from) && !dovy(word(to + 8)) {
            (from, to) = (to + 16, word(to));
        }
        if fits(to, from) {
            fp = to;
        } else {
            // The next pair of a frame pointer further up and a return
            // address in Dovy code.
            let stop = last.min(at + SEARCH);
            let mut a = at;
            loop {
                if a > stop {
                    return;
                }
                let next = word(a);
                if dovy(word(a + 8)) && (next == 0 || (next > a && next < high && next.is_multiple_of(8))) {
                    break;
                }
                a += 8;
            }
            fp = a;
        }
        if !f(fp, word(fp + 8)) {
            return;
        }
        at = fp + 16;
        fp = word(fp);
    }
}
