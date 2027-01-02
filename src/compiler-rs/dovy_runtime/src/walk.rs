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
    // SAFETY: guaranteed by the caller.
    unsafe { walk_records((low, end), sp, fp, high, out, None, from) }
}

/// Whether the code at `a`, above `low`, where Dovy's begins, comes after a
/// call. A pointer to a function, which a closure holds, may lie on a stack
/// where a search finds it, and does not.
///
/// # Safety
/// The code from `low` to `a` can be read.
unsafe fn after_call(low: usize, a: usize) -> bool {
    #[cfg(target_arch = "aarch64")]
    {
        if !a.is_multiple_of(4) || a - low < 4 {
            return false;
        }
        // SAFETY: guaranteed by the caller.
        let code = unsafe { ((a - 4) as *const u32).read_volatile() };
        // `bl`, or `blr` with or without a signed pointer.
        code >> 26 == 0b10_0101 || code & 0xfeff_f000 == 0xd63f_0000
    }
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: guaranteed by the caller.
        let byte = |back: usize| unsafe { ((a - back) as *const u8).read_volatile() };
        if a - low < 8 {
            return false;
        }
        // `call rel32`, or `call` through a register or memory: `ff /2`.
        byte(5) == 0xe8 || [2, 3, 4, 6, 7].iter().any(|n| byte(*n) == 0xff && byte(*n - 1) >> 3 & 7 == 2)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        let _ = (low, a);
        true
    }
}

/// The same, and into `records` where the frame record of each is, which
/// lies between what that function called had on the stack and what the
/// function itself has.
///
/// # Safety
/// As for [`walk`].
pub(crate) unsafe fn walk_records(
    (low, end): (usize, usize),
    sp: usize,
    fp: usize,
    high: usize,
    out: &mut [usize; DEPTH],
    mut records: Option<&mut [usize; DEPTH]>,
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
                if dovy(word(a + 8))
                    && unsafe { after_call(low, word(a + 8)) }
                    && (next == 0 || (next > a && next < high && next.is_multiple_of(8)))
                {
                    break;
                }
                a += 8;
            }
            fp = a;
        }
        out[n] = word(fp + 8);
        if let Some(r) = records.as_deref_mut() {
            r[n] = fp;
        }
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

/// The return address of the function whose first or last instructions are
/// at `pc`, where no frame record of its own is found from the frame
/// pointer: that one is its caller's still, or again, and a walk from there
/// would leave the caller out. 0 anywhere else, and when the address is not
/// in Dovy code. `link` is the link register, where there is one.
///
/// # Safety
/// The words from `sp` to `high` can be read, and the code.
pub(crate) unsafe fn unrecorded((low, end): (usize, usize), pc: usize, sp: usize, link: usize, high: usize) -> usize {
    if pc < low || pc >= end {
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    let back = {
        let _ = link;
        // SAFETY: code of this program, up to its end.
        let code = unsafe { core::slice::from_raw_parts(pc as *const u8, (end - pc).min(4)) };
        let at = match code {
            // `push rbp`; `ret`, also behind `vzeroupper`.
            [0x55, ..] | [0xc3, ..] | [0xc5, 0xf8, 0x77, 0xc3] => sp,
            // `mov rbp, rsp`, once `rbp` is pushed.
            [0x48, 0x89, 0xe5, ..] => sp + 8,
            _ => return 0,
        };
        if !at.is_multiple_of(8) || high.checked_sub(8).is_none_or(|last| at > last) {
            return 0;
        }
        // SAFETY: between `sp` and `high`.
        unsafe { (at as *const usize).read_volatile() }
    };
    #[cfg(target_arch = "aarch64")]
    let back = {
        let _ = (sp, high);
        /// The most instructions that save or load registers in a row.
        const MOST: usize = 16;
        let mut found = 0;
        for i in 0..MOST.min((end - pc) / 4) {
            // SAFETY: code of this program, up to its end.
            let w = unsafe { (pc as *const u32).add(i).read_volatile() };
            // `ret`, or `add x29, sp, #n`, which the record is whole at.
            if w == 0xd65f_03c0 || w & 0xff80_03ff == 0x9100_03fd {
                found = link;
                break;
            }
            // `add` and `sub` of the stack pointer.
            if w & 0xbf80_03ff == 0x9100_03ff {
                continue;
            }
            // Saves and loads of one register or two in the stack.
            let pair = w & 0x3a00_0000 == 0x2800_0000;
            let one = w & 0x3a00_0000 == 0x3800_0000;
            if !(pair || one) || (w >> 5) & 31 != 31 {
                break;
            }
            // Before a load of the frame pointer or the link register, the
            // record is the function's own.
            let loads = if pair { w >> 22 & 1 != 0 } else { w >> 22 & 3 != 0 };
            let kept = |r: u32| r & 31 == 29 || r & 31 == 30;
            if loads && w >> 26 & 1 == 0 && (kept(w) || pair && kept(w >> 10)) {
                break;
            }
        }
        found
    };
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let back = {
        let _ = (sp, link, high);
        0
    };
    if back > low && back <= end { back } else { 0 }
}
