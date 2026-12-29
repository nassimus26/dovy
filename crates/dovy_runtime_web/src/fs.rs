// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The operations of the `crypto` package (chapter 17.8) on WebAssembly:
//! the native runtime's, `crypto.rs`, over AWS-LC compiled for it
//! (`../crypto`), with what both need of the runtime.

use crate::{fiber, heap, host};

/// One operation, with the names of the native runtime's `fs::Job`.
#[repr(C)]
pub struct Job {
    pub op: i64,
    /// Ends with a zero byte.
    pub a: *mut u8,
    pub b: *mut u8,
    pub b_len: usize,
    pub out: *mut u8,
    pub len: usize,
    cap: usize,
    pub status: i64,
}

impl Job {
    /// Room for `n` bytes in all.
    pub fn reserve(&mut self, n: usize) {
        if n > self.cap {
            self.cap = (self.cap * 2).max(n).max(64);
            self.out = dovy_crypto_realloc(self.out, self.cap);
        }
    }

    pub fn push(&mut self, more: &[u8]) {
        self.reserve(self.len + more.len());
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.out.add(self.len), more.len()) };
        self.len += more.len();
    }

    pub fn len(&self) -> usize {
        if self.status == 0 { self.len } else { 0 }
    }

    pub fn bytes(&self) -> &[u8] {
        if self.len() == 0 {
            return b"";
        }
        // SAFETY: `len` bytes of `out` are written.
        unsafe { core::slice::from_raw_parts(self.out, self.len()) }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        for p in [self.a, self.out] {
            if !p.is_null() {
                heap::free(p as usize);
            }
        }
    }
}

/// The bytes of the stack the operations run on: the largest signatures of
/// ML-DSA take about half of them.
const STACK: usize = 256 * 1024;

unsafe extern "C" {
    /// `../crypto/stack.S`.
    fn dovy_crypto_on(f: extern "C" fn(*mut Job), with: *mut Job, top: usize);
}

extern "C" fn work(job: *mut Job) {
    // SAFETY: `run`'s job.
    crate::crypto::run(unsafe { &mut *job });
}

pub fn run(op: i64, a: &[u8], b: &[u8]) -> Job {
    let name = dovy_crypto_alloc(a.len() + 1);
    // SAFETY: a block of that size.
    unsafe {
        core::ptr::copy_nonoverlapping(a.as_ptr(), name, a.len());
        *name.add(a.len()) = 0;
    }
    let mut job = Job {
        op,
        a: name,
        b: b.as_ptr().cast_mut(),
        b_len: b.len(),
        out: core::ptr::null_mut(),
        len: 0,
        cap: 0,
        status: 0,
    };
    let stack = fiber::stack(STACK);
    // Under WASI each function looks whether its frame has room above here.
    #[cfg(target_os = "wasi")]
    let was = crate::wasi::dovy_wasi_frames(stack + 16);
    // SAFETY: no operation waits, so no other fiber runs on this stack.
    unsafe { dovy_crypto_on(work, &mut job, stack + STACK) };
    #[cfg(target_os = "wasi")]
    crate::wasi::dovy_wasi_frames(was);
    fiber::put_back(stack);
    job
}

#[unsafe(no_mangle)]
extern "C" fn dovy_crypto_alloc(size: usize) -> *mut u8 {
    match heap::alloc(size) {
        0 => crate::out_of_memory(),
        b => b as *mut u8,
    }
}

#[unsafe(no_mangle)]
extern "C" fn dovy_crypto_realloc(p: *mut u8, size: usize) -> *mut u8 {
    if p.is_null() {
        return dovy_crypto_alloc(size);
    }
    match heap::realloc(p as usize, size) {
        0 => crate::out_of_memory(),
        b => b as *mut u8,
    }
}

#[unsafe(no_mangle)]
extern "C" fn dovy_crypto_free(p: *mut u8) {
    heap::free(p as usize);
}

#[unsafe(no_mangle)]
extern "C" fn dovy_crypto_random(to: *mut u8, len: usize) {
    // SAFETY: AWS-LC's buffer of `len` bytes.
    host::random(unsafe { core::slice::from_raw_parts_mut(to, len) });
}

#[unsafe(no_mangle)]
extern "C" fn dovy_crypto_wall() -> i64 {
    host::wall_now()
}
