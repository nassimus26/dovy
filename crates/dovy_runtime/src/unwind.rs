// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Failures (chapter 9.6): a failure unwinds the fiber, running the
//! cleanups of every frame, and fails its task.
//!
//! A failure is a counted block holding its text: the message and the
//! stack trace, formatted where it happened, since the frames are gone
//! once it is handled. Raising one walks the chain of frame pointers.
//! Each return address is looked up in the compiler's table
//! (`dovy_codegen_cranelift::trace`): a call that has cleanups to run,
//! or that ends a task, has a handler there. The walk resumes the frame
//! at its handler, with the stack pointer the compiler says the handler
//! expects and the failure in the first payload register. Compiled Dovy
//! code uses Cranelift's `tail` calling convention, which saves no
//! register across a failing call, so nothing else needs restoring.
//!
//! A handler runs its cleanups, then raises the failure again from its
//! own frame (`dovy_rt_rethrow`), or stores it in its task. A failure that
//! reaches the end of Dovy code (`main` returning to the runtime) is
//! printed, and the program exits with a failure status.
//!
//! The functions compiled code raises with take its arguments in the
//! registers of the `tail` convention; a stub stores them with the return
//! address and frame pointer of the caller, which is where the walk
//! starts, and calls Rust.

use crate::{ATOMIC, FAILURE_STATUS, Header, Str, TypeInfo, sys, trace};

/// A failure block: the header, then the text, which the block owns, and
/// for a cancellation its reason (see `fiber::Fiber::cancel`):
/// `failure: `, the message, a line break, then the stack trace. This is
/// the layout of an instance of the prelude's `Failure`, whose getters read
/// it through `dovy_rt_failure_text`.
#[repr(C)]
struct Failure {
    header: Header,
    text: *mut u8,
    len: usize,
    message_len: usize,
    cancel: u64,
}

const PREFIX: &[u8] = b"failure: ";

unsafe extern "C" fn drop_failure(h: *mut Header) {
    // SAFETY: `h` is a failure block, whose text came from `sys::alloc`.
    unsafe {
        let f = h.cast::<Failure>();
        if !(*f).text.is_null() {
            sys::dealloc((*f).text);
        }
    }
}

static FAILURE_INFO: TypeInfo = TypeInfo { drop: Some(drop_failure), trace: None, flags: 0, close: None, parent: core::ptr::null() };

/// A growable buffer outside the counted heap.
struct Buf {
    ptr: *mut u8,
    len: usize,
    cap: usize,
}

impl Buf {
    fn push(&mut self, bytes: &[u8]) {
        if self.len + bytes.len() > self.cap {
            let cap = (self.len + bytes.len()).max(self.cap * 2).max(256);
            // SAFETY: `ptr` is null or from `sys::alloc`/`sys::realloc`.
            let p = unsafe { if self.ptr.is_null() { sys::alloc(cap) } else { sys::realloc(self.ptr, cap) } };
            if p.is_null() {
                crate::out_of_memory();
            }
            self.ptr = p;
            self.cap = cap;
        }
        // SAFETY: the buffer has room.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ptr.add(self.len), bytes.len()) };
        self.len += bytes.len();
    }
}

/// A new failure: `failure: message`, then the stack trace from the frame
/// of `function`, whose frame pointer is `fp`, when `at` gives them with
/// the failure's site.
fn new_failure(message: &[u8], at: Option<(&[u8], usize, u32)>) -> *mut u8 {
    let mut text = Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 };
    text.push(PREFIX);
    text.push(message);
    text.push(b"\n");
    if let Some((site, fp, function)) = at {
        trace::print(site, fp, function as usize, &mut |b| text.push(b));
    }
    let block = crate::dovy_rt_alloc(core::mem::size_of::<Failure>(), 8);
    // SAFETY: a fresh block of the right size. Failures go from fiber to
    // fiber, so their counts change atomically.
    unsafe {
        block.cast::<Failure>().write(Failure {
            header: Header { count: 1 | ATOMIC, info: &FAILURE_INFO },
            text: text.ptr,
            len: text.len,
            message_len: message.len(),
            cancel: 0,
        });
    }
    block
}

