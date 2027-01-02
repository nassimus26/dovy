// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The stacks of other threads and of parked fibers on Windows, where no
//! signal reaches a thread and where code leaves frames that only the
//! system's unwind tables describe.
//!
//! A thread is stopped for as long as it takes to copy its registers and
//! the top of its stack, and is unwound from the copy once it runs again:
//! while it is stopped it may hold any lock, the allocator's and the
//! loader's too, so nothing that takes one is called meanwhile.

use crate::diag::DEPTH;
use crate::sampler::REGISTERS;
use core::ffi::c_void;

/// `CONTEXT`, 16-aligned.
#[repr(C, align(16))]
pub(crate) struct Context([u8; SIZE]);

#[cfg(target_arch = "x86_64")]
mod at {
    pub const SIZE: usize = 1232;
    pub const FLAGS: usize = 0x30;
    /// CONTEXT_AMD64, its control and its general registers.
    pub const WANTED: u32 = 0x10_0003;
    /// Rax, Rcx, Rdx, Rbx, Rsp, Rbp, Rsi, Rdi, R8 to R15, then Rip.
    pub const FIRST: usize = 0x78;
    pub const GENERAL: usize = 16;
    pub const SP: usize = 0x98;
    pub const FP: usize = 0xA0;
    pub const PC: usize = 0xF8;
    /// What `fiber::arch::switch` leaves at the stack pointer: the word of
    /// the stack's end, its words in all, and where each register is.
    pub const END: usize = 22;
    pub const SAVED: usize = 32;
    pub const PLACES: [(usize, usize); 9] = [
        (23, FIRST + 6 * 8),
        (24, FIRST + 7 * 8),
        (25, FIRST + 3 * 8),
        (26, FP),
        (27, FIRST + 12 * 8),
        (28, FIRST + 13 * 8),
        (29, FIRST + 14 * 8),
        (30, FIRST + 15 * 8),
        (31, PC),
    ];
}

#[cfg(target_arch = "aarch64")]
mod at {
    pub const SIZE: usize = 912;
    pub const FLAGS: usize = 0;
    /// CONTEXT_ARM64, its control and its general registers.
    pub const WANTED: u32 = 0x40_0003;
    /// X0 to X28, then Fp, Lr, Sp and Pc.
    pub const FIRST: usize = 8;
    pub const GENERAL: usize = 31;
    pub const SP: usize = 0x100;
    pub const FP: usize = 0xF0;
    pub const LR: usize = 0xF8;
    pub const PC: usize = 0x108;
    pub const END: usize = 22;
    pub const SAVED: usize = 24;
    pub const PLACES: [(usize, usize); 12] = [
        (0, FIRST + 19 * 8),
        (1, FIRST + 20 * 8),
        (2, FIRST + 21 * 8),
        (3, FIRST + 22 * 8),
        (4, FIRST + 23 * 8),
        (5, FIRST + 24 * 8),
        (6, FIRST + 25 * 8),
        (7, FIRST + 26 * 8),
        (8, FIRST + 27 * 8),
        (9, FIRST + 28 * 8),
        (10, FP),
        (11, PC),
    ];
}

use at::*;

type Handle = *mut c_void;

unsafe extern "system" {
    fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, history: *mut c_void) -> *mut u32;
    fn RtlVirtualUnwind(
        kind: u32,
        base: u64,
        pc: u64,
        entry: *mut u32,
        context: *mut u8,
        handler_data: *mut *mut c_void,
        establisher: *mut u64,
        pointers: *mut c_void,
    ) -> *mut c_void;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenThread(access: u32, inherit: i32, id: u32) -> Handle;
    fn SuspendThread(h: Handle) -> u32;
    fn ResumeThread(h: Handle) -> u32;
    fn GetThreadContext(h: Handle, context: *mut u8) -> i32;
    fn CloseHandle(h: Handle) -> i32;
}

