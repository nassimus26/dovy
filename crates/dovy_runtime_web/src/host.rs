// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the runtime asks of its host: in a page, the functions the loader
//! (`loader.js`) gives as the import module `dovy`; elsewhere WASI's
//! (`wasi.rs`).

#[cfg(not(target_os = "wasi"))]
pub use page::*;
#[cfg(target_os = "wasi")]
pub use system::*;

#[cfg(target_os = "wasi")]
mod system {
    pub use crate::wasi::{exit, random, write};

    /// Whether the whole program can be stopped for a while.
    pub const SLEEPS: bool = true;

    pub fn sleep_until(at: u64) {
        crate::wasi::sleep_until(at)
    }

    pub fn now() -> u64 {
        crate::wasi::clock(1)
    }

    pub fn wall_now() -> i64 {
        crate::wasi::clock(0) as i64
    }

    /// WASI has no way to leave a call and come back to it, but the
    /// functions of a program with tasks are made to.
    pub use crate::wasi::{alarm, can_park, forget, start, turn, wait_host};

    pub fn park(_: usize) {
        crate::wasi::park()
    }

    pub fn wake(fiber: usize, _: bool) {
        crate::wasi::wake(fiber)
    }
}

#[cfg(not(target_os = "wasi"))]
mod page {
    mod import {
        #[link(wasm_import_module = "dovy")]
        unsafe extern "C" {
            /// Write text to the console: `fd` 1 is output, 2 errors.
            pub fn write(fd: i32, text: *const u8, len: usize);
            /// End the program: throws, so it does not come back.
            pub fn exit(status: i32) -> !;
            /// Milliseconds on a clock that only goes forward, and since 1970.
            pub fn now() -> f64;
            pub fn wall() -> f64;
            /// Fill `len` bytes at random, for secrets.
            pub fn random(to: *mut u8, len: usize);
            /// Whether the engine can stop WebAssembly in the middle of a call
            /// (JavaScript Promise Integration).
            pub fn can_park() -> i32;
            /// Stop here until [`wake`] names `fiber`.
            pub fn park(fiber: usize);
            /// Let `fiber`, which is parked, go on: now, or once the page has
            /// handled its other events.
            pub fn wake(fiber: usize, soon: i32);
            /// Run the new fiber `fiber` (`dovy_web_run`) when this code is done.
            pub fn start(fiber: usize);
            /// Call `dovy_web_tick` in `ms` milliseconds, instead of when it
            /// was asked for before; never when negative.
            pub fn alarm(ms: f64);
            /// The stack pointer.
            pub fn stack_get() -> usize;
            pub fn stack_set(sp: usize);
        }
    }

    pub fn write(fd: i32, text: &[u8]) {
        // SAFETY: the loader reads `text` before it returns.
        unsafe { import::write(fd, text.as_ptr(), text.len()) }
    }

    pub fn exit(status: i32) -> ! {
        // SAFETY: the loader throws.
        unsafe { import::exit(status) }
    }

    /// Nanoseconds on a clock that only goes forward.
    pub fn now() -> u64 {
        // SAFETY: reads a clock.
        (unsafe { import::now() } * 1e6) as u64
    }

    pub fn wall_now() -> i64 {
        // SAFETY: reads a clock.
        (unsafe { import::wall() } * 1e6) as i64
    }

    pub fn random(to: &mut [u8]) {
        // SAFETY: the loader writes within `to`.
        unsafe { import::random(to.as_mut_ptr(), to.len()) }
    }

    pub fn can_park() -> bool {
        // SAFETY: asks the loader.
        unsafe { import::can_park() != 0 }
    }

    /// Stop until `fiber` is woken. The stack pointer is the engine's one
    /// global, which whatever runs meanwhile moves: put it back.
    pub fn park(fiber: usize) {
        // SAFETY: the stack below the pointer is not used while parked.
        unsafe {
            let sp = import::stack_get();
            import::park(fiber);
            import::stack_set(sp);
        }
    }

    pub fn wake(fiber: usize, soon: bool) {
        // SAFETY: the loader resolves a promise.
        unsafe { import::wake(fiber, soon as i32) }
    }

    pub fn start(fiber: usize) {
        // SAFETY: the loader queues a call.
        unsafe { import::start(fiber) }
    }

    /// Call `dovy_web_tick` at `at`, on the clock of [`now`], instead of when
    /// it was asked for before; never for `None`.
    pub fn alarm(at: Option<u64>) {
        // A little late rather than a little early, which would only ask again.
        let ms = at.map_or(-1.0, |at| at.saturating_sub(now()) as f64 / 1e6 + 0.01);
        // SAFETY: the loader sets a timer.
        unsafe { import::alarm(ms) }
    }

    /// A page is never stopped.
    pub const SLEEPS: bool = false;
    pub fn sleep_until(_: u64) {}
}
