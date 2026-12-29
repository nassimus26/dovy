// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Failures (chapter 9.6), as in the native runtime (`unwind.rs`). A page
//! gives no frames to walk, so the trace of a failure is the place it
//! happened.

use crate::rc::{ATOMIC, Header, TypeInfo};
use crate::{FAILURE_STATUS, Str, W, bytes_at, fiber, host, new_str, rc};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// A failure block: the layout of the prelude's `Failure`, whose getters
/// read it through `dovy_rt_failure_text`.
#[repr(C)]
struct Failure {
    header: Header,
    /// `failure: `, the message, a line break, then the trace.
    text: Option<Box<Vec<u8>>>,
    message_len: usize,
    cancel: u64,
    /// The next older failure of a sibling task attached to this one.
    also: W,
    /// Bit 0: its owner raises it itself, so a task's drop does not.
    flags: u64,
}

const PREFIX: &[u8] = b"failure: ";

extern "C" fn drop_failure(f: W, _: W, _: i64) {
    let f = failure(f);
    drop(f.text.take());
    rc::dovy_rt_release(f.also);
}

static FAILURE_INFO: TypeInfo = TypeInfo {
    drop: Some(drop_failure),
    drop_high: 0,
    trace: None,
    trace_high: 0,
    flags: 0,
    close: None,
    close_high: 0,
    parent: 0,
    parent_high: 0,
};

fn failure(f: W) -> &'static mut Failure {
    // SAFETY: a failure block; no two of these are used at once.
    unsafe { &mut *(f as usize as *mut Failure) }
}

impl Failure {
    fn text(&self) -> &[u8] {
        self.text.as_ref().map_or(&[], |t| t)
    }

    fn message(&self) -> &[u8] {
        &self.text()[PREFIX.len()..PREFIX.len() + self.message_len]
    }
}

pub fn new_failure(message: &[u8]) -> W {
    failed_at(message, b"")
}

fn failed_at(message: &[u8], site: &[u8]) -> W {
    let mut parts: Vec<u8> = Vec::with_capacity(PREFIX.len() + message.len() + site.len() + 8);
    for p in [PREFIX, message, b"\n"] {
        parts.extend_from_slice(p);
    }
    if !site.is_empty() {
        for p in [b"  at ", site, b"\n"] {
            parts.extend_from_slice(p);
        }
    }
    let b = crate::dovy_rt_alloc(size_of::<Failure>() as W, 8);
    // SAFETY: a fresh block of the right size.
    unsafe {
        (b as usize as *mut Failure).write(Failure {
            header: Header { count: 1 | ATOMIC, info: &raw const FAILURE_INFO as usize as W },
            text: Some(Box::new(parts)),
            message_len: message.len(),
            cancel: 0,
            also: 0,
            flags: 0,
        });
    }
    b
}

/// A failure of the runtime itself.
pub fn fail_plain(message: &[u8]) -> ! {
    for t in [PREFIX, message, b"\n"] {
        host::write(2, t);
    }
    host::exit(FAILURE_STATUS)
}

pub fn cancellation(reason: u64) -> W {
    let f = new_failure(if reason >= fiber::TASK_FAILED { b"cancelled" } else { b"timed out" });
    failure(f).cancel = reason;
    f
}

pub fn cancel_reason(f: W) -> u64 {
    failure(f).cancel
}

pub fn mark_owned(f: W) {
    failure(f).flags |= 1;
}

/// Attach a sibling's later failure (borrowed) to `first`.
pub fn attach(first: W, second: W) {
    let copy = new_failure(failure(second).message());
    failure(second).flags |= 1;
    failure(copy).also = core::mem::replace(&mut failure(first).also, copy);
}

/// The failures attached to `f`, oldest first, a line each.
fn also_text(f: W, out: &mut Vec<u8>) {
    let mut items = Vec::new();
    let mut a = failure(f).also;
    while a != 0 {
        items.push(a);
        a = failure(a).also;
    }
    for a in items.into_iter().rev() {
        for p in [b"also failed in a sibling task: ", failure(a).message(), b"\n"] {
            out.extend_from_slice(p);
        }
    }
}

/// Print a failure nothing handled, and end the program.
fn uncaught(f: W) -> ! {
    let mut text = failure(f).text().to_vec();
    also_text(f, &mut text);
    host::write(2, &text);
    host::exit(FAILURE_STATUS)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_uncaught(f: W) -> ! {
    uncaught(f)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_callback_failed(f: W) -> ! {
    host::write(2, b"a Dovy function called from C or the page failed, and a failure cannot return into it\n");
    uncaught(f)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stack_overflow(_: W) -> ! {
    fail_plain(b"stack overflow")
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fail_value(message: W, site: W, len: i64, _fp: W, _index: u32) -> W {
    failed_at(Str::at(message).bytes(), bytes_at(site, len))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_trap_value(kind: u32, site: W, len: i64, _fp: W, _index: u32) -> W {
    failed_at(trap_text(kind), bytes_at(site, len))
}

/// What a failed check says, by its `dovy_mir::TrapKind`.
pub fn trap_text(kind: u32) -> &'static [u8] {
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

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_is_timeout(f: W, id: i64) -> u8 {
    u8::from(failure(f).cancel == id as u64)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_close_failed(f: W) {
    host::write(2, b"failure in close(), and the cleanup goes on: ");
    host::write(2, &failure(f).text()[PREFIX.len()..]);
    rc::dovy_rt_release(f);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_suppress(first: W, second: W) {
    if let Some(text) = &mut failure(first).text {
        text.extend_from_slice(b"suppressed: failure in close(): ");
        text.extend_from_slice(&failure(second).text()[PREFIX.len()..]);
    }
    rc::dovy_rt_release(second);
}

/// The failure of a finished task, retained, or null; its slot's low bit
/// says that somebody saw it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_task_failure(slot: W) -> W {
    let slot = slot as usize as *mut u64;
    // SAFETY: a task's failure slot, which its owner reads.
    let f = unsafe {
        let f = *slot & !1;
        if f != 0 {
            *slot |= 1;
        }
        f
    };
    rc::dovy_rt_retain(f);
    fiber::seen_by_owner(f)
}

/// Release a finished task's failure. One nobody awaited ends the program,
/// unless it is a cancellation or its owner raises it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_task_drop_failure(slot: W) {
    // SAFETY: the failure slot of a task being dropped.
    let word = unsafe { *(slot as usize as *const u64) };
    let f = word & !1;
    if f == 0 {
        return;
    }
    if word & 1 == 0 && failure(f).cancel == 0 && failure(f).flags & 1 == 0 {
        uncaught(f);
    }
    rc::dovy_rt_release(f);
}

/// `failure.message` (`part` 0) and `failure.trace` (1).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_failure_text(f: W, part: u32, out: W) {
    let mut text = Vec::new();
    if part == 0 {
        text.extend_from_slice(failure(f).message());
    } else {
        text.extend_from_slice(&failure(f).text()[PREFIX.len() + failure(f).message_len + 1..]);
        also_text(f, &mut text);
    }
    let text = text.strip_suffix(b"\n").unwrap_or(&text);
    new_str(out, text.len(), |b| b.copy_from_slice(text));
}
