// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The profile of `tensor`'s operations (`DOVY_TENSOR_PROFILE`): `tensor`
//! and `ml` time each operation that does its work itself, and what they
//! note is added up by operation and shape and written when the program
//! ends, to standard error or to the file the variable names. Nothing is
//! asked of the runtime but [`dovy_rt_profile_on`], once, without it.

use core::ffi::{c_char, c_int, c_void};
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use crate::{fiber, sys};

/// Slots of the open-addressing table: more than the operations and
/// shapes of a program. A full table drops further ones, and says so.
const SLOTS: usize = 1 << 12;
/// Operations being timed at once, one a task.
const FRAMES: usize = 256;
/// Rows of the report.
const ROWS: usize = 40;

/// The operations, by the codes `tensor` and `ml` note them with.
const NAMES: [&str; 35] = [
    "a @ b",
    "a @ b.t",
    "a.t @ b",
    "a.t @ b.t",
    "a @ b, gelu",
    "a @ b.t, gelu",
    "a.t @ b, gelu",
    "a.t @ b.t, gelu",
    "a + b",
    "a - b",
    "a * b",
    "a / b",
    "a + b, broadcast",
    "a - b, broadcast",
    "a * b, broadcast",
    "a / b, broadcast",
    "a + number",
    "a - number",
    "a * number",
    "a / number",
    "softmax",
    "softmax adjoint",
    "sum, max or min",
    "function (exp, gelu)",
    "function's adjoint",
    "a += b",
    "view copied",
    "optimizer's update",
    "conv2d",
    "conv2d adjoint",
    "map (a closure)",
    "zip (a closure)",
    "layer norm",
    "layer norm adjoint",
    "a += view of b",
];
/// The codes below this one are products, and those from `CONV` to
/// `CONV + 1` convolutions: their shape gives their multiply-adds.
const PRODUCTS: usize = 8;
const CONV: usize = 28;

/// One operation on one shape.
struct Slot {
    /// 0 free, 1 being taken, 2 taken.
    state: AtomicU64,
    /// The operation, then the four sizes noted with it.
    key: [AtomicU64; 5],
    calls: AtomicU64,
    nanos: AtomicU64,
    parts: AtomicU64,
}

/// An operation being timed: 0 or 1 whether it is, when it began and the
/// parts loops had shared out by then.
struct Frame {
    busy: AtomicU64,
    since: AtomicU64,
    parts: AtomicU64,
}

/// 0 not asked, 1 off, 2 on.
static ON: AtomicU64 = AtomicU64::new(0);
static BEGAN: AtomicU64 = AtomicU64::new(0);
static LOST: AtomicU64 = AtomicU64::new(0);
static TABLE: AtomicPtr<Slot> = AtomicPtr::new(core::ptr::null_mut());
static TIMED: [Frame; FRAMES] =
    [const { Frame { busy: AtomicU64::new(0), since: AtomicU64::new(0), parts: AtomicU64::new(0) } }; FRAMES];

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> c_int;
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fwrite(p: *const c_void, size: usize, n: usize, f: *mut c_void) -> usize;
    fn fclose(f: *mut c_void) -> c_int;
}

const VARIABLE: &[u8] = b"DOVY_TENSOR_PROFILE\0";

/// Whether operations are to be timed: `DOVY_TENSOR_PROFILE` is set, and
/// not to nothing or `0`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_profile_on() -> i64 {
    match ON.load(Ordering::Acquire) {
        1 => return 0,
        2 => return 1,
        _ => {}
    }
    let wanted = sys::env_value(VARIABLE).is_some_and(|v| !v.is_empty() && v != b"0");
    // Zeroed memory: every slot free.
    let table = if wanted { sys::alloc(SLOTS * size_of::<Slot>()).cast::<Slot>() } else { core::ptr::null_mut() };
    if table.is_null() {
        ON.store(1, Ordering::Release);
        return 0;
    }
    // SAFETY: `table` holds SLOTS slots, not shared yet; all of them
    // zeros is a value of each.
    unsafe { core::ptr::write_bytes(table, 0, SLOTS) };
    if TABLE.compare_exchange(core::ptr::null_mut(), table, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        BEGAN.store(sys::now(), Ordering::Relaxed);
        // SAFETY: `report` is a C-ABI function with no arguments.
        unsafe { atexit(report) };
        ON.store(2, Ordering::Release);
    }
    1
}

