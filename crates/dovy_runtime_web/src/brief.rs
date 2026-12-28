// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The text of a failure in a program with no heap (`freestanding`, chapter
//! 23.8). The compiler proved that only such a text is ever made there, and
//! the failure ends the program, so the parts of one text have one place,
//! which is never given back: what does not fit is left out. A program that
//! makes no such text is linked without it (`dovy_cli`: `BARE` of
//! `board.rs`, and `tests/brief.rs`).

use crate::{Str, W};
use core::fmt::Write;

const ROOM: usize = 512;

/// The room, and how much of it is taken. A text starts at an even address:
/// an odd one is a short text of its own (`Str`).
#[repr(C, align(8))]
struct Room {
    bytes: [u8; ROOM],
    used: usize,
}

static mut TEXT: Room = Room { bytes: [0; ROOM], used: 0 };

/// A text being written at the end of the room.
struct Brief {
    room: &'static mut Room,
    start: usize,
}

impl Brief {
    /// A new text, or the one of `first` going on, when it is the last.
    fn after(first: Option<&Str>) -> Brief {
        let text = &raw mut TEXT;
        // SAFETY: one thread. An interrupt function that fails while a text
        // is made ends the program.
        let room = unsafe { &mut *text };
        let base = room.bytes.as_ptr() as usize;
        if let Some(s) = first {
            let at = (s.bytes().as_ptr() as usize).wrapping_sub(base);
            if at < room.used && at.is_multiple_of(8) && at + s.bytes().len() == room.used {
                return Brief { room, start: at };
            }
        }
        room.used = room.used.next_multiple_of(8).min(ROOM);
        let start = room.used;
        let mut out = Brief { room, start };
        out.add(first.map_or(b"", |s| s.bytes()));
        out
    }

    /// Adds what fits of `text`, whole characters only.
    fn add(&mut self, text: &[u8]) {
        let mut n = text.len().min(ROOM - self.room.used);
        while n > 0 && text.get(n).is_some_and(|b| b & 0xC0 == 0x80) {
            n -= 1;
        }
        // Not `copy_from_slice`, which brings in the text of its own failure.
        for (to, from) in self.room.bytes.iter_mut().skip(self.room.used).zip(text.iter().take(n)) {
            *to = *from;
        }
        self.room.used += n;
    }

    fn put(self, out: W) {
        let len = self.room.used - self.start;
        let word = self.room.bytes.as_ptr() as usize + self.start;
        crate::put(out, if len == 0 { 0 } else { word as W }, len);
    }
}

impl Write for Brief {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.add(s.as_bytes());
        Ok(())
    }
}

fn joined(out: W, parts: &[W]) {
    let mut text = Brief::after(Some(Str::at(parts[0])));
    for p in &parts[1..] {
        text.add(Str::at(*p).bytes());
    }
    text.put(out);
}

fn written(out: W, value: core::fmt::Arguments) {
    let mut text = Brief::after(None);
    let _ = text.write_fmt(value);
    text.put(out);
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_concat(out: W, a: W, b: W) {
    joined(out, &[a, b])
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_concat3(out: W, a: W, b: W, c: W) {
    joined(out, &[a, b, c])
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_concat4(out: W, a: W, b: W, c: W, d: W) {
    joined(out, &[a, b, c, d])
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_fmt_i64(out: W, v: i64) {
    written(out, format_args!("{v}"))
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_fmt_u64(out: W, v: u64) {
    written(out, format_args!("{v}"))
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_fmt_f64(out: W, v: f64) {
    written(out, format_args!("{v}"))
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_fmt_f32(out: W, v: f32) {
    written(out, format_args!("{v}"))
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_fmt_bool(out: W, v: u8) {
    written(out, format_args!("{}", if v != 0 { "true" } else { "false" }))
}

#[unsafe(no_mangle)]
pub extern "C" fn __wrap_dovy_rt_fmt_char(out: W, v: u32) {
    written(out, format_args!("{}", char::from_u32(v).unwrap_or(char::REPLACEMENT_CHARACTER)))
}
