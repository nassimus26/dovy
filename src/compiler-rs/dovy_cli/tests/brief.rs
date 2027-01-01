// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The text of a failure in a program with no heap (chapter 23.8), made by
//! `brief.rs` of the runtime for microcontrollers. That runtime has no tests
//! of its own: the file is compiled here with the little it uses.

#[path = "../../dovy_runtime_web/src/brief.rs"]
mod brief;

use brief::*;

type W = u64;

/// A string, as the runtime lays it out; none here is a short one.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Str {
    word: W,
    len: i64,
}

impl Str {
    fn at<'a>(s: W) -> &'a Str {
        // SAFETY: the test passes the address of a string.
        unsafe { &*(s as usize as *const Str) }
    }

    fn bytes(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        assert_eq!(self.word & 1, 0);
        // SAFETY: the bytes of a string that is not short.
        unsafe { std::slice::from_raw_parts(self.word as usize as *const u8, self.len as usize) }
    }
}

fn put(out: W, word: W, len: usize) {
    // SAFETY: the test passes a place for a string.
    unsafe { (out as usize as *mut Str).write(Str { word, len: len as i64 }) }
}

/// A place for a string, for good.
fn place() -> W {
    std::ptr::from_mut(Box::leak(Box::new(Str::default()))) as usize as W
}

/// `text`, at an even address.
fn string(text: &str) -> W {
    let words = Box::leak(vec![0u64; text.len() / 8 + 1].into_boxed_slice());
    for (i, b) in text.bytes().enumerate() {
        words[i / 8] |= u64::from(b) << (i % 8 * 8);
    }
    let out = place();
    put(out, words.as_ptr() as usize as W, text.len());
    out
}

fn text(s: W) -> &'static str {
    let s: &'static Str = Str::at(s);
    std::str::from_utf8(s.bytes()).unwrap()
}

// One test: the place of the text is the program's.
#[test]
fn the_text_of_a_failure_needs_no_heap() {
    let (x, n, all, more) = (place(), place(), place(), place());
    __wrap_dovy_rt_fmt_f64(x, 2.5);
    __wrap_dovy_rt_fmt_i64(n, -70000);
    __wrap_dovy_rt_concat4(all, string("`f` requires `x < n`: x is "), x, string(", n is "), n);
    assert_eq!(text(all), "`f` requires `x < n`: x is 2.5, n is -70000");
    // The last text goes on where it is.
    __wrap_dovy_rt_concat(more, all, string(" here"));
    assert_eq!(text(more), "`f` requires `x < n`: x is 2.5, n is -70000 here");
    assert_eq!(text(more).as_ptr(), text(all).as_ptr());
    let (yes, letter) = (place(), place());
    __wrap_dovy_rt_fmt_bool(yes, 1);
    __wrap_dovy_rt_fmt_char(letter, 'é' as u32);
    assert_eq!((text(yes), text(letter)), ("true", "é"));
    // The parts are as they were.
    assert_eq!((text(x), text(n)), ("2.5", "-70000"));
    // What does not fit is left out, whole characters only.
    __wrap_dovy_rt_concat3(all, string("a"), string(&"é".repeat(400)), string("b"));
    assert!(text(all).starts_with("aéé") && text(all).len() > 300, "{}", text(all));
    __wrap_dovy_rt_fmt_f32(x, 0.25);
    __wrap_dovy_rt_fmt_u64(n, 77);
    assert_eq!((text(x).len() <= 1, text(n).len() <= 1), (true, true));
}