/// An operation begins: what [`dovy_rt_profile_note`] takes to end it, 0
/// when too many are being timed.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_profile_start() -> i64 {
    for (i, f) in TIMED.iter().enumerate() {
        if f.busy.load(Ordering::Relaxed) == 0 && f.busy.swap(1, Ordering::Acquire) == 0 {
            f.parts.store(fiber::PARTS.load(Ordering::Relaxed), Ordering::Relaxed);
            f.since.store(sys::now(), Ordering::Relaxed);
            return i as i64 + 1;
        }
    }
    LOST.fetch_add(1, Ordering::Relaxed);
    0
}

/// The operation `begun` ends: `op` (its code in `NAMES`), `s` of them at
/// once, on the sizes `m`, `k` and `n`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_profile_note(begun: i64, op: i64, s: i64, m: i64, k: i64, n: i64) {
    let now = sys::now();
    let Some(f) = usize::try_from(begun - 1).ok().and_then(|i| TIMED.get(i)) else { return };
    let nanos = now.saturating_sub(f.since.load(Ordering::Relaxed));
    let parts = fiber::PARTS.load(Ordering::Relaxed).wrapping_sub(f.parts.load(Ordering::Relaxed));
    f.busy.store(0, Ordering::Release);
    let table = TABLE.load(Ordering::Acquire);
    if table.is_null() {
        return;
    }
    let key = [op as u64, s as u64, m as u64, k as u64, n as u64];
    let mut h = 0u64;
    for v in key {
        h = (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }
    let mut i = h as usize & (SLOTS - 1);
    for _ in 0..SLOTS {
        // SAFETY: `i` stays below SLOTS.
        let slot = unsafe { &*table.add(i) };
        if slot.state.load(Ordering::Acquire) == 0
            && slot.state.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
        {
            for (at, v) in slot.key.iter().zip(key) {
                at.store(v, Ordering::Relaxed);
            }
            slot.state.store(2, Ordering::Release);
        }
        while slot.state.load(Ordering::Acquire) == 1 {
            core::hint::spin_loop();
        }
        if slot.key.iter().zip(key).all(|(at, v)| at.load(Ordering::Relaxed) == v) {
            slot.calls.fetch_add(1, Ordering::Relaxed);
            slot.nanos.fetch_add(nanos, Ordering::Relaxed);
            slot.parts.fetch_add(parts, Ordering::Relaxed);
            return;
        }
        i = (i + 1) & (SLOTS - 1);
    }
    LOST.fetch_add(1, Ordering::Relaxed);
}

/// A line of the report, cut at its end.
struct Line {
    bytes: [u8; 160],
    len: usize,
}

impl Line {
    fn new() -> Line {
        Line { bytes: [b' '; 160], len: 0 }
    }

    fn put(&mut self, text: &[u8]) {
        for &b in text {
            if self.len < self.bytes.len() {
                self.bytes[self.len] = b;
                self.len += 1;
            }
        }
    }

    /// Blanks up to column `at`, one at least.
    fn to(&mut self, at: usize) {
        self.put(b" ");
        while self.len < at {
            self.put(b" ");
        }
    }

    /// `v / 10^places` with `places` decimals.
    fn number(&mut self, v: u64, places: usize) {
        let mut digits = [b'0'; 24];
        let (mut v, mut n) = (v, 0);
        while v > 0 || n <= places {
            digits[n] = b'0' + (v % 10) as u8;
            v /= 10;
            n += 1;
        }
        for i in (0..n).rev() {
            self.put(&digits[i..=i]);
            if i == places && places > 0 {
                self.put(b".");
            }
        }
    }

    /// `number`, ending `width` columns after `at`.
    fn right(&mut self, at: usize, width: usize, v: u64, places: usize) {
        let mut one = Line::new();
        one.number(v, places);
        self.to((at + width).saturating_sub(one.len));
        self.put(&one.bytes[..one.len]);
    }
}

fn write(line: &mut Line, file: *mut c_void) {
    line.put(b"\n");
    let bytes = &line.bytes[..line.len];
    if file.is_null() {
        sys::write_stderr(bytes);
    } else {
        // SAFETY: `file` is an open file.
        unsafe { fwrite(bytes.as_ptr().cast(), 1, bytes.len(), file) };
    }
}