/// The failure of a cancelled fiber: `timed out` for a timeout, with the
/// timer's number, or `cancelled`.
pub fn cancellation(reason: u64) -> *mut u8 {
    let message: &[u8] = if reason == crate::fiber::CANCELLED { b"cancelled" } else { b"timed out" };
    let f = new_failure(message, None);
    // SAFETY: a fresh failure block.
    unsafe { (*f.cast::<Failure>()).cancel = reason };
    f
}

/// Whether `failure` is the cancellation by the timeout `id`.
///
/// # Safety
/// `failure` must be a failure block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_is_timeout(failure: *mut u8, id: i64) -> bool {
    // SAFETY: guaranteed by the caller.
    unsafe { (*failure.cast::<Failure>()).cancel == id as u64 }
}

/// A failure's text after `failure: `: its message and stack trace.
///
/// # Safety
/// `f` must be a failure block.
unsafe fn body<'a>(f: *mut Failure) -> &'a [u8] {
    // SAFETY: guaranteed by the caller.
    unsafe {
        if (*f).text.is_null() {
            return &[];
        }
        let t = core::slice::from_raw_parts((*f).text, (*f).len);
        t.strip_prefix(PREFIX).unwrap_or(t)
    }
}

/// A `close()` failed while nothing else was failing: report it, and
/// let the cleanup go on (chapter 10.12).
///
/// # Safety
/// `failure` must be a failure block whose reference the caller gives up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_close_failed(failure: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        sys::write_stderr(b"failure in close(), and the cleanup goes on: ");
        sys::write_stderr(body(failure.cast()));
        crate::dovy_rt_release(failure);
    }
}

/// A `close()` failed while `first` unwinds: `first` goes on, with
/// `second` attached to its text as suppressed (chapters 9.7 and 10.12).
///
/// # Safety
/// Both must be failure blocks; the caller gives up its reference to
/// `second`, and no other fiber uses `first`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_suppress(first: *mut u8, second: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let a = first.cast::<Failure>();
        let mut text = Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 };
        if !(*a).text.is_null() {
            text.push(core::slice::from_raw_parts((*a).text, (*a).len));
            sys::dealloc((*a).text);
        }
        text.push(b"suppressed: failure in close(): ");
        text.push(body(second.cast()));
        (*a).text = text.ptr;
        (*a).len = text.len;
        crate::dovy_rt_release(second);
    }
}

/// Raise `regs[0]`, a failure, from the frame `regs[2]` at the call
/// returning to `regs[1]`: for stubs whose function found it.
///
/// # Safety
/// As for `fail_entry`.
unsafe extern "C" fn raise_entry(regs: *const [usize; 3]) -> ! {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let r = &*regs;
        raise(r[0] as *mut u8, r[1], r[2])
    }
}

/// Print a failure nothing handled, and end the program.
pub(crate) fn uncaught(failure: *mut u8) -> ! {
    // SAFETY: `failure` is a failure block.
    unsafe {
        let f = failure.cast::<Failure>();
        sys::write_stderr(core::slice::from_raw_parts((*f).text, (*f).len));
    }
    sys::exit(FAILURE_STATUS)
}

/// Raise `failure` from the frame whose frame pointer is `fp`, at the call
/// returning to `pc`: resume the first frame from there up with a handler
/// for its call.
fn raise(failure: *mut u8, mut pc: usize, mut fp: usize) -> ! {
    loop {
        if let Some((handler, below)) = trace::handler(pc) {
            // SAFETY: the handler was compiled to run in this frame, with
            // the stack pointer this far below its frame pointer.
            unsafe { land(handler, fp - below, fp, failure) }
        }
        if !trace::in_dovy(pc) || fp == 0 || fp % core::mem::align_of::<usize>() != 0 {
            break;
        }
        // SAFETY: Dovy frames keep the caller's frame pointer at `fp`, the
        // return address just above it.
        let (next, ret) = unsafe { (*(fp as *const usize), *(fp as *const usize).add(1)) };
        if next <= fp {
            break;
        }
        (pc, fp) = (ret, next);
    }
    uncaught(failure)
}

/// What the stubs pass: the six argument registers, the return address and
/// the frame pointer.
type Regs = [usize; 8];

/// `fail(message)`: arguments message, site, site length, frame pointer
/// and index of the failing function.
///
/// # Safety
/// `regs` comes from the stub; the arguments are as compiled code passes.
unsafe extern "C" fn fail_entry(regs: *const Regs) -> ! {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let r = &*regs;
        let message = (*(r[0] as *const Str)).bytes();
        let site = core::slice::from_raw_parts(r[1] as *const u8, r[2]);
        raise(new_failure(message, Some((site, r[3], r[4] as u32))), r[6], r[7])
    }
}

