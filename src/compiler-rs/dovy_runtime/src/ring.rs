// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The flight recorder's ring: events one after the other, the oldest giving
//! way to the newest. Times count from the program's start, and the frames of
//! a stack are near each other in the program's code, so numbers are written
//! in as few bytes as they need, and a stack as how far each frame is from
//! the one before. The record goes back further in the same memory, and a
//! program fills it, page by page, more slowly. A file of its own, which `dovy_cli`'s `ring.rs` tests.

/// What takes 2 bytes for its length and one for its kind, before the time,
/// the value and the rest.
const HEAD: usize = 3;
/// The most bytes a number takes.
const WIDEST: usize = 10;

/// `first` and `end` count bytes since the start and are taken modulo
/// `room`, a power of two.
pub(crate) struct Ring {
    pub(crate) bytes: *mut u8,
    pub(crate) room: usize,
    pub(crate) first: usize,
    pub(crate) end: usize,
}

/// An event of the ring: where the next one is, its kind, its time and its
/// value, and how many of `rest` it filled.
pub(crate) struct Event {
    pub(crate) next: usize,
    pub(crate) kind: usize,
    pub(crate) time: u64,
    pub(crate) value: u64,
    pub(crate) count: usize,
}

impl Ring {
    fn byte(&self, at: usize) -> u8 {
        // SAFETY: `bytes` holds `room` bytes.
        unsafe { *self.bytes.add(at & (self.room - 1)) }
    }

    fn set(&mut self, at: usize, v: u8) {
        // SAFETY: as above.
        unsafe { *self.bytes.add(at & (self.room - 1)) = v };
    }

    /// Writes `v` at the end, seven bits a byte, the lowest first.
    fn put(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.set(self.end, v as u8 | 0x80);
            self.end += 1;
            v >>= 7;
        }
        self.set(self.end, v as u8);
        self.end += 1;
    }

    /// The number at `at`, which goes past it, and not past `stop`.
    fn take(&self, at: &mut usize, stop: usize) -> u64 {
        let mut v = 0;
        for shift in (0..WIDEST * 7).step_by(7) {
            if *at >= stop {
                break;
            }
            let b = self.byte(*at);
            *at += 1;
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                break;
            }
        }
        v
    }

    fn length(&self, at: usize) -> usize {
        usize::from(self.byte(at)) | usize::from(self.byte(at + 1)) << 8
    }

    /// Adds an event; `near` is an address of the program's code. An event
    /// of more than the ring holds is left out.
    pub(crate) fn add(&mut self, kind: usize, time: u64, value: u64, rest: &[usize], near: usize) {
        let most = HEAD + WIDEST * (2 + rest.len());
        if most > self.room || most > usize::from(u16::MAX) {
            return;
        }
        while self.end + most - self.first > self.room {
            self.first += self.length(self.first);
        }
        let start = self.end;
        self.end += HEAD;
        self.set(start + 2, kind as u8);
        self.put(time);
        self.put(value);
        let mut before = near;
        for &v in rest {
            // The distance with its sign in the lowest bit.
            let d = v.wrapping_sub(before) as isize as i64;
            self.put((d << 1 ^ d >> 63) as u64);
            before = v;
        }
        let len = self.end - start;
        self.set(start, len as u8);
        self.set(start + 1, (len >> 8) as u8);
    }

    /// The event at `at`, its frames or figures in `rest`; `None` at the
    /// end, or where the bytes are no event (a crash while one was added).
    pub(crate) fn read(&self, at: usize, rest: &mut [usize], near: usize) -> Option<Event> {
        if at + HEAD >= self.end {
            return None;
        }
        let next = at + self.length(at);
        if next <= at + HEAD || next > self.end {
            return None;
        }
        let mut from = at + HEAD;
        let kind = usize::from(self.byte(at + 2));
        let time = self.take(&mut from, next);
        let value = self.take(&mut from, next);
        let mut count = 0;
        let mut before = near;
        while from < next && count < rest.len() {
            let d = self.take(&mut from, next);
            before = before.wrapping_add(((d >> 1) as i64 ^ -((d & 1) as i64)) as usize);
            rest[count] = before;
            count += 1;
        }
        Some(Event { next, kind, time, value, count })
    }

    /// Copies what is from `first` on into `to`, whose room is enough.
    pub(crate) fn copy(&self, first: usize, to: &mut Ring) {
        (to.first, to.end) = (first, self.end);
        let mut at = first;
        while at < self.end {
            let (a, b) = (at & (self.room - 1), at & (to.room - 1));
            let n = (self.end - at).min(self.room - a).min(to.room - b);
            // SAFETY: `n` bytes are left in both after these places, and the
            // rings are two allocations.
            unsafe { core::ptr::copy_nonoverlapping(self.bytes.add(a), to.bytes.add(b), n) };
            at += n;
        }
    }
}