/// The multiply-adds of a call, 0 for what is neither a product nor a
/// convolution.
fn work(op: usize, sizes: [u64; 4]) -> u64 {
    if op < PRODUCTS || op == CONV || op == CONV + 1 {
        sizes.iter().fold(1, |a, b| a.saturating_mul(*b))
    } else {
        0
    }
}

/// The operations that took longest, at exit.
extern "C" fn report() {
    let table = TABLE.load(Ordering::Acquire);
    if table.is_null() {
        return;
    }
    let wall = sys::now().saturating_sub(BEGAN.load(Ordering::Relaxed));
    let mut file = core::ptr::null_mut();
    if let Some(path) = sys::env_value(VARIABLE)
        && path != b"1"
    {
        // SAFETY: the bytes of `env_value` end with the NUL of the C
        // string they come from.
        file = unsafe { fopen(path.as_ptr().cast(), c"w".as_ptr()) };
    }
    // SAFETY: SLOTS slots, below which every index stays.
    let slot = |i: usize| unsafe { &*table.add(i) };
    let taken = |i: usize| slot(i).state.load(Ordering::Acquire) == 2;
    let nanos = |i: usize| slot(i).nanos.load(Ordering::Relaxed);
    let (mut total, mut kinds) = (0u64, 0u64);
    for i in (0..SLOTS).filter(|&i| taken(i)) {
        total += nanos(i);
        kinds += 1;
    }
    let mut line = Line::new();
    line.put(b"tensor profile: ");
    line.number(total / 10_000, 2);
    line.put(b" ms in tensor operations, ");
    line.number(wall / 10_000, 2);
    line.put(b" ms from the first to the end; ");
    line.number(kinds, 0);
    line.put(b" operations and shapes, the longest first");
    write(&mut line, file);
    let lost = LOST.load(Ordering::Relaxed);
    if lost > 0 {
        let mut line = Line::new();
        line.number(lost, 0);
        line.put(b" calls are not counted: too many shapes, or too many at once");
        write(&mut line, file);
    }
    let mut line = Line::new();
    line.put(b"operation             shape                               calls   total ms    ms/call   share   parts  GMAC/s");
    write(&mut line, file);
    // The next longest each time, the lower slot first of two alike.
    let mut last = (u64::MAX, 0);
    for _ in 0..ROWS {
        let next = (0..SLOTS)
            .filter(|&i| taken(i) && (nanos(i) < last.0 || (nanos(i) == last.0 && i > last.1)))
            .max_by_key(|&i| (nanos(i), core::cmp::Reverse(i)));
        let Some(i) = next else { break };
        last = (nanos(i), i);
        let key = |k: usize| slot(i).key[k].load(Ordering::Relaxed);
        let op = key(0) as usize;
        let sizes = [key(1), key(2), key(3), key(4)];
        let calls = slot(i).calls.load(Ordering::Relaxed).max(1);
        let parts = slot(i).parts.load(Ordering::Relaxed);
        let mut line = Line::new();
        line.put(NAMES.get(op).map_or(&b"?"[..], |n| n.as_bytes()));
        line.to(22);
        if work(op, sizes) > 0 {
            if sizes[0] > 1 {
                line.number(sizes[0], 0);
                line.put(b" of ");
            }
            line.number(sizes[1], 0);
            line.put(b"x");
            line.number(sizes[2], 0);
            line.put(b" by ");
            line.number(sizes[3], 0);
        } else {
            line.number(sizes[1], 0);
            line.put(b" in rows of ");
            line.number(sizes[3], 0);
            line.put(b", rank ");
            line.number(sizes[2], 0);
        }
        line.right(56, 7, calls, 0);
        line.right(64, 10, nanos(i) / 10_000, 2);
        line.right(75, 10, nanos(i) / calls / 100, 4);
        line.right(86, 6, (nanos(i) as u128 * 1000 / total.max(1) as u128) as u64, 1);
        line.put(b"%");
        // A call no loop shared out ran on the thread that made it.
        line.right(94, 6, (parts * 10 / calls).max(10), 1);
        if work(op, sizes) > 0 {
            let done = work(op, sizes) as u128 * calls as u128 * 10;
            line.right(102, 6, (done / nanos(i).max(1) as u128) as u64, 1);
        }
        write(&mut line, file);
    }
    if !file.is_null() {
        // SAFETY: `file` is open.
        unsafe { fclose(file) };
    }
}
