// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Failures (chapter 9.6): a failure goes up the fiber's calls, running
//! the cleanups of every frame, and fails its task.
//!
//! A failure is a counted block holding its text: the message and the
//! stack trace, formatted where it happened, since the frames are gone
//! once it is handled. Nothing unwinds: compiled code of both backends
//! returns a failure from each Dovy function as its first result, and each
//! caller tests it and goes to its handler, or returns it in turn
//! (chapter 21.8). The runtime makes failures (`dovy_rt_fail_value`,
//! `dovy_rt_trap_value`) and gives them back from the functions that park
//! (`dovy_rt_sleep_value` and the others). A failure that reaches the end
//! of Dovy code (`main` returning to the runtime) is printed, and the
//! program exits with a failure status.

use core::sync::atomic::{AtomicPtr, Ordering};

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
    /// Failures of sibling tasks that came after this one (chapter 11.3),
    /// newest first: failure blocks chained by this same field.
    also: AtomicPtr<u8>,
    /// Bit 0: the first failure of a call's tasks, which its owner raises
    /// itself, so a task's drop never reports it.
    flags: u64,
}

const PREFIX: &[u8] = b"failure: ";

unsafe extern "C" fn drop_failure(h: *mut Header, _list: *mut crate::cycles::Blocks, _depth: usize) {
    // SAFETY: `h` is a failure block, whose text came from `sys::alloc`.
    unsafe {
        let f = h.cast::<Failure>();
        if !(*f).text.is_null() {
            sys::dealloc((*f).text);
        }
        crate::dovy_rt_release((*f).also.load(Ordering::Acquire));
    }
}

static FAILURE_INFO: TypeInfo =
    TypeInfo { drop: Some(drop_failure), trace: None, flags: 0, close: None, parent: core::ptr::null() };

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

/// Where a failure happened: its site, the address the code that made it
/// returns to (0 when unknown), which names the functions inlined there,
/// and the frame pointer and index of the failing function.
type At<'a> = (&'a [u8], usize, usize, u32);

/// A new failure: `failure: message`, then the stack trace from the frame
/// of `function`, whose frame pointer is `fp`, when `at` gives them with
/// the failure's site.
fn new_failure(message: &[u8], at: Option<At<'_>>) -> *mut u8 {
    let mut text = Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 };
    text.push(PREFIX);
    text.push(message);
    text.push(b"\n");
    if let Some((site, pc, fp, function)) = at {
        trace::print(site, pc, fp, function as usize, &mut |b| text.push(b));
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
            also: AtomicPtr::new(core::ptr::null_mut()),
            flags: 0,
        });
    }
    block
}

/// The failure of a cancelled fiber: `timed out` for a timeout, with the
/// timer's number, or `cancelled`.
pub fn cancellation(reason: u64) -> *mut u8 {
    let message: &[u8] = if reason >= crate::fiber::TASK_FAILED { b"cancelled" } else { b"timed out" };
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

/// Print a failure nothing handled, and end the program.
pub(crate) fn uncaught(failure: *mut u8) -> ! {
    // SAFETY: `failure` is a failure block.
    unsafe {
        let f = failure.cast::<Failure>();
        sys::write_stderr(core::slice::from_raw_parts((*f).text, (*f).len));
        let mut also = Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 };
        also_text(f, &mut also);
        if also.len > 0 {
            sys::write_stderr(core::slice::from_raw_parts(also.ptr, also.len));
        }
    }
    crate::flight::ended();
    sys::exit(FAILURE_STATUS)
}

/// The failures attached to `f`, oldest first, one `also failed: ` line
/// each with its message.
///
/// # Safety
/// `f` must be a failure block.
unsafe fn also_text(f: *mut Failure, out: &mut Buf) {
    // SAFETY: guaranteed by the caller; attached failures are never
    // detached before `f` dies.
    unsafe {
        let mut items = alloc_free_list();
        let mut a = (*f).also.load(Ordering::Acquire).cast::<Failure>();
        while !a.is_null() {
            items.push(a);
            a = (*a).also.load(Ordering::Acquire).cast();
        }
        for a in items.iter().rev() {
            out.push(b"also failed in a sibling task: ");
            let t = core::slice::from_raw_parts((*a).text, (*a).len);
            let start = PREFIX.len().min(t.len());
            let end = (start + (*a).message_len).min(t.len());
            out.push(&t[start..end]);
            out.push(b"\n");
        }
        if !items.buf.ptr.is_null() {
            sys::dealloc(items.buf.ptr);
        }
    }
}

/// A small list of failure pointers outside the counted heap.
struct Items {
    buf: Buf,
}

