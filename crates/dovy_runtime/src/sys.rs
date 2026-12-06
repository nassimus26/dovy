// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The few operating-system calls the runtime needs, per platform.

#[cfg(unix)]
mod imp {
    /// The bytes at the bottom of a stack that fault when touched (a page
    /// on every supported target).
    pub const GUARD: usize = 16 * 1024;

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

    // Fiber stacks and time (chapter 11.1).

    unsafe extern "C" {
        fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> c_int;
        fn mprotect(addr: *mut c_void, len: usize, prot: c_int) -> c_int;
        fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
        fn nanosleep(req: *const Timespec, rem: *mut Timespec) -> c_int;
    }

    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }

    const PROT_NONE: c_int = 0;
    const PROT_RW: c_int = 3;
    const MAP_PRIVATE: c_int = 2;
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    const MAP_ANON: c_int = 0x1000;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    const MAP_ANON: c_int = 0x20;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const CLOCK_MONOTONIC: c_int = 6;
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    const CLOCK_MONOTONIC: c_int = 1;

    /// Memory for a stack of `size` bytes (a multiple of the page size),
    /// whose lowest page faults when touched; null when there is none.
    pub fn stack_alloc(size: usize) -> *mut u8 {
        // SAFETY: an anonymous private mapping of a fresh range.
        let p = unsafe { mmap(core::ptr::null_mut(), size, PROT_RW, MAP_PRIVATE | MAP_ANON, -1, 0) };
        if p as isize == -1 {
            return core::ptr::null_mut();
        }
        // SAFETY: the first page belongs to the mapping just made.
        unsafe { mprotect(p, GUARD, PROT_NONE) };
        p.cast()
    }

    /// # Safety
    /// `p` must come from `stack_alloc(size)`.
    pub unsafe fn stack_free(p: *mut u8, size: usize) {
        // SAFETY: guaranteed by the caller.
        unsafe { munmap(p.cast(), size) };
    }

    /// Nanoseconds on a clock that never goes back.
    pub fn now() -> u64 {
        let mut ts = Timespec { sec: 0, nsec: 0 };
        // SAFETY: `ts` is writable.
        unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
        ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
    }

    pub fn sleep(nanos: u64) {
        let ts = Timespec { sec: (nanos / 1_000_000_000) as i64, nsec: (nanos % 1_000_000_000) as i64 };
        // SAFETY: both pointers are valid; an interrupted sleep ends early,
        // which the scheduler tolerates.
        unsafe { nanosleep(&ts, core::ptr::null_mut()) };
    }
}

#[cfg(windows)]
mod imp {
    /// The bytes at the bottom of a stack that fault when touched (a page
    /// on every supported target).
    pub const GUARD: usize = 16 * 1024;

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

    // Fiber stacks and time (chapter 11.1).

    unsafe extern "system" {
        fn VirtualAlloc(addr: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
        fn VirtualFree(addr: *mut c_void, size: usize, kind: u32) -> i32;
        fn VirtualProtect(addr: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
        fn QueryPerformanceCounter(count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(freq: *mut i64) -> i32;
        fn Sleep(ms: u32);
    }

    const MEM_COMMIT_RESERVE: u32 = 0x3000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_READWRITE: u32 = 0x04;

    /// Memory for a stack of `size` bytes, whose lowest page faults when
    /// touched; null when there is none.
    pub fn stack_alloc(size: usize) -> *mut u8 {
        // SAFETY: a fresh allocation.
        let p = unsafe { VirtualAlloc(core::ptr::null_mut(), size, MEM_COMMIT_RESERVE, PAGE_READWRITE) };
        if !p.is_null() {
            let mut old = 0;
            // SAFETY: the first page belongs to the allocation just made.
            unsafe { VirtualProtect(p, GUARD, PAGE_NOACCESS, &mut old) };
        }
        p.cast()
    }

    /// # Safety
    /// `p` must come from `stack_alloc`.
    pub unsafe fn stack_free(p: *mut u8, _size: usize) {
        // SAFETY: guaranteed by the caller.
        unsafe { VirtualFree(p.cast(), 0, MEM_RELEASE) };
    }

    /// Nanoseconds on a clock that never goes back.
    pub fn now() -> u64 {
        let (mut c, mut f) = (0i64, 0i64);
        // SAFETY: both are writable; these never fail on supported Windows.
        unsafe {
            QueryPerformanceCounter(&mut c);
            QueryPerformanceFrequency(&mut f);
        }
        (c as u128 * 1_000_000_000 / f.max(1) as u128) as u64
    }

    pub fn sleep(nanos: u64) {
        // SAFETY: always safe to call.
        unsafe { Sleep(nanos.div_ceil(1_000_000).min(u32::MAX as u64) as u32) };
    }
}

pub use imp::*;
