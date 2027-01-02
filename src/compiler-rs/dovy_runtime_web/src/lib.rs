// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The runtime of a Dovy program in a page (chapter 23.5): the functions
//! compiled code calls (`dovy_mir::RuntimeFn`), for `wasm32-web`, and for
//! `wasm32-wasi`.
//!
//! The memory layout is that of the 64-bit targets: a stored reference is
//! 8 bytes, a string its first word and its length, a list's block a
//! header, a length, a capacity and the elements. Compiled code passes
//! every pointer as an `i64` (`dovy_codegen_llvm`: `wasm.rs`), written
//! [`W`] here, whose value is an address of the module's memory, or for a
//! string's first word the bytes of a short text.
//!
//! The same runtime serves a microcontroller with no operating system
//! (`thumbv7em-none`, chapter 23.8), whose addresses have 32 bits too: what
//! it asks of the board is in `board.rs`, in place of `host.rs`.
//!
//! There is one thread. In a page or on a board, files, sockets, processes
//! and the environment do not exist: `fs` answers that they are not
//! supported. Built for `wasm32-wasi`, it has files, arguments, the
//! environment and the standard input from WASI (`wasi.rs`).

#![no_std]
// Every address of an exported function comes from compiled code, which
// says what it is.
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

#[cfg(not(target_arch = "wasm32"))]
mod blocks;
#[cfg(any(target_arch = "arm", target_arch = "riscv32"))]
mod brief;
mod fail;
mod fiber;
#[path = "../../dovy_runtime/src/half.rs"]
mod half;
mod heap;
#[cfg_attr(any(target_arch = "arm", target_arch = "riscv32"), path = "board.rs")]
mod host;
mod rc;
#[path = "../../dovy_runtime/src/search.rs"]
mod search;
#[path = "../../dovy_runtime/src/spread.rs"]
mod spread;
mod text;
#[cfg(target_os = "wasi")]
mod wasi;

#[cfg(target_arch = "wasm32")]
use heap as blocks;
use rc::{ATOMIC, BUFFERED, Header, IMMORTAL, STRONG, WEAK};
use text::copy_short;

/// A pointer as compiled code holds it.
pub type W = u64;

/// Exit status of a program that fails.
const FAILURE_STATUS: i32 = 70;

// -------------------------------------------------------------------- start

static mut EXIT_STATUS: i32 = 0;

/// What the module's `main` calls: run `entry`, the program's `main`. The
/// page stays after it, and may call the functions the program exports.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main(_argc: i32, _argv: W, entry: W) -> i32 {
    // SAFETY: `entry` is the compiler's `dovy_entry`, a host function.
    let entry: extern "C" fn() = unsafe { core::mem::transmute(entry as usize) };
    entry();
    fiber::drop_task_failure();
    // SAFETY: one thread.
    unsafe { EXIT_STATUS }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_closed(argc: i32, argv: W, entry: W) -> i32 {
    dovy_rt_main(argc, argv, entry)
}

/// The names a program built with `[profile] monitor = false` enters
/// through (chapter 20.6): nothing watches a program here.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_bare(argc: i32, argv: W, entry: W) -> i32 {
    dovy_rt_main(argc, argv, entry)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_closed_bare(argc: i32, argv: W, entry: W) -> i32 {
    dovy_rt_main(argc, argv, entry)
}

/// Set the hash keys: called once, before any code of the program.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_init() {
    let mut bytes = [0u8; 48];
    #[cfg(target_arch = "wasm32")]
    host::random(&mut bytes);
    // A microcontroller has nothing random that every one of them shares:
    // its hashes are the same each time.
    #[cfg(not(target_arch = "wasm32"))]
    bytes.iter_mut().zip(1u8..).for_each(|(b, i)| *b = i.wrapping_mul(0x9d) ^ 0x5a);
    for (i, b) in bytes.chunks_exact(8).take(4).enumerate() {
        // Odd, so that no key multiplies a hash to zero.
        // SAFETY: one thread.
        unsafe { dovy_rt_hash_keys[i] = u64::from_le_bytes(b.try_into().unwrap()) | 1 };
    }
    // The one that multiplies integers spreads consecutive ones evenly.
    let random = [32, 40].map(|i| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap()));
    // SAFETY: one thread.
    unsafe { dovy_rt_hash_keys[1] = spread::even_multiplier(key(1), random) };
}