impl Items {
    fn push(&mut self, f: *mut Failure) {
        self.buf.push(&(f as usize).to_ne_bytes());
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = *mut Failure> + '_ {
        let n = self.buf.len / core::mem::size_of::<usize>();
        (0..n).map(move |i| {
            let mut w = [0u8; core::mem::size_of::<usize>()];
            // SAFETY: `i` is below the number of words pushed.
            let src = unsafe { core::slice::from_raw_parts(self.buf.ptr.add(i * w.len()), w.len()) };
            w.copy_from_slice(src);
            usize::from_ne_bytes(w) as *mut Failure
        })
    }
}

fn alloc_free_list() -> Items {
    Items { buf: Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 } }
}

/// Why a failure is a cancellation (a timer's number, `CANCELLED` or
/// `SIBLING_FAILED`), or 0 for a real failure.
pub fn cancel_reason(failure: *mut u8) -> u64 {
    // SAFETY: a failure block.
    unsafe { (*failure.cast::<Failure>()).cancel }
}

/// Mark `failure` as the first failure of a call's tasks: its owner
/// raises it, so the task's drop does not report it.
pub fn mark_owned(failure: *mut u8) {
    // SAFETY: a failure block; only fibers holding `LOCK` set flags.
    unsafe { (*failure.cast::<Failure>()).flags |= 1 };
}

/// Attach a sibling's later failure `second` (borrowed) to `first`, as
/// a copy of its message. Called with the scheduler's lock held.
pub fn attach(first: *mut u8, second: *mut u8) {
    // SAFETY: failure blocks; `also` only grows, under the scheduler's lock.
    unsafe {
        let s = second.cast::<Failure>();
        let t = core::slice::from_raw_parts((*s).text, (*s).len);
        let start = PREFIX.len().min(t.len());
        let end = (start + (*s).message_len).min(t.len());
        let copy = new_failure(&t[start..end], None);
        let f = first.cast::<Failure>();
        let c = copy.cast::<Failure>();
        (*c).also.store((*f).also.load(Ordering::Acquire), Ordering::Release);
        (*f).also.store(copy, Ordering::Release);
        (*s).flags |= 1;
    }
}

/// `fail(message)`: the failure, which the caller raises.
/// `dovy_rt_fail_value(message, site, len, fp, index)` adds the address it
/// returns to, where the trace table names the functions inlined there.
///
/// # Safety
/// `message` must be a string, `site` `len` readable bytes and `fp` the
/// frame pointer of function `index` of the trace table.
unsafe extern "C" fn fail_value(
    message: *const Str,
    site: *const u8,
    len: usize,
    fp: usize,
    index: u32,
    pc: usize,
) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let site = core::slice::from_raw_parts(site, len);
        new_failure((*message).bytes(), Some((site, pc, fp, index)))
    }
}

/// A failed check: the failure, which the caller raises.
/// `dovy_rt_trap_value(kind, site, len, fp, index)`, as for `fail_value`.
///
/// # Safety
/// As for `fail_value`.
unsafe extern "C" fn trap_value(kind: u32, site: *const u8, len: usize, fp: usize, index: u32, pc: usize) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let site = core::slice::from_raw_parts(site, len);
        new_failure(trap_message(kind), Some((site, pc, fp, index)))
    }
}

/// The entries of `fail_value` and `trap_value`: they pass the return
/// address as a sixth argument.
mod value_entries {
    #[cfg(all(target_arch = "x86_64", not(windows)))]
    macro_rules! with_pc {
        ($name:ident, $entry:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() {
                core::arch::naked_asm!("mov r9, [rsp]", "jmp {entry}", entry = sym $entry)
            }
        };
    }

    // Win64 passes the fifth argument and on on the stack, above the
    // caller's 32 bytes of shadow space, and the caller made room for five:
    // the entry calls with a frame of its own, the fifth argument and the
    // return address as the fifth and sixth.
    #[cfg(all(target_arch = "x86_64", windows))]
    macro_rules! with_pc {
        ($name:ident, $entry:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() {
                core::arch::naked_asm!(
                    "sub rsp, 56",
                    "mov rax, [rsp + 96]",
                    "mov [rsp + 32], rax",
                    "mov rax, [rsp + 56]",
                    "mov [rsp + 40], rax",
                    "call {entry}",
                    "add rsp, 56",
                    "ret",
                    entry = sym $entry
                )
            }
        };
    }