impl Context {
    fn new() -> Context {
        Context([0; SIZE])
    }

    fn get(&self, at: usize) -> usize {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap_or([0; 8])) as usize
    }

    fn set(&mut self, at: usize, v: usize) {
        self.0[at..at + 8].copy_from_slice(&(v as u64).to_le_bytes());
    }

    /// The registers that `switch` left in `frame`.
    fn saved(frame: &[usize], sp: usize) -> Context {
        let mut c = Context::new();
        for (from, to) in PLACES {
            c.set(to, frame.get(from).copied().unwrap_or(0));
        }
        c.set(SP, sp + SAVED * 8);
        c
    }
}

/// The stack of a thread of this process, by the address of its thread
/// environment block: where it ends, and where the memory it has starts.
///
/// # Safety
/// The thread lives.
unsafe fn limits(teb: usize) -> (usize, usize) {
    // SAFETY: `NT_TIB`: the exception list, `StackBase`, `StackLimit`.
    unsafe { ((teb as *const usize).add(1).read_volatile(), (teb as *const usize).add(2).read_volatile()) }
}

/// The most of a stack that is copied for a look, in bytes.
const MOST: usize = 128 * 1024;

/// Room for a copy of a stack, for the diagnostics thread alone.
fn room() -> *mut usize {
    static mut ROOM: [usize; MOST / 8] = [0; MOST / 8];
    (&raw mut ROOM).cast()
}

/// A thread as it was for an instant.
pub(crate) struct Look {
    /// How many addresses there are, the interrupted one first.
    pub count: usize,
    /// As `Sample::note` takes them.
    pub place: [usize; 4],
    pub registers: [usize; REGISTERS],
}

/// Look at the thread whose environment block is at `teb`: its stack, into
/// `out`. `meanwhile` is called while it is stopped, and may take no lock.
/// None when the system does not let it be stopped.
///
/// Called by the diagnostics thread, never for itself.
pub(crate) fn look(teb: usize, out: &mut [usize; DEPTH], meanwhile: &mut dyn FnMut()) -> Option<Look> {
    /// To stop and resume it, and to read its registers.
    const ACCESS: u32 = 0x2 | 0x8;
    let mut c = Context::new();
    c.0[FLAGS..FLAGS + 4].copy_from_slice(&WANTED.to_le_bytes());
    // SAFETY: a worker's thread lives as long as the program; its number
    // follows its process's in the block. Nothing that takes a lock is
    // called until it runs again. The words copied are in the part of its
    // stack that has memory.
    let (got, len, high) = unsafe {
        let id = (teb as *const usize).add(9).read_volatile() as u32;
        let h = OpenThread(ACCESS, 0, id);
        if h.is_null() {
            return None;
        }
        if SuspendThread(h) == u32::MAX {
            CloseHandle(h);
            return None;
        }
        // This call also waits until the thread has stopped.
        let got = GetThreadContext(h, c.0.as_mut_ptr()) != 0;
        let (high, low) = limits(teb);
        let sp = c.get(SP);
        let inside = got && sp >= low && sp < high && sp.is_multiple_of(8);
        let len = if inside { (high - sp).min(MOST) } else { 0 };
        core::ptr::copy_nonoverlapping(sp as *const u8, room().cast::<u8>(), len);
        meanwhile();
        ResumeThread(h);
        CloseHandle(h);
        (got, len, high)
    };
    if !got {
        return None;
    }
    let (pc, sp, fp) = (c.get(PC), c.get(SP), c.get(FP));
    let registers = core::array::from_fn(|i| if i < GENERAL { c.get(FIRST + i * 8) } else { 0 });
    out[0] = pc + 1;
    // SAFETY: `len` bytes of the room were copied from `sp`.
    let count = unsafe { unwind(&mut c, sp, room() as usize, len, out, None, 1) };
    Some(Look { count, place: [pc, sp, fp, if len == 0 { sp } else { high }], registers })
}

