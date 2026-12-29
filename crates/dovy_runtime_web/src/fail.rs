// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Failures (chapter 9.6), as in the native runtime (`unwind.rs`). A page
//! gives no frames to walk: a failure collects its trace on its way out,
//! each function it passes through adding where it called
//! (`dovy_rt_passed`).

use crate::rc::{ATOMIC, Header, TypeInfo};
use crate::{FAILURE_STATUS, Str, W, bytes_at, fiber, host, new_str, rc};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// A failure block: the layout of the prelude's `Failure`, whose getters
/// read it through `dovy_rt_failure_text`.
#[repr(C)]
struct Failure {
    header: Header,
    text: Option<Box<Text>>,
    cancel: u64,
    /// The next older failure of a sibling task attached to this one.
    also: W,
    /// Bit 0: its owner raises it itself, so a task's drop does not. Bit 1:
    /// its trace is whole ([`seal`]).
    flags: u64,
}

struct Text {
    message: Vec<u8>,
    frames: Vec<Frame>,
    /// Frames past [`MAX_FRAMES`] were left out.
    more: bool,
    /// The failures of the `close()`s this one passed through.
    suppressed: Vec<u8>,
}

/// A line of a trace.
struct Frame {
    name: &'static [u8],
    /// The file, or `file:line` with `line` 0.
    file: &'static [u8],
    line: u32,
}

/// As in the native runtime.
const MAX_FRAMES: usize = 64;
const PRELUDE: &[u8] = b"<prelude>";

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
    fn message(&self) -> &[u8] {
        self.text.as_ref().map_or(&[], |t| &t.message)
    }

    /// The trace, a line for each frame, then what was suppressed.
    fn trace(&self, out: &mut Vec<u8>) {
        let Some(text) = &self.text else { return };
        // The prelude's code is left out when the program's called it.
        let own = |f: &&Frame| !f.file.starts_with(PRELUDE);
        let any = text.frames.iter().any(|f| own(&f));
        let shown = || text.frames.iter().filter(|f| !any || own(f));
        let width = shown().map(|f| f.name.len()).max().unwrap_or(0);
        for f in shown() {
            out.extend_from_slice(b"  at ");
            out.extend_from_slice(f.name);
            if width > 0 {
                out.resize(out.len() + width + 2 - f.name.len(), b' ');
            }
            out.extend_from_slice(f.file);
            if f.line > 0 {
                out.push(b':');
                let mut digits = [0; 10];
                let (mut at, mut n) = (digits.len(), f.line);
                while n > 0 {
                    at -= 1;
                    digits[at] = b'0' + (n % 10) as u8;
                    n /= 10;
                }
                out.extend_from_slice(&digits[at..]);
            }
            out.push(b'\n');
        }
        if text.more {
            out.extend_from_slice(b"  ... more frames\n");
        }
        out.extend_from_slice(&text.suppressed);
    }

    /// The message, a line break, then the trace.
    fn whole(&self) -> Vec<u8> {
        let mut out = [self.message(), b"\n"].concat();
        self.trace(&mut out);
        out
    }
}

pub fn new_failure(message: &[u8]) -> W {
    failed_at(message, b"", 0)
}

/// A failure made at `site` (`file:line`) in the function called `name`, a
/// C string or null.
fn failed_at(message: &[u8], site: &'static [u8], name: W) -> W {
    let mut frames = Vec::new();
    if !site.is_empty() {
        frames.push(Frame { name: c_text(name), file: site, line: 0 });
    }
    let text = Text { message: message.to_vec(), frames, more: false, suppressed: Vec::new() };
    let b = crate::dovy_rt_alloc(size_of::<Failure>() as W, 8);
    // SAFETY: a fresh block of the right size.
    unsafe {
        (b as usize as *mut Failure).write(Failure {
            header: Header { count: 1 | ATOMIC, info: &raw const FAILURE_INFO as usize as W },
            text: Some(Box::new(text)),
            cancel: 0,
            also: 0,
            flags: 0,
        });
    }
    b
}

/// The constant C string at `p`; empty for null.
fn c_text(p: W) -> &'static [u8] {
    // Boards are given a frame, as the native runtime is.
    if p == 0 || !cfg!(target_family = "wasm") {
        return b"";
    }
    // SAFETY: the compiler passes a constant that ends in a zero byte.
    unsafe { core::ffi::CStr::from_ptr(p as usize as *const _).to_bytes() }
}

/// A failure leaves a call made at `file:line` of the function `name`, both
/// constant C strings.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_passed(f: W, name: W, file: W, line: u32) {
    let f = failure(f);
    if f.flags & 2 != 0 {
        return;
    }
    let Some(text) = &mut f.text else { return };
    if text.frames.len() == MAX_FRAMES {
        text.more = true;
    } else {
        text.frames.push(Frame { name: c_text(name), file: c_text(file), line });
    }
}

/// `f`, or no failure, has left its fiber: a trace is of that one alone,
/// whoever is given the failure after it.
pub fn seal(f: W) {
    if f != 0 {
        failure(f).flags |= 2;
    }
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
    failure(f).flags |= 3;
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
    let mut text = [PREFIX, &failure(f).whole()].concat();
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
pub extern "C" fn dovy_rt_fail_value(message: W, site: W, len: i64, name: W, _index: u32) -> W {
    failed_at(Str::at(message).bytes(), bytes_at(site, len), name)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_trap_value(kind: u32, site: W, len: i64, name: W, _index: u32) -> W {
    failed_at(trap_text(kind), bytes_at(site, len), name)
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
    host::write(2, &failure(f).whole());
    rc::dovy_rt_release(f);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_suppress(first: W, second: W) {
    if let Some(text) = &mut failure(first).text {
        text.suppressed.extend_from_slice(b"suppressed: failure in close(): ");
        text.suppressed.extend_from_slice(&failure(second).whole());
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
    seal(f);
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
        failure(f).trace(&mut text);
        also_text(f, &mut text);
    }
    let text = text.strip_suffix(b"\n").unwrap_or(&text);
    new_str(out, text.len(), |b| b.copy_from_slice(text));
}