/// A failed check: arguments kind (`dovy_mir::TrapKind`), then as for
/// `fail_entry`.
///
/// # Safety
/// As for `fail_entry`.
unsafe extern "C" fn trap_entry(regs: *const Regs) -> ! {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let r = &*regs;
        let message: &[u8] = match r[0] as u32 {
            1 => b"integer overflow",
            2 => b"division by zero",
            3 => b"shift amount out of range",
            4 => b"the number does not fit in the type it is converted to",
            5 => b"negative exponent in an integer power",
            6 => b"requirement failed",
            7 => b"assertion failed",
            8 => b"index out of range",
            _ => b"check failed",
        };
        let site = core::slice::from_raw_parts(r[1] as *const u8, r[2]);
        raise(new_failure(message, Some((site, r[3], r[4] as u32))), r[6], r[7])
    }
}

/// Raise a failure again, after a handler's cleanups or from `await`.
///
/// # Safety
/// As for `fail_entry`; the argument is a failure whose reference the
/// caller gives up.
unsafe extern "C" fn rethrow_entry(regs: *const Regs) -> ! {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let r = &*regs;
        raise(r[0] as *mut u8, r[6], r[7])
    }
}

/// The failure of a finished task, with a reference for the caller, or
/// null if it succeeded. Awaiting it marks it seen.
///
/// # Safety
/// `slot` must be a task's failure slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_task_failure(slot: *mut usize) -> *mut u8 {
    // SAFETY: guaranteed by the caller; only the task's owner reads it.
    unsafe {
        let f = *slot & !1;
        if f != 0 {
            *slot |= 1;
            crate::dovy_rt_retain(f as *mut u8);
        }
        f as *mut u8
    }
}

/// `failure.message` (`part` 0) and `failure.trace` (1).
///
/// # Safety
/// `failure` must be a failure block, `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_failure_text(failure: *mut u8, part: u32, out: *mut Str) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let f = failure.cast::<Failure>();
        let text = core::slice::from_raw_parts((*f).text, (*f).len);
        let start = PREFIX.len();
        let end = start + (*f).message_len;
        let bytes = if part == 0 { &text[start..end] } else { &text[end + 1..] };
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        out.write(crate::new_str(bytes.len(), |b| b.copy_from_slice(bytes)));
    }
}

/// Release a finished task's failure. One nobody awaited ends the program,
/// so a failure is never lost, unless it is the task's cancellation.
///
/// # Safety
/// `slot` must be a task's failure slot, the task being dropped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_task_drop_failure(slot: *mut usize) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let word = *slot;
        let f = (word & !1) as *mut u8;
        if f.is_null() {
            return;
        }
        // A task its scope cancelled ends with that cancellation, which
        // is no news to anyone.
        let cancelled = (*f.cast::<Failure>()).cancel == crate::fiber::CANCELLED;
        if word & 1 == 0 && !cancelled {
            uncaught(f);
        }
        crate::dovy_rt_release(f);
    }
}

use arch::land;

#[cfg(target_arch = "x86_64")]
mod arch {
    // The stubs push the argument registers of the `tail` convention, the
    // return address and the caller's frame pointer, in reverse, so the
    // stack holds them in `Regs` order, and pass their address in both the
    // System V and the Windows first-argument register. Windows wants 32
    // bytes of shadow space below the call.
    macro_rules! stub {
        ($name:ident, $entry:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() -> ! {
                core::arch::naked_asm!(
                    "mov rax, [rsp]",
                    "push rbp",
                    "push rax",
                    "push r9",
                    "push r8",
                    "push rcx",
                    "push rdx",
                    "push rsi",
                    "push rdi",
                    "mov rdi, rsp",
                    "mov rcx, rsp",
                    "and rsp, -16",
                    "sub rsp, 32",
                    "call {entry}",
                    "ud2",
                    entry = sym $entry,
                )
            }
        };
    }

    stub!(dovy_rt_fail, super::fail_entry);
    stub!(dovy_rt_trap, super::trap_entry);
    stub!(dovy_rt_rethrow, super::rethrow_entry);