/// The return addresses in Dovy code of a fiber that `switch` left at `sp`,
/// into `out`, and how many.
///
/// # Safety
/// The fiber is not freed meanwhile. It may run.
pub(crate) unsafe fn parked(sp: usize, out: &mut [usize; DEPTH]) -> usize {
    // SAFETY: the words that `switch` left, then those of the stack up to
    // its end, which stay there as long as the fiber does; they may change.
    unsafe {
        let high = (sp as *const usize).add(END).read_volatile();
        let fits = sp.is_multiple_of(8) && high > sp && high - sp <= crate::fiber::STACK_SIZE && high - sp >= SAVED * 8;
        if !fits {
            return 0;
        }
        let words = (high - sp).min(MOST) / 8;
        for i in 0..words {
            room().add(i).write((sp as *const usize).add(i).read_volatile());
        }
        let mut c = Context::saved(core::slice::from_raw_parts(room(), SAVED), sp);
        unwind(&mut c, sp, room() as usize, words * 8, out, None, 0)
    }
}

/// The end of the stack of a fiber that `switch` left at `sp`, for a
/// snapshot of the heap: the address of the word that says it.
pub(crate) fn end_word(sp: usize) -> usize {
    sp + END * 8
}

/// The return addresses in Dovy code of a stack that was at `sp`, whose
/// words from there on are `words`: with `registers` and the address `pc`
/// that of a thread that ran, without them that of a parked fiber. Where
/// each address lies, less a word, goes into `records`.
pub(crate) fn of_copy(
    sp: usize,
    pc: usize,
    registers: Option<&[usize; REGISTERS]>,
    words: &[usize],
    out: &mut [usize; DEPTH],
    records: &mut [usize; DEPTH],
) -> usize {
    let mut c = match registers {
        Some(all) => {
            let mut c = Context::new();
            for (i, v) in all.iter().take(GENERAL).enumerate() {
                c.set(FIRST + i * 8, *v);
            }
            c.set(SP, sp);
            c.set(PC, pc);
            c
        }
        None => Context::saved(words, sp),
    };
    // SAFETY: the copy is the slice.
    unsafe { unwind(&mut c, sp, words.as_ptr() as usize, words.len() * 8, out, Some(records), 0) }
}