/// `main` is over; the page is not, so nothing is left to it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_end() {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_effect_new() {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_set_exit_status(code: i64) {
    // SAFETY: one thread.
    unsafe { EXIT_STATUS = code as i32 };
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_arg_count() -> i64 {
    #[cfg(target_os = "wasi")]
    return wasi::args().len() as i64;
    #[cfg(not(target_os = "wasi"))]
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_arg_at(out: W, _index: i64) {
    #[cfg(target_os = "wasi")]
    if let Some(a) = wasi::args().get(_index as usize) {
        return whole_text(out, a);
    }
    new_str(out, 0, |_| {});
}

/// The text `bytes`, with U+FFFD for what is not UTF-8.
#[cfg(target_os = "wasi")]
fn whole_text(out: W, bytes: &[u8]) {
    let t = alloc::string::String::from_utf8_lossy(bytes);
    new_str(out, t.len(), |b| b.copy_from_slice(t.as_bytes()));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_read_line(out: W) -> u8 {
    #[cfg(target_os = "wasi")]
    if let Some(l) = wasi::line() {
        whole_text(out, l.strip_suffix(b"\r").unwrap_or(&l));
        return 1;
    }
    new_str(out, 0, |_| {});
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread_enter() -> u8 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread_leave() {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread() -> i64 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread_join(_: i64) -> u8 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_dedicated_enter() -> u8 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_dedicated_leave() {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sim_enter(_: i64, _: i64) -> u8 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sim_leave() {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_cover(_: i64) {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_prefetch(_: W) {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_parallel(entry: W, arg: W, count: i64) {
    // SAFETY: the compiler passes a function of a block and an index.
    let entry: extern "C" fn(W, i64) = unsafe { core::mem::transmute(entry as usize) };
    for i in 0..count {
        entry(arg, i);
    }
}

// ------------------------------------------------------------------- memory

fn out_of_memory() -> ! {
    host::write(2, b"error: out of memory\n");
    host::exit(FAILURE_STATUS)
}

fn counted(b: usize) -> W {
    if b == 0 {
        out_of_memory();
    }
    // SAFETY: one thread.
    unsafe { rc::LIVE += 1 };
    b as W
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_alloc(size: W, _align: W) -> W {
    counted(if size > u32::MAX as W { 0 } else { blocks::alloc(size as usize) })
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_alloc_class(class: i64) -> W {
    counted(blocks::alloc_class(class as usize))
}

fn bytes_at<'a>(at: W, len: i64) -> &'a [u8] {
    if len <= 0 {
        return &[];
    }
    // SAFETY: compiled code passes `len` readable bytes.
    unsafe { core::slice::from_raw_parts(at as usize as *const u8, len as usize) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_copy_bytes(to: W, from: W, count: i64) {
    if count > 0 {
        // SAFETY: compiled code passes `count` bytes at both.
        unsafe { copy_short(to as usize as *mut u8, from as usize as *const u8, count as usize) };
    }
}

// ------------------------------------------------------------------ strings

/// A `String`: its first word, the address of its bytes, 16 after their
/// block's header, or the bytes themselves, up to 7, above a byte whose
/// low bit is set; then its length.
#[repr(C)]
pub struct Str {
    word: W,
    len: i64,
}

/// The most bytes a string holds in its first word.
const INLINE: usize = 7;

impl Str {
    pub fn at<'a>(s: W) -> &'a Str {
        // SAFETY: compiled code passes the address of a string.
        unsafe { &*(s as usize as *const Str) }
    }

    fn inline(&self) -> bool {
        self.word & 1 != 0
    }

    pub fn bytes(&self) -> &[u8] {
        if self.inline() {
            bytes_at((&raw const self.word as usize + 1) as W, self.len)
        } else {
            bytes_at(self.word, self.len)
        }
    }
}

fn put(out: W, word: W, len: usize) {
    // SAFETY: compiled code passes a writable place for a string.
    unsafe { (out as usize as *mut Str).write(Str { word, len: len as i64 }) }
}

/// Write to `out` a string of `len` bytes that `fill` writes.
pub fn new_str(out: W, len: usize, fill: impl FnOnce(&mut [u8])) {
    if len == 0 {
        put(out, 0, 0);
    } else if len <= INLINE {
        let mut word = [0u8; 8];
        word[0] = 1;
        fill(&mut word[1..=len]);
        put(out, u64::from_le_bytes(word), len);
    } else {
        let p = str_block(len);
        // SAFETY: a fresh block with room for `len` bytes.
        fill(unsafe { core::slice::from_raw_parts_mut(p as usize as *mut u8, len) });
        put(out, p, len);
    }
}

/// The bytes of a fresh string's block with room for `room`.
fn str_block(room: usize) -> W {
    let b = dovy_rt_alloc(16 + room as W, 8);
    // SAFETY: a fresh block.
    unsafe { (b as usize as *mut Header).write(Header { count: 1 | ATOMIC, info: 0 }) };
    b + 16
}

fn joined(out: W, parts: &[W]) {
    let len = parts.iter().map(|&p| Str::at(p).len as usize).sum();
    new_str(out, len, |buf| {
        let mut at = 0;
        for &p in parts {
            let b = Str::at(p).bytes();
            // SAFETY: the buffer holds the parts' lengths together.
            unsafe { copy_short(buf.as_mut_ptr().add(at), b.as_ptr(), b.len()) };
            at += b.len();
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_concat(out: W, a: W, b: W) {
    joined(out, &[a, b])
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_concat3(out: W, a: W, b: W, c: W) {
    joined(out, &[a, b, c])
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_concat4(out: W, a: W, b: W, c: W, d: W) {
    joined(out, &[a, b, c, d])
}

/// `s += t`: adds to the block of `a` when nothing else holds it and it
/// has room, else gives a new block with room for as much again.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_concat_grow(out: W, a: W, b: W) {
    grown(out, &[a, b])
}

/// `s += "$x,$y"`: as `dovy_rt_concat_grow`, with three texts to add, any
/// of them empty.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_concat_grow4(out: W, a: W, b: W, c: W, d: W) {
    grown(out, &[a, b, c, d])
}

/// The first of `parts` with the others added to it.
fn grown(out: W, parts: &[W]) {
    let s = Str::at(parts[0]);
    let mut at = s.len as usize;
    let len = parts.iter().map(|&p| Str::at(p).len as usize).sum::<usize>();
    if len <= INLINE {
        return joined(out, parts);
    }
    let own = at > 0 && !s.inline() && len > at;
    let alone = own && {
        let h = rc::head(s.word - 16);
        h.count & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1 && h.info == 0
    };
    let p = if alone && 16 + len <= blocks::room(s.word as usize - 16) {
        rc::dovy_rt_retain_str(s.word);
        s.word
    } else {
        let p = str_block(len + len.max(16));
        // SAFETY: a fresh block with room for all the texts.
        unsafe { copy_short(p as usize as *mut u8, s.bytes().as_ptr(), at) };
        p
    };
    for &part in &parts[1..] {
        let more = Str::at(part);
        let more = more.bytes();
        // SAFETY: the block has room for all the texts. One that is a part
        // of the same block is read before `at`, where nothing is written.
        unsafe { copy_short((p as usize + at) as *mut u8, more.as_ptr(), more.len()) };
        at += more.len();
    }
    put(out, p, len);
}

fn console(fd: i32, s: W) {
    let text = Str::at(s).bytes();
    let mut line = alloc::vec::Vec::with_capacity(text.len() + 1);
    line.extend_from_slice(text);
    line.push(b'\n');
    host::write(fd, &line);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_print(s: W) {
    console(1, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_print_error(s: W) {
    console(2, s)
}

/// A text of at most 64 bytes; writing more to it fails.
struct Short {
    buf: [u8; 64],
    len: usize,
}

impl core::fmt::Write for Short {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.buf.get_mut(self.len..self.len + s.len()).ok_or(core::fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

struct Counter(usize);

impl core::fmt::Write for Counter {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

struct Filler<'a>(&'a mut [u8], usize);

impl core::fmt::Write for Filler<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.0[self.1..self.1 + s.len()].copy_from_slice(s.as_bytes());
        self.1 += s.len();
        Ok(())
    }
}

/// The place of a string a function writes, as compiled code passes it.
type StrOut = W;

/// Write `value`'s text to the string at `out`.
fn format(out: StrOut, value: &dyn core::fmt::Display) {
    use core::fmt::Write;
    // The digits of a float take longer to find than to copy: they are
    // found once, in a buffer that holds all but the longest texts.
    let mut short = Short { buf: [0; 64], len: 0 };
    if write!(short, "{value}").is_ok() {
        let text = &short.buf[..short.len];
        return new_str(out, text.len(), |buf| buf.copy_from_slice(text));
    }
    let mut c = Counter(0);
    let _ = write!(c, "{value}");
    new_str(out, c.0, |buf| {
        let _ = write!(Filler(buf, 0), "{value}");
    });
}

fn number(out: W, v: u64, negative: bool) {
    let mut buf = [0u8; 21];
    let at = text::decimal(v, negative, &mut buf);
    new_str(out, buf.len() - at, |t| t.copy_from_slice(&buf[at..]));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_i64(out: W, v: i64) {
    number(out, v.unsigned_abs(), v < 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_u64(out: W, v: u64) {
    number(out, v, false)
}

/// The text of a number in `room`, 40 bytes of the caller's: a header
/// that is never counted, then the digits.
fn number_in(out: W, v: u64, negative: bool, room: W) {
    let mut buf = [0u8; 21];
    let at = text::decimal(v, negative, &mut buf);
    // SAFETY: a header and 24 bytes; a number takes 21 at most.
    unsafe {
        (room as usize as *mut Header).write(Header { count: IMMORTAL, info: 0 });
        copy_short((room as usize + 16) as *mut u8, buf.as_ptr().add(at), buf.len() - at);
    }
    put(out, room + 16, buf.len() - at);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_i64_in(out: W, v: i64, room: W) {
    number_in(out, v.unsigned_abs(), v < 0, room)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_u64_in(out: W, v: u64, room: W) {
    number_in(out, v, false, room)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_hex(out: W, v: u64) {
    format(out, &format_args!("{v:x}"))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_f64(out: W, v: f64) {
    format(out, &v)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_f32(out: W, v: f32) {
    format(out, &v)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_bool(out: W, v: u8) {
    let t: &[u8] = if v != 0 { b"true" } else { b"false" };
    new_str(out, t.len(), |b| b.copy_from_slice(t))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_char(out: W, v: u32) {
    let mut buf = [0u8; 4];
    let t = char::from_u32(v).unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut buf).as_bytes();
    new_str(out, t.len(), |b| b.copy_from_slice(t))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_eq(a: W, b: W) -> u8 {
    let (a, b) = (Str::at(a), Str::at(b));
    u8::from(a.len == b.len && (a.word == b.word || a.bytes() == b.bytes()))
}

fn order(o: core::cmp::Ordering) -> i32 {
    o as i8 as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_cmp(a: W, b: W) -> i32 {
    order(Str::at(a).bytes().cmp(Str::at(b).bytes()))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_count(s: W) -> i64 {
    Str::at(s).bytes().iter().filter(|&&b| b as i8 >= -0x40).count() as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_slice(out: W, s: W, start: i64, end: i64) {
    let part = &Str::at(s).bytes()[start as usize..end as usize];
    dovy_rt_str_from_bytes(out, part.as_ptr() as usize as W, part.len() as i64)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_from_bytes(out: W, bytes: W, count: i64) {
    let b = bytes_at(bytes, count);
    // SAFETY: the new string is as long as `b`.
    new_str(out, b.len(), |to| unsafe { copy_short(to.as_mut_ptr(), b.as_ptr(), b.len()) })
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_find(s: W, needle: W, from: i64) -> i64 {
    let (hay, needle) = (Str::at(s).bytes(), Str::at(needle).bytes());
    let from = from.max(0) as usize;
    if from > hay.len() {
        return -1;
    }
    if needle.is_empty() {
        return from as i64;
    }
    search::find(hay, needle, from).map_or(-1, |at| at as i64)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_has_at(s: W, part: W, at: i64) -> i64 {
    let (s, part) = (Str::at(s).bytes(), Str::at(part).bytes());
    let from = usize::try_from(at).ok().and_then(|at| s.get(at..));
    i64::from(from.is_some_and(|s| s.starts_with(part)))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_join(out: W, block: W, separator: W) {
    let parts: &[Str] = if block == 0 { &[] } else { elements::<Str>(block) };
    let between = Str::at(separator).bytes();
    let size = parts.iter().map(|p| p.len as usize).sum::<usize>() + between.len() * parts.len().saturating_sub(1);
    new_str(out, size, |buf| {
        let mut at = 0;
        for (i, p) in parts.iter().enumerate() {
            for b in [if i > 0 { between } else { &[] }, p.bytes()] {
                // SAFETY: the buffer holds the parts and what is between them.
                unsafe { copy_short(buf.as_mut_ptr().add(at), b.as_ptr(), b.len()) };
                at += b.len();
            }
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_quote_bytes(to: W, from: W, count: i64) -> i64 {
    let (to, from, n) = (to as usize as *mut u8, from as usize as *const u8, count.max(0) as usize);
    // SAFETY: compiled code passes `count` bytes, and room for two more.
    unsafe {
        *to = b'"';
        for i in 0..n {
            let b = *from.add(i);
            if b < b' ' || b == b'"' || b == b'\\' {
                return i as i64 + 1;
            }
            *to.add(i + 1) = b;
        }
        *to.add(n + 1) = b'"';
    }
    count + 2
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_int_bytes(to: W, v: i64) -> i64 {
    let mut buf = [0u8; 21];
    let at = text::decimal(v.unsigned_abs(), v < 0, &mut buf);
    let len = buf.len() - at;
    // SAFETY: compiled code passes room for 20 bytes.
    unsafe { copy_short(to as usize as *mut u8, buf.as_ptr().add(at), len) };
    len as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_turn_bytes(at: W, count: i64, by: i64) {
    if count > 0 {
        // SAFETY: compiled code passes `count` bytes.
        let bytes = unsafe { core::slice::from_raw_parts_mut(at as usize as *mut u8, count as usize) };
        let k = by.unsigned_abs() as usize;
        if by < 0 { bytes.rotate_left(k) } else { bytes.rotate_right(k) }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_cuts(s: W, needle: W) -> i64 {
    let mut n = -1;
    text::each_piece(Str::at(s).bytes(), Str::at(needle).bytes(), |_, _| n += 1);
    n
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_split_into(block: W, s: W, needle: W) -> i64 {
    if block == 0 {
        return 0;
    }
    let list = list(block);
    let hay = Str::at(s).bytes();
    let mut pieces = 0;
    text::each_piece(hay, Str::at(needle).bytes(), |start, end| {
        if list.len == pieces && list.len < list.cap {
            let at = block + LIST_HEAD as W + list.len * 16;
            dovy_rt_str_from_bytes(at, hay.as_ptr() as usize as W + start as W, (end - start) as i64);
            list.len += 1;
        }
        pieces += 1;
    });
    pieces as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_ascii_state(s: W, which: i64) -> i64 {
    if !(0..16).contains(&which) {
        // Where a run of bytes ends (`String.__asciiState`).
        let t = Str::at(s).bytes();
        let from = (if which < 0 { -1 - which } else { which - 16 } as usize).min(t.len());
        let inside = |b: &u8| match which {
            0.. => (0x20..0x7F).contains(b),
            _ => b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b),
        };
        return t[from..].iter().position(|b| !inside(b)).map_or(t.len(), |k| from + k) as i64;
    }
    let first = if which == 0 { b'a' } else { b'A' };
    let (mut all, mut changes) = (0u64, 0u64);
    text::each_word(Str::at(s).bytes(), |_, w| {
        all |= w;
        changes |= text::letters(w, first);
    });
    if all & text::TOPS != 0 {
        0
    } else if changes != 0 {
        1
    } else {
        2
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_ascii_case(out: W, s: W, which: i64) {
    let from = Str::at(s).bytes();
    new_str(out, from.len(), |to| {
        for (t, b) in to.iter_mut().zip(from) {
            *t = if which == 0 { b.to_ascii_uppercase() } else { b.to_ascii_lowercase() };
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_str_to_f64(s: W) -> f64 {
    core::str::from_utf8(Str::at(s).bytes()).ok().and_then(|t| t.parse().ok()).unwrap_or(f64::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_rem_f64(a: f64, b: f64) -> f64 {
    a % b
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_rem_f32(a: f32, b: f32) -> f32 {
    a % b
}

// -------------------------------------------------------------------- lists

#[repr(C)]
struct List {
    header: Header,
    len: u64,
    cap: u64,
}

const LIST_HEAD: usize = size_of::<List>();

fn list(block: W) -> &'static mut List {
    // SAFETY: compiled code passes a list's block, or its variable's own.
    unsafe { &mut *(block as usize as *mut List) }
}

/// The elements of a list's block, none for null.
fn elements<'a, T>(block: W) -> &'a mut [T] {
    if block == 0 {
        return &mut [];
    }
    // SAFETY: as for `list`; `T` is the element's type.
    unsafe { core::slice::from_raw_parts_mut((block as usize + LIST_HEAD) as *mut T, list(block).len as usize) }
}

fn new_list(size: u64, cap: u64, info: W, atomic: u64) -> W {
    let b = dovy_rt_alloc(LIST_HEAD as u64 + cap * size, 8);
    // SAFETY: a fresh block large enough for the head.
    unsafe { (b as usize as *mut List).write(List { header: Header { count: 1 | atomic, info }, len: 0, cap }) };
    b
}

/// Make the list at `slot` the only user of its block, with room for
/// `extra` more elements (`dovy_runtime`: the same function).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_list_reserve(at: W, size: W, extra: W, retain: W, info: W) {
    let atomic = if size >> 63 != 0 { ATOMIC } else { 0 };
    let size = size & (u64::MAX >> 1);
    let at = at as usize as *mut W;
    // SAFETY: compiled code passes a list's variable.
    let old = unsafe { *at };
    if old == 0 {
        if extra > 0 {
            // SAFETY: as above.
            unsafe { *at = new_list(size, extra.max(4), info, atomic) };
        }
        return;
    }
    let l = list(old);
    let (len, need) = (l.len, l.len + extra);
    let unique = l.header.count & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1;
    if unique && need <= l.cap {
        return;
    }
    let cap = if need > l.cap { need.max(l.cap + l.cap / 2).max(4) } else { l.cap };
    let new = if unique {
        let bytes = LIST_HEAD as u64 + cap * size;
        let b = if bytes > u32::MAX as u64 { 0 } else { blocks::realloc(old as usize, bytes as usize) };
        if b == 0 {
            out_of_memory();
        }
        list(b as W).cap = cap;
        b as W
    } else {
        let new = new_list(size, cap, if l.header.info == 0 { info } else { l.header.info }, atomic);
        // SAFETY: both blocks hold `len` elements.
        unsafe {
            core::ptr::copy_nonoverlapping(
                (old as usize + LIST_HEAD) as *const u8,
                (new as usize + LIST_HEAD) as *mut u8,
                (len * size) as usize,
            );
        }
        list(new).len = len;
        if retain != 0 {
            // SAFETY: the compiler passes a function of the block.
            let retain: extern "C" fn(W) = unsafe { core::mem::transmute(retain as usize) };
            retain(new);
        }
        rc::dovy_rt_release(old);
        new
    };
    // SAFETY: as above.
    unsafe { *at = new };
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_append_text(at: W, s: W, from: i64, until: i64) {
    let part = &Str::at(s).bytes()[from as usize..until as usize];
    if part.is_empty() {
        return;
    }
    dovy_rt_list_reserve(at, 1 << 63 | 1, part.len() as u64, 0, 0);
    // SAFETY: the list's variable, whose block has the room.
    unsafe {
        let l = list(*(at as usize as *const W));
        let to = core::ptr::from_mut(l) as usize + LIST_HEAD + l.len as usize;
        core::ptr::copy_nonoverlapping(part.as_ptr(), to as *mut u8, part.len());
        l.len += part.len() as u64;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_take_text(out: W, at: W) {
    // SAFETY: the list's variable; its block, null when it never held a
    // byte, has its length in its head.
    unsafe {
        let block = *(at as usize as *const W);
        if block == 0 {
            return dovy_rt_str_from_bytes(out, 0, 0);
        }
        dovy_rt_str_from_bytes(out, block + LIST_HEAD as W, list(block).len as i64);
        dovy_rt_list_reserve(at, 1 << 63 | 1, 0, 0, 0);
        list(*(at as usize as *const W)).len = 0;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_append_int(at: W, v: i64) {
    let mut buf = [0u8; 21];
    let from = text::decimal(v.unsigned_abs(), v < 0, &mut buf);
    let digits = &buf[from..];
    dovy_rt_list_reserve(at, 1 << 63 | 1, digits.len() as u64, 0, 0);
    // SAFETY: the list's variable, whose block has the room.
    unsafe {
        let l = list(*(at as usize as *const W));
        let to = core::ptr::from_mut(l) as usize + LIST_HEAD + l.len as usize;
        core::ptr::copy_nonoverlapping(digits.as_ptr(), to as *mut u8, digits.len());
        l.len += digits.len() as u64;
    }
}

/// `dovy_rt_append_text` on the list whose block is `block`: the block that
/// takes its place.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_append_text_to(mut block: W, s: W, from: i64, until: i64) -> W {
    dovy_rt_append_text(&raw mut block as usize as W, s, from, until);
    block
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sort_strs(block: W) {
    elements::<Str>(block).sort_unstable_by(|a, b| a.bytes().cmp(b.bytes()));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_order_strs(places: W, keys: W) {
    let keys = elements::<Str>(keys);
    let places = elements::<i64>(places);
    let n = places.len().min(keys.len());
    let places = &mut places[..n];
    for (i, p) in places.iter_mut().enumerate() {
        *p = i as i64;
    }
    places.sort_unstable_by(|a, b| keys[*a as usize].bytes().cmp(keys[*b as usize].bytes()).then(a.cmp(b)));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_compare_bytes(a: W, b: W) -> i64 {
    order((*elements::<u8>(a)).cmp(&*elements::<u8>(b))) as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_crc32c(block: W, seed: i64) -> i64 {
    let mut c = !(seed as u32);
    for &b in &*elements::<u8>(block) {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
        }
    }
    (!c) as i64
}

/// The `|size|` bytes from `at` as an unsigned number, little-endian, or
/// big-endian when `size` is negative.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_read_bytes(block: W, at: i64, size: i64) -> i64 {
    let n = size.unsigned_abs() as usize;
    if block == 0 || n == 0 {
        return 0;
    }
    let bytes = bytes_at(block + LIST_HEAD as W + at as W, n as i64);
    let mut word = [0u8; 8];
    if size > 0 {
        word[..n].copy_from_slice(bytes);
        i64::from_le_bytes(word)
    } else {
        word[8 - n..].copy_from_slice(bytes);
        i64::from_be_bytes(word)
    }
}

/// The low `|size|` bytes of `v` added at the end, little-endian, or
/// big-endian when `size` is negative.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_add_bytes(out: W, v: i64, size: i64) {
    let n = size.unsigned_abs() as usize;
    if n == 0 || out == 0 {
        return;
    }
    let l = list(out);
    let word = if size > 0 { v.to_le_bytes() } else { v.to_be_bytes() };
    let from = if size > 0 { 0 } else { 8 - n };
    // SAFETY: compiled code has reserved room for the bytes.
    unsafe { copy_short((out as usize + LIST_HEAD + l.len as usize) as *mut u8, word[from..].as_ptr(), n) };
    l.len += n as u64;
}

fn append(out: W, src: W, at: i64, count: i64, size: u64) {
    if count <= 0 || out == 0 || src == 0 {
        return;
    }
    let l = list(out);
    dovy_rt_copy_bytes(out + LIST_HEAD as W + l.len * size, src + LIST_HEAD as W + at as W, count * size as i64);
    l.len += count as u64;
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_append_bytes(out: W, src: W, from: i64, until: i64) {
    append(out, src, from, until - from, 1)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_append_words(out: W, src: W, at: i64, count: i64) {
    append(out, src, at, count, 8)
}

/// Put every live slot of the hash table `old` into `table` (`Map`, 28.3).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_rehash(table: W, old: W) {
    let table = elements::<i64>(table);
    if table.is_empty() {
        return;
    }
    let mask = table.len() as u64 - 1;
    for &slot in elements::<i64>(old).iter().filter(|&&s| s < 0) {
        let bits = (slot >> 33) as u64 & 0x3fff_ffff;
        let mut i = bits * (mask + 1) >> 30;
        for _ in 0..table.len() {
            if table[i as usize] == 0 {
                table[i as usize] = slot;
                break;
            }
            i = (i + 1) & mask;
        }
    }
}

// ------------------------------------------------------------------ hashing

/// The hash keys, which compiled code reads (`dovy_runtime`); set by
/// [`dovy_web_init`].
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static mut dovy_rt_hash_keys: [u64; 4] = [1; 4];

fn key(i: usize) -> u64 {
    // SAFETY: one thread.
    unsafe { dovy_rt_hash_keys[i] }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_mix(h: u64, x: u64) -> u64 {
    text::fold_mul(h ^ x, 0x9E37_79B9_7F4A_7C15)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_seed() -> u64 {
    key(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_finish(h: u64) -> u64 {
    let m = h.wrapping_mul(key(1)).wrapping_add(key(2));
    m ^ (m >> 32)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_str(s: W) -> u64 {
    text::hash_bytes(Str::at(s).bytes(), [key(3), key(0), key(1), key(2)])
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_f64(x: f64) -> u64 {
    if x == 0.0 { 0 } else { x.to_bits() }
}

// ----------------------------------------------------- lock-free collections

/// Element `index` of the `List<Int>` whose block is `block`.
fn word(block: i64, index: i64) -> &'static mut i64 {
    // SAFETY: compiled code names an element of a live list.
    unsafe { &mut *((block + LIST_HEAD as i64 + index * 8) as usize as *mut i64) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_load(block: i64, index: i64) -> i64 {
    *word(block, index)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_store(block: i64, index: i64, value: i64) {
    *word(block, index) = value
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_swap(block: i64, index: i64, value: i64) -> i64 {
    core::mem::replace(word(block, index), value)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_cas(block: i64, index: i64, expected: i64, value: i64) -> i64 {
    let had = *word(block, index);
    if had == expected {
        *word(block, index) = value;
    }
    had
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_atomic_add(block: i64, index: i64, n: i64) -> i64 {
    let had = *word(block, index);
    *word(block, index) = had.wrapping_add(n);
    had
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_word_of(block: W) -> i64 {
    rc::dovy_rt_retain(block);
    block as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_word_ref(w: i64) -> W {
    rc::dovy_rt_retain(w as W);
    w as W
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_word_release(w: i64) {
    rc::dovy_rt_release(w.unsigned_abs() as W)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_word_retire(w: i64) {
    if w != 0 {
        fiber::retire(w.unsigned_abs() as W)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_enter() {
    fiber::hold(true)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_epoch_leave() {
    fiber::hold(false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stripe() -> i64 {
    0
}

// ------------------------------------------------------- the page's functions

/// Call a function of the page, or of C code linked in: on this stack.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_ffi_call(thunk: W, data: W) {
    // SAFETY: the compiler passes a function of the call's slots.
    let thunk: extern "C" fn(W) = unsafe { core::mem::transmute(thunk as usize) };
    thunk(data)
}

/// The page calls a Dovy function: it runs as the fiber the loader made
/// for the call, or outside any.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_callback_enter() -> u8 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_callback_leave() {}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_run_foreign(entry: W, slots: W) {
    dovy_rt_ffi_call(entry, slots)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_to_c(s: W) -> W {
    let b = Str::at(s).bytes();
    let p = blocks::alloc(b.len() + 1);
    if p == 0 {
        out_of_memory();
    }
    // SAFETY: a fresh block with room for the text and its end.
    unsafe {
        copy_short(p as *mut u8, b.as_ptr(), b.len());
        *((p + b.len()) as *mut u8) = 0;
    }
    fiber::current().c_strings.push(p as W);
    p as W
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_c_mark() -> i64 {
    fiber::current().c_strings.len() as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_c_release(mark: i64) {
    let list = &mut fiber::current().c_strings;
    while list.len() > mark as usize {
        blocks::free(list.pop().unwrap_or(0) as usize);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_from_c(out: W, p: W) {
    let mut len = 0;
    if p != 0 {
        // SAFETY: a text that ends in a zero byte.
        while unsafe { *((p as usize + len) as *const u8) } != 0 {
            len += 1;
        }
    }
    dovy_rt_str_from_bytes(out, p, len as i64)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_buffer_hold(block: W) -> W {
    rc::dovy_rt_retain(block);
    if block == 0 { 0 } else { block + LIST_HEAD as W }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_buffer_release(data: W) {
    if data != 0 {
        rc::dovy_rt_release(data - LIST_HEAD as W);
    }
}

/// Memory for the page to write what it passes to an exported function.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_alloc(size: usize) -> usize {
    let p = heap::alloc(size);
    if p == 0 {
        out_of_memory();
    }
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_free(p: usize) {
    heap::free(p)
}

/// C's allocator, which some packages of the standard library ask for
/// memory that no block counts.
#[unsafe(no_mangle)]
pub extern "C" fn malloc(size: usize) -> usize {
    blocks::alloc(size.max(1))
}

#[unsafe(no_mangle)]
pub extern "C" fn calloc(count: usize, size: usize) -> usize {
    let Some(size) = count.checked_mul(size) else { return 0 };
    let p = malloc(size);
    if p != 0 {
        // SAFETY: a fresh block of `size` bytes.
        unsafe { core::ptr::write_bytes(p as *mut u8, 0, size) };
    }
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn realloc(p: usize, size: usize) -> usize {
    if p == 0 { malloc(size) } else { blocks::realloc(p, size.max(1)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn free(p: usize) {
    if p != 0 {
        blocks::free(p)
    }
}

/// `ml.parallel`: how many run at once.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_worker_count() -> i64 {
    1
}

/// Memory of threads that wait, to give back to the system: there is none.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_memory_release() {}

/// `DOVY_ML_PROFILE` (the native runtime's `profile.rs`): never asked for,
/// as a page has no environment.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_profile_on() -> i64 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_profile_start() -> i64 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_profile_note(_: i64, _: i64, _: i64, _: i64, _: i64, _: i64) {}

// ----------------------------------------------------- error return traces

const ERR_SITES: usize = 16;

fn err_site(site: W, start: bool) {
    let sites = &mut fiber::current().err_sites;
    if start {
        sites.clear();
    }
    sites.push(site);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_err_start(site: W) {
    err_site(site, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_err_pass(site: W) {
    err_site(site, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_err_trace(out: W) {
    use core::fmt::Write;
    let sites = &fiber::current().err_sites;
    let shown: alloc::vec::Vec<(&str, &str)> = sites
        .iter()
        .take(ERR_SITES)
        .filter(|&&s| s != 0)
        // SAFETY: a site is a zero-terminated text in constant data.
        .filter_map(|&s| unsafe { core::ffi::CStr::from_ptr(s as usize as *const _) }.to_str().ok()?.split_once('\t'))
        .filter(|(_, at)| !at.starts_with("<prelude>"))
        .collect();
    let width = shown.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let mut text = alloc::string::String::new();
    for (name, at) in shown {
        let _ = write!(text, "\n  at {name:width$}  {at}");
    }
    if sites.len() > ERR_SITES {
        let _ = write!(text, "\n  ... {} more", sites.len() - ERR_SITES);
    }
    new_str(out, text.len(), |b| b.copy_from_slice(text.as_bytes()));
}

// --------------------------------------------------------- files and the rest

/// The operations of `dovy_runtime`'s `fs.rs` a page has an answer to.
const WRITE_FD: i64 = 13;
#[cfg(not(target_os = "wasi"))]
const ENV: i64 = 21;
#[cfg(not(target_os = "wasi"))]
const TERMINAL: i64 = 27;
const TARGET: i64 = 29;
const CPU_COUNT: i64 = 30;
#[cfg(target_arch = "wasm32")]
const ENTROPY: i64 = 56;
#[cfg(not(target_os = "wasi"))]
const NOT_FOUND: i64 = 1;
#[cfg(not(target_os = "wasi"))]
const UNSUPPORTED: i64 = 8;

/// The bytes that `text` names, as `block from until`: those of the list at
/// the address `block`, which the package holds until the operation ends.
fn lent<'a>(text: &[u8]) -> &'a [u8] {
    let mut words = [0usize; 3];
    for (w, part) in words.iter_mut().zip(text.split(|b| *b == b' ')) {
        *w = part.iter().fold(0, |v, b| v * 10 + usize::from(b.wrapping_sub(b'0')));
    }
    let [block, from, until] = words;
    if block == 0 || from >= until {
        return &[];
    }
    // SAFETY: the package names a live list and checked the bounds.
    unsafe { core::slice::from_raw_parts((block + 32 + from) as *const u8, until - from) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fs(out: W, op: i64, a: W, b: W) {
    let f = fiber::current();
    f.fs_status = 0;
    let (op, b) = if op / 1000 & 8 != 0 { (op - 8000, lent(Str::at(b).bytes())) } else { (op, Str::at(b).bytes()) };
    let text: &[u8] = match op % 1000 {
        #[cfg(target_os = "wasi")]
        TARGET => b"wasm32-wasip1",
        #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
        TARGET => b"wasm32-unknown-unknown",
        #[cfg(not(target_arch = "wasm32"))]
        TARGET => env!("DOVY_TARGET").as_bytes(),
        CPU_COUNT => b"1",
        // The two outputs, by their numbers: what `log` writes to.
        WRITE_FD if matches!(Str::at(a).bytes(), b"1" | b"2") => {
            host::write(if Str::at(a).bytes() == b"1" { 1 } else { 2 }, b);
            b""
        }
        #[cfg(target_arch = "wasm32")]
        ENTROPY => {
            let mut bytes = [0u8; 8];
            host::random(&mut bytes);
            return number(out, u64::from_le_bytes(bytes) >> 1, false);
        }
        #[cfg(target_os = "wasi")]
        short => match wasi::run(short, Str::at(a).bytes(), b, op / 1000 & 1 == 0) {
            Ok(bytes) => return new_str(out, bytes.len(), |to| to.copy_from_slice(&bytes)),
            Err(status) => {
                f.fs_status = status;
                b""
            }
        },
        #[cfg(not(target_os = "wasi"))]
        op => {
            let _ = (a, b);
            f.fs_status = 10000 * if op == ENV || op == TERMINAL { NOT_FOUND } else { UNSUPPORTED };
            b""
        }
    };
    new_str(out, text.len(), |b| b.copy_from_slice(text));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fs_status() -> i64 {
    fiber::current().fs_status
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    host::write(2, b"fatal error in the Dovy runtime\n");
    #[cfg(target_arch = "wasm32")]
    core::arch::wasm32::unreachable();
    #[cfg(not(target_arch = "wasm32"))]
    host::exit(FAILURE_STATUS)
}