    // A parking function: called with its one argument in rdi, it gives
    // null, and the stub returns, or a failure, which the stub raises from
    // its caller. It keeps the registers the `tail` convention saves, as
    // the C convention saves them too.
    macro_rules! park {
        ($name:ident, $impl:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() {
                core::arch::naked_asm!(
                    "push rbp",
                    "mov rcx, rdi",
                    "sub rsp, 32",
                    "call {imp}",
                    "add rsp, 32",
                    "pop rbp",
                    "test rax, rax",
                    "jnz 2f",
                    "ret",
                    "2:",
                    "push rbp",
                    "push qword ptr [rsp + 8]",
                    "push rax",
                    "mov rdi, rsp",
                    "mov rcx, rsp",
                    "and rsp, -16",
                    "sub rsp, 32",
                    "call {raise}",
                    "ud2",
                    imp = sym $impl,
                    raise = sym super::raise_entry,
                )
            }
        };
    }

    park!(dovy_rt_sleep, crate::fiber::sleep);
    park!(dovy_rt_fiber_wait, crate::fiber::fiber_wait);
    park!(dovy_rt_monitor_wait, crate::fiber::monitor_wait);
    park!(dovy_rt_check_cancelled, crate::fiber::check_cancelled);

    /// Continue at `handler` with these stack and frame pointers and the
    /// failure in the first payload register (rax).
    #[cfg(not(windows))]
    #[unsafe(naked)]
    pub unsafe extern "C" fn land(handler: usize, sp: usize, fp: usize, failure: *mut u8) -> ! {
        core::arch::naked_asm!("mov rsp, rsi", "mov rbp, rdx", "mov rax, rcx", "xor edx, edx", "jmp rdi")
    }

    #[cfg(windows)]
    #[unsafe(naked)]
    pub unsafe extern "C" fn land(handler: usize, sp: usize, fp: usize, failure: *mut u8) -> ! {
        core::arch::naked_asm!("mov rsp, rdx", "mov rbp, r8", "mov rax, r9", "xor edx, edx", "jmp rcx")
    }
}

#[cfg(target_arch = "aarch64")]
mod arch {
    // The `tail` convention passes arguments from x2 (x0 and x1 are kept
    // for a return area and an indirect callee).
    macro_rules! stub {
        ($name:ident, $entry:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() -> ! {
                core::arch::naked_asm!(
                    "sub sp, sp, #64",
                    "stp x2, x3, [sp]",
                    "stp x4, x5, [sp, #16]",
                    "stp x6, x7, [sp, #32]",
                    "stp x30, x29, [sp, #48]",
                    "mov x0, sp",
                    "bl {entry}",
                    "brk #1",
                    entry = sym $entry,
                )
            }
        };
    }

    stub!(dovy_rt_fail, super::fail_entry);
    stub!(dovy_rt_trap, super::trap_entry);
    stub!(dovy_rt_rethrow, super::rethrow_entry);

    // As on x86-64; the argument comes in x2.
    macro_rules! park {
        ($name:ident, $impl:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() {
                core::arch::naked_asm!(
                    "stp x29, x30, [sp, #-16]!",
                    "mov x0, x2",
                    "bl {imp}",
                    "ldp x29, x30, [sp], #16",
                    "cbnz x0, 2f",
                    "ret",
                    "2:",
                    "sub sp, sp, #32",
                    "str x0, [sp]",
                    "stp x30, x29, [sp, #8]",
                    "mov x0, sp",
                    "bl {raise}",
                    "brk #1",
                    imp = sym $impl,
                    raise = sym super::raise_entry,
                )
            }
        };
    }

    park!(dovy_rt_sleep, crate::fiber::sleep);
    park!(dovy_rt_fiber_wait, crate::fiber::fiber_wait);
    park!(dovy_rt_monitor_wait, crate::fiber::monitor_wait);
    park!(dovy_rt_check_cancelled, crate::fiber::check_cancelled);

    /// Continue at `handler` with these stack and frame pointers and the
    /// failure in the first payload register (x0).
    #[unsafe(naked)]
    pub unsafe extern "C" fn land(handler: usize, sp: usize, fp: usize, failure: *mut u8) -> ! {
        core::arch::naked_asm!("mov sp, x1", "mov x29, x2", "mov x16, x0", "mov x0, x3", "mov x1, xzr", "br x16")
    }
}