/// Unwind from the registers `c` through the `len` bytes at `to`, a copy of
/// those at `from`: the return addresses in Dovy code, innermost first, into
/// `out` from `n` on; where they end. Nothing outside the copy is read but
/// code and the tables that describe it: the copy may end inside a frame,
/// and that of a fiber that ran meanwhile may make no sense.
///
/// # Safety
/// The `len` bytes at `to` can be read.
unsafe fn unwind(
    c: &mut Context,
    from: usize,
    to: usize,
    len: usize,
    out: &mut [usize; DEPTH],
    mut records: Option<&mut [usize; DEPTH]>,
    mut n: usize,
) -> usize {
    /// No stack is followed further.
    const STEPS: usize = 1024;
    let (low, high) = crate::trace::code();
    let dovy = |a: usize| a > low && a <= high;
    let end = to + len;
    // The addresses in the stack become those in the copy.
    let moved = |c: &mut Context| {
        for at in (0..GENERAL).map(|i| FIRST + i * 8).chain([SP]) {
            let v = c.get(at);
            if v.wrapping_sub(from) < len {
                c.set(at, v - from + to);
            }
        }
    };
    // SAFETY: called only with an address in the copy.
    let word = |a: usize| unsafe { (a as *const usize).read() };
    moved(c);
    for step in 0..STEPS {
        let (sp, fp, pc) = (c.get(SP), c.get(FP), c.get(PC));
        if sp < to || sp.checked_add(8).is_none_or(|e| e > end) || n >= out.len() {
            break;
        }
        let mut base = 0u64;
        // SAFETY: a lookup in the loaded images' tables.
        let entry = unsafe { RtlLookupFunctionEntry(pc as u64, &mut base, core::ptr::null_mut()) };
        if !entry.is_null() {
            // SAFETY: the system's entry for the function at `pc`.
            let Some(most) = (unsafe { frame_end(entry, base as usize, pc, sp, fp, to) }) else { break };
            if most > end {
                break;
            }
            let (mut data, mut establisher) = (core::ptr::null_mut(), 0u64);
            // SAFETY: as above, and the frame it reads lies in the copy.
            unsafe {
                RtlVirtualUnwind(
                    0,
                    base,
                    pc as u64,
                    entry,
                    c.0.as_mut_ptr(),
                    &mut data,
                    &mut establisher,
                    core::ptr::null_mut(),
                )
            };
        } else if dovy(pc) || step == 0 && dovy(pc + 1) {
            // A Dovy function without unwind information keeps a frame
            // record at its frame pointer, but in its first and last
            // instructions.
            #[cfg(target_arch = "x86_64")]
            let link = 0;
            #[cfg(target_arch = "aarch64")]
            let link = c.get(LR);
            // SAFETY: the copy, and the code at `pc`.
            let back = if step == 0 { unsafe { crate::walk::unrecorded((low, high), pc, sp, link, end) } } else { 0 };
            if back != 0 {
                c.set(PC, back);
                if cfg!(target_arch = "x86_64") {
                    // Above the return address, which the saved frame
                    // pointer may lie under.
                    c.set(SP, sp + if word(sp) == back { 8 } else { 16 });
                }
            } else {
                if fp < sp || !fp.is_multiple_of(8) || fp.checked_add(16).is_none_or(|e| e > end) {
                    break;
                }
                c.set(FP, word(fp));
                c.set(PC, word(fp + 8));
                c.set(SP, fp + 16);
            }
        } else if step == 0 {
            // A function that calls none and saves nothing has no entry.
            #[cfg(target_arch = "x86_64")]
            {
                c.set(PC, word(sp));
                c.set(SP, sp + 8);
            }
            #[cfg(target_arch = "aarch64")]
            c.set(PC, c.get(LR));
        } else {
            // What starts a fiber or a thread: nothing called it.
            break;
        }
        moved(c);
        let (now, ret) = (c.get(SP), c.get(PC));
        // On Arm, a function that saves nothing leaves `sp` as it is.
        if ret == 0 || now < sp || now > end || (now == sp && ret == pc) {
            break;
        }
        if dovy(ret) {
            out[n] = ret;
            if let Some(r) = records.as_deref_mut() {
                r[n] = now - 16;
            }
            n += 1;
        }
    }
    n
}

