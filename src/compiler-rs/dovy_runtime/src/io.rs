// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Console input. Reads block, so they run on the scheduler's I/O threads
//! while the reading fiber is parked (`fiber::offload`).

use crate::{Str, fiber, sys};

const BUFFER: usize = 16 * 1024;

/// The standard input's buffer. Only an I/O thread holding `LOCK` uses it.
struct Stdin {
    data: [u8; BUFFER],
    start: usize,
    end: usize,
    eof: bool,
}

// SAFETY (for both): set by `init` before any other thread exists; `STDIN`
// is used only with `LOCK` held.
static mut LOCK: *mut u8 = core::ptr::null_mut();
static mut STDIN: Stdin = Stdin { data: [0; BUFFER], start: 0, end: 0, eof: false };

pub fn init() {
    // SAFETY: one thread so far.
    unsafe { LOCK = sys::lock_new() };
}

/// A line being read: bytes in a growing `malloc` buffer.
struct Line {
    bytes: *mut u8,
    len: usize,
    cap: usize,
    got: bool,
}

impl Line {
    fn push(&mut self, more: &[u8]) {
        if self.len + more.len() > self.cap {
            self.cap = (self.cap * 2).max(self.len + more.len()).max(64);
            // SAFETY: `bytes` is null or from `sys::alloc`.
            self.bytes =
                unsafe { if self.bytes.is_null() { sys::alloc(self.cap) } else { sys::realloc(self.bytes, self.cap) } };
        }
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.bytes.add(self.len), more.len()) };
        self.len += more.len();
    }
}

/// Read one line on an I/O thread.
fn read_line_job(arg: *mut u8) {
    let line = arg.cast::<Line>();
    // SAFETY: `LOCK` guards `STDIN`; `line` is the parked fiber's.
    unsafe {
        sys::lock(LOCK);
        let s = &mut *(&raw mut STDIN);
        loop {
            if s.start == s.end {
                if s.eof {
                    break;
                }
                s.start = 0;
                s.end = sys::read_stdin(&mut s.data);
                if s.end == 0 {
                    s.eof = true;
                    break;
                }
            }
            (*line).got = true;
            let avail = &s.data[s.start..s.end];
            if let Some(i) = avail.iter().position(|&b| b == b'\n') {
                (*line).push(&avail[..i]);
                s.start += i + 1;
                break;
            }
            (*line).push(avail);
            s.start = s.end;
        }
        sys::unlock(LOCK);
    }
}

/// `readLine()`: the next line of the standard input without its line
/// ending, in `out`; 0 at the end of the input. Invalid UTF-8 becomes
/// U+FFFD.
///
/// # Safety
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_read_line(out: *mut Str) -> u8 {
    use crate::record::CONSOLE;
    if crate::record::on()
        && let Some((status, text)) = crate::record::system_replayed(CONSOLE, 0, b"", b"", false)
    {
        if status != 0 {
            return 0;
        }
        // SAFETY: guaranteed by the caller.
        unsafe { out.write(crate::new_str(text.len(), |dst| dst.copy_from_slice(text))) };
        return 1;
    }
    let mut line = Line { bytes: core::ptr::null_mut(), len: 0, cap: 0, got: false };
    fiber::offload(read_line_job, (&raw mut line).cast(), true);
    if !line.got {
        crate::record::system_recorded(CONSOLE, 0, b"", b"", false, 1, b"");
        return 0;
    }
    // SAFETY: `bytes` holds `len` bytes when not null.
    let mut bytes: &[u8] =
        if line.bytes.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(line.bytes, line.len) } };
    if let Some(b) = bytes.strip_suffix(b"\r") {
        bytes = b;
    }
    let len: usize = bytes.utf8_chunks().map(|c| c.valid().len() + if c.invalid().is_empty() { 0 } else { 3 }).sum();
    let s = crate::new_str(len, |dst| {
        let mut at = 0;
        for c in bytes.utf8_chunks() {
            dst[at..at + c.valid().len()].copy_from_slice(c.valid().as_bytes());
            at += c.valid().len();
            if !c.invalid().is_empty() {
                dst[at..at + 3].copy_from_slice("\u{FFFD}".as_bytes());
                at += 3;
            }
        }
    });
    if !line.bytes.is_null() {
        // SAFETY: from `sys::alloc`, and no longer used.
        unsafe { sys::dealloc(line.bytes) };
    }
    crate::record::system_recorded(CONSOLE, 0, b"", b"", false, 0, s.bytes());
    // SAFETY: guaranteed by the caller.
    unsafe { out.write(s) };
    1
}
