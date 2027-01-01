// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A growable array of block addresses, outside the counted heap: the
//! cycle collector's candidates, and each fiber's list of blocks being
//! destroyed (chapter 10.12). A module of its own, so that a program
//! without the cycle collector links only this part (chapter 23.7).

use crate::sys;

/// A growable array of block addresses, outside the counted heap.
pub(crate) struct Blocks {
    ptr: *mut *mut u8,
    pub(crate) len: usize,
    cap: usize,
    /// Destructions that run one inside the other without a place in the
    /// list, where it is a fiber's work list (`destroy_alone`).
    pub(crate) inside: usize,
}

impl Blocks {
    pub(crate) const fn new() -> Self {
        Blocks { ptr: core::ptr::null_mut(), len: 0, cap: 0, inside: 0 }
    }

    pub(crate) fn push(&mut self, b: *mut u8) {
        if self.len == self.cap {
            let cap = (self.cap * 2).max(64);
            let bytes = cap * core::mem::size_of::<*mut u8>();
            // SAFETY: `ptr` is null or came from `sys::alloc`/`sys::realloc`.
            let p =
                unsafe { if self.ptr.is_null() { sys::alloc(bytes) } else { sys::realloc(self.ptr.cast(), bytes) } };
            if p.is_null() {
                crate::out_of_memory();
            }
            self.ptr = p.cast();
            self.cap = cap;
        }
        // SAFETY: `len < cap`.
        unsafe { self.ptr.add(self.len).write(b) };
        self.len += 1;
    }

    pub(crate) fn pop(&mut self) -> Option<*mut u8> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        // SAFETY: `len` was in bounds.
        Some(unsafe { self.ptr.add(self.len).read() })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn get(&self, i: usize) -> *mut u8 {
        debug_assert!(i < self.len);
        // SAFETY: `i < len`.
        unsafe { self.ptr.add(i).read() }
    }

    /// Keep only the entries `keep` is true of, in order.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(*mut u8) -> bool) {
        let mut out = 0;
        for i in 0..self.len {
            let b = self.get(i);
            if keep(b) {
                // SAFETY: `out <= i < len`.
                unsafe { self.ptr.add(out).write(b) };
                out += 1;
            }
        }
        self.len = out;
    }

    /// Reverse the order of the entries from `from` on.
    pub(crate) fn reverse_from(&mut self, from: usize) {
        if from < self.len {
            // SAFETY: `from..len` is in bounds.
            unsafe { core::slice::from_raw_parts_mut(self.ptr.add(from), self.len - from).reverse() };
        }
    }
}

impl Drop for Blocks {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: allocated by `sys`.
            unsafe { sys::dealloc(self.ptr.cast()) };
        }
    }
}