/// The highest address that unwinding the function at `pc` may read, for
/// one whose stack pointer is `sp` and frame pointer `fp`; none when it
/// would start from a register that is not in the stack, which starts at
/// `low`.
///
/// # Safety
/// `entry` is the function's in the tables of the image at `base`.
#[cfg(target_arch = "x86_64")]
unsafe fn frame_end(entry: *const u32, base: usize, pc: usize, sp: usize, fp: usize, low: usize) -> Option<usize> {
    /// No function's information is in more parts.
    const PARTS: usize = 32;
    let (mut size, mut from) = (0usize, sp);
    let mut entry = entry;
    // SAFETY: `RUNTIME_FUNCTION` is begin, end and the address of the
    // unwind information, from `base`; that is its version and flags, the
    // length of the prologue, the count of its codes of two bytes each,
    // the frame register and its offset, then the codes, and after an even
    // number of them the entry it continues.
    unsafe {
        for part in 0..PARTS {
            let info = (base + (entry.add(2).read() & !1) as usize) as *const u8;
            let (flags, prologue, count, frame) = (*info >> 3, *info.add(1), *info.add(2) as usize, *info.add(3));
            if part == 0 && frame & 15 != 0 && pc.wrapping_sub(base + entry.read() as usize) >= prologue as usize {
                // Compiled code keeps no other frame register than `rbp`.
                let at = fp.wrapping_sub(usize::from(frame >> 4) * 16);
                if frame & 15 != 5 || at < low {
                    return None;
                }
                from = from.max(at);
            }
            let code = |i: usize| (info.add(4 + i * 2).read(), info.add(5 + i * 2).read());
            let half = |i: usize| usize::from(u16::from_le_bytes([code(i).0, code(i).1]));
            let mut i = 0;
            while i < count {
                let (op, more) = (code(i).1 & 15, usize::from(code(i).1 >> 4));
                let (bytes, slots) = match op {
                    0 => (8, 1),
                    1 if more == 0 => (half(i + 1) * 8, 2),
                    1 => (half(i + 1) | half(i + 2) << 16, 3),
                    2 => (more * 8 + 8, 1),
                    4 | 7 | 8 => (0, 2),
                    5 | 9 => (0, 3),
                    10 => (48, 1),
                    _ => (0, 1),
                };
                size += bytes;
                i += slots;
            }
            if flags & 4 == 0 {
                break;
            }
            entry = info.add(4 + count.next_multiple_of(2) * 2).cast();
        }
    }
    from.checked_add(size + 8)
}

/// The same on Arm, where every function that saves its caller's registers
/// keeps a frame record, which the stack pointer may be found from.
///
/// # Safety
/// As above.
#[cfg(target_arch = "aarch64")]
unsafe fn frame_end(entry: *const u32, base: usize, _pc: usize, sp: usize, fp: usize, low: usize) -> Option<usize> {
    // SAFETY: the second word of an entry is the packed information itself,
    // or the address, from `base`, of a header whose codes follow the
    // epilogues' places.
    let (size, framed) = unsafe {
        let data = entry.add(1).read();
        if data & 3 != 0 {
            ((data >> 23) as usize * 16, data >> 21 & 3 == 3)
        } else {
            let header = (base + data as usize) as *const u32;
            let head = header.read();
            let (mut scopes, mut words, mut at) = (head >> 22 & 31, head >> 27, 1);
            if scopes == 0 && words == 0 {
                let more = header.add(1).read();
                (scopes, words, at) = (more & 0xffff, more >> 16 & 255, 2);
            }
            // One epilogue alone is described in the header.
            if head >> 21 & 1 == 0 {
                at += scopes as usize;
            }
            let code = header.add(at).cast::<u8>();
            let (mut i, mut size, mut framed) = (0, 0, false);
            while i < words as usize * 4 {
                let b = usize::from(code.add(i).read());
                let next = |k: usize| usize::from(code.add(i + k).read());
                let (bytes, len) = match b {
                    0x00..=0x1F => (b * 16, 1),
                    0x20..=0x3F => ((b & 31) * 8, 1),
                    0x40..=0x7F => (0, 1),
                    0x80..=0xBF => (((b & 63) + 1) * 8, 1),
                    0xC0..=0xC7 => (((b & 7) << 8 | next(1)) * 16, 2),
                    0xCC..=0xCF | 0xDA | 0xDB => (((next(1) & 63) + 1) * 8, 2),
                    0xD4 | 0xD5 | 0xDE => (((next(1) & 31) + 1) * 8, 2),
                    0xC8..=0xDD => (0, 2),
                    0xE0 => ((next(1) << 16 | next(2) << 8 | next(3)) * 16, 4),
                    0xE2 => (0, 2),
                    0xE7 => (((next(1) & 63) + 1) * 16, 3),
                    _ => (0, 1),
                };
                framed |= b == 0xE1 || b == 0xE2;
                size += bytes;
                if b == 0xE4 {
                    break;
                }
                i += len;
            }
            (size, framed)
        }
    };
    if framed && fp < low {
        return None;
    }
    sp.max(if framed { fp } else { sp }).checked_add(size + 16)
}
