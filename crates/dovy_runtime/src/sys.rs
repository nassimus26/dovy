// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The few operating-system calls the runtime needs, per platform.

#[cfg(unix)]
mod imp {
    use core::ffi::{c_int, c_void};

    unsafe extern "C" {
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        #[link_name = "abort"]
        fn c_abort() -> !;
        #[link_name = "exit"]
        fn c_exit(code: c_int) -> !;
        fn malloc(size: usize) -> *mut c_void;
        fn free(p: *mut c_void);
        #[link_name = "realloc"]
        fn c_realloc(p: *mut c_void, size: usize) -> *mut c_void;
        fn getenv(name: *const core::ffi::c_char) -> *const core::ffi::c_char;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(any(target_os = "freebsd", target_os = "android"), link_name = "__error")]
        fn errno_location() -> *mut c_int;
    }

    const EINTR: c_int = 4;

    pub fn write_fd(fd: c_int, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            // SAFETY: `bytes` is a valid slice for the duration of the call.
            let n = unsafe { write(fd, bytes.as_ptr().cast(), bytes.len()) };
            if n < 0 {
                // SAFETY: errno is thread-local and always readable.
                if unsafe { *errno_location() } == EINTR {
                    continue;
                }
                return; // A closed pipe or a full disk: drop the output.
            }
            bytes = &bytes[n as usize..];
        }
    }

    pub fn write_stdout(bytes: &[u8]) {
        write_fd(1, bytes)
    }

    pub fn write_stderr(bytes: &[u8]) {
        write_fd(2, bytes)
    }

    pub fn abort() -> ! {
        // SAFETY: always safe to call.
        unsafe { c_abort() }
    }

    pub fn exit(code: i32) -> ! {
        // SAFETY: always safe to call; the runtime buffers no output.
        unsafe { c_exit(code) }
    }

    pub fn alloc(size: usize) -> *mut u8 {
        // SAFETY: `malloc` accepts any size. Its result is aligned for any
        // fundamental type, which covers every Dovy layout.
        unsafe { malloc(size.max(1)).cast() }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn dealloc(p: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { free(p.cast()) }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
        // SAFETY: guaranteed by the caller.
        unsafe { c_realloc(p.cast(), size.max(1)).cast() }
    }

    /// Whether the environment variable `name` (with a final NUL) is set.
    pub fn env_set(name: &[u8]) -> bool {
        // SAFETY: `name` ends with a NUL byte.
        !unsafe { getenv(name.as_ptr().cast()) }.is_null()
    }
}

#[cfg(windows)]
mod imp {
    use core::ffi::c_void;

    type Handle = *mut c_void;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn WriteFile(file: Handle, buf: *const u8, len: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn ExitProcess(code: u32) -> !;
    }

    unsafe extern "C" {
        fn malloc(size: usize) -> *mut c_void;
        fn free(p: *mut c_void);
        #[link_name = "realloc"]
        fn c_realloc(p: *mut c_void, size: usize) -> *mut c_void;
        fn getenv(name: *const core::ffi::c_char) -> *const core::ffi::c_char;
    }

    fn write_handle(which: u32, mut bytes: &[u8]) {
        // SAFETY: GetStdHandle has no preconditions.
        let handle = unsafe { GetStdHandle(which) };
        while !bytes.is_empty() {
            let chunk = bytes.len().min(u32::MAX as usize) as u32;
            let mut written = 0u32;
            // SAFETY: `bytes` is valid for `chunk` bytes; `written` is a
            // valid out-pointer; no overlapped I/O.
            let ok = unsafe { WriteFile(handle, bytes.as_ptr(), chunk, &mut written, core::ptr::null_mut()) };
            if ok == 0 || written == 0 {
                return;
            }
            bytes = &bytes[written as usize..];
        }
    }

    pub fn write_stdout(bytes: &[u8]) {
        write_handle(STD_OUTPUT_HANDLE, bytes)
    }

    pub fn write_stderr(bytes: &[u8]) {
        write_handle(STD_ERROR_HANDLE, bytes)
    }

    pub fn abort() -> ! {
        // SAFETY: always safe to call.
        unsafe { ExitProcess(134) }
    }

    pub fn exit(code: i32) -> ! {
        // SAFETY: always safe to call; the runtime buffers no output.
        unsafe { ExitProcess(code as u32) }
    }

    pub fn alloc(size: usize) -> *mut u8 {
        // SAFETY: `malloc` accepts any size; its result is 16-byte aligned on
        // 64-bit Windows, which covers every Dovy layout.
        unsafe { malloc(size.max(1)).cast() }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn dealloc(p: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { free(p.cast()) }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
        // SAFETY: guaranteed by the caller.
        unsafe { c_realloc(p.cast(), size.max(1)).cast() }
    }

    /// Whether the environment variable `name` (with a final NUL) is set.
    pub fn env_set(name: &[u8]) -> bool {
        // SAFETY: `name` ends with a NUL byte.
        !unsafe { getenv(name.as_ptr().cast()) }.is_null()
    }
}

pub use imp::*;