    #[cfg(target_arch = "aarch64")]
    macro_rules! with_pc {
        ($name:ident, $entry:path) => {
            #[unsafe(naked)]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name() {
                core::arch::naked_asm!("mov x5, x30", "b {entry}", entry = sym $entry)
            }
        };
    }

    // Elsewhere the return address is not passed: the trace leaves out the
    // functions inlined where the failure happened.
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    macro_rules! with_pc {
        ($name:ident, $entry:path) => {
            /// # Safety
            /// As for the function it calls.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name(a: usize, b: *const u8, c: usize, d: usize, e: u32) -> *mut u8 {
                // SAFETY: guaranteed by the caller.
                unsafe { $entry(a as _, b, c, d, e, 0) }
            }
        };
    }

    with_pc!(dovy_rt_fail_value, super::fail_value);
    with_pc!(dovy_rt_trap_value, super::trap_value);
}

/// A failure that reached the end of Dovy code: print it and end the
/// program.
///
/// # Safety
/// `failure` must be a failure block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_uncaught(failure: *mut u8) -> ! {
    uncaught(failure)
}

/// `sleep`: a failure, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sleep_value(nanos: usize) -> *mut u8 {
    crate::fiber::sleep(nanos)
}

/// `await`: a failure, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_wait_value(fiber: usize) -> *mut u8 {
    crate::fiber::fiber_wait(fiber)
}

/// The wait for a task at the end of the block that started it, or as
/// that block is left early: a failure, or null (chapter 11.3).
///
/// # Safety
/// `task` must be null or a task block, whose fiber is at `fiber_at`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_task_wait_value(task: *mut u8, fiber_at: usize) -> *mut u8 {
    if task.is_null() {
        return crate::fiber::task_end_wait(0);
    }
    // A task something else also holds, such as a list it was added to,
    // is waited for when that lets go of it: only the last holder waits.
    // SAFETY: guaranteed by the caller; the count word is read atomically.
    let count = unsafe { core::sync::atomic::AtomicU64::from_ptr(task.cast::<u64>()).load(Ordering::Acquire) };
    if count & crate::STRONG > 1 {
        return crate::fiber::task_end_wait(0);
    }
    // SAFETY: guaranteed by the caller.
    let f = unsafe { *task.add(fiber_at).cast::<usize>() };
    crate::fiber::task_end_wait(f)
}

/// `waitUntil`: a failure, or null.
///
/// # Safety
/// As for `fiber::monitor_wait`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_wait_value(obj: usize, key: u64) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::fiber::monitor_wait(obj, key, false) }
}

/// `waitUntil` parking again after checking its condition once more: a
/// failure, or null.
///
/// # Safety
/// As for `fiber::monitor_wait`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_rewait_value(obj: usize, key: u64) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::fiber::monitor_wait(obj, key, true) }
}

/// `checkCancelled()`: a failure, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_check_cancelled_value() -> *mut u8 {
    crate::fiber::check_cancelled(0)
}

/// The message of a failed check of kind `kind` (`dovy_mir::TrapKind`).
fn trap_message(kind: u32) -> &'static [u8] {
    match kind {
        1 => b"integer overflow",
        2 => b"division by zero",
        3 => b"shift amount out of range",
        4 => b"the number does not fit in the type it is converted to: it is outside its range or has a fraction",
        5 => b"negative exponent in an integer power",
        6 => b"requirement failed",
        7 => b"assertion failed",
        8 => b"index out of range",
        _ => b"check failed",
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
        crate::fiber::seen_by_owner(f as *mut u8)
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
        let mut extra = Buf { ptr: core::ptr::null_mut(), len: 0, cap: 0 };
        if part == 1 {
            extra.push(bytes);
            also_text(f, &mut extra);
        }
        let bytes = if part == 1 { core::slice::from_raw_parts(extra.ptr, extra.len) } else { bytes };
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        out.write(crate::new_str(bytes.len(), |b| b.copy_from_slice(bytes)));
        if !extra.ptr.is_null() {
            sys::dealloc(extra.ptr);
        }
    }
}

/// Release a finished task's failure. One nobody awaited ends the program,
/// so a failure is never lost, unless it is the task's cancellation.
///
/// # Safety
/// `slot` must be a task's failure slot, the task being dropped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_task_drop_failure(slot: *mut usize) {
    // The task is gone: its owner waited for it.
    crate::effect_gone();
    // SAFETY: guaranteed by the caller.
    unsafe {
        let word = *slot;
        let f = (word & !1) as *mut u8;
        if f.is_null() {
            return;
        }
        // A task its scope cancelled ends with that cancellation, which
        // is no news to anyone.
        // A failure its owner raises itself or got attached to the first
        // one is not reported again either.
        let cancelled = (*f.cast::<Failure>()).cancel != 0 || (*f.cast::<Failure>()).flags & 1 != 0;
        if word & 1 == 0 && !cancelled {
            uncaught(f);
        }
        crate::dovy_rt_release(f);
    }
}
