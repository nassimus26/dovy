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
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        #[link_name = "abort"]
        fn c_abort() -> !;
        #[cfg(not(target_os = "android"))]
        #[link_name = "exit"]
        fn c_exit(code: c_int) -> !;
        fn malloc(size: usize) -> *mut c_void;
        #[cfg(not(target_os = "android"))]
        fn posix_memalign(p: *mut *mut c_void, align: usize, size: usize) -> c_int;
        fn free(p: *mut c_void);
        #[link_name = "realloc"]
        fn c_realloc(p: *mut c_void, size: usize) -> *mut c_void;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "malloc_size")]
        #[cfg_attr(not(any(target_os = "macos", target_os = "ios")), link_name = "malloc_usable_size")]
        fn c_usable_size(p: *const c_void) -> usize;
        fn getenv(name: *const core::ffi::c_char) -> *const core::ffi::c_char;
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        fn mallopt(param: c_int, value: c_int) -> c_int;
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        fn malloc_trim(pad: usize) -> c_int;
        fn setenv(name: *const core::ffi::c_char, value: *const core::ffi::c_char, overwrite: c_int) -> c_int;
        fn access(path: *const core::ffi::c_char, mode: c_int) -> c_int;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        fn readlink(path: *const core::ffi::c_char, buf: *mut core::ffi::c_char, size: usize) -> isize;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn _NSGetExecutablePath(buf: *mut core::ffi::c_char, size: *mut u32) -> c_int;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(target_os = "freebsd", link_name = "__error")]
        #[cfg_attr(target_os = "android", link_name = "__errno")]
        pub fn errno_location() -> *mut c_int;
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

    /// Read from the standard input, blocking: the number of bytes read,
    /// 0 at its end or on an error.
    pub fn read_stdin(buf: &mut [u8]) -> usize {
        loop {
            // SAFETY: `buf` is a valid, writable slice.
            let n = unsafe { read(0, buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                return n as usize;
            }
            // SAFETY: errno is thread-local and always readable.
            if unsafe { *errno_location() } != EINTR {
                return 0;
            }
        }
    }

    pub fn write_stderr(bytes: &[u8]) {
        #[cfg(target_os = "android")]
        log_early(bytes);
        write_fd(2, bytes)
    }

    #[cfg(target_os = "android")]
    unsafe extern "C" {
        fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
    }
    #[cfg(target_os = "android")]
    const F_GETPIPE_SZ: c_int = 1032;

    /// An application's standard error goes nowhere (`/dev/null`) until the
    /// shell made it the pipe that ends in the log: what fails before that
    /// is written to the log here, in lines of at most 1000 bytes.
    #[cfg(target_os = "android")]
    fn log_early(bytes: &[u8]) {
        use core::sync::atomic::{AtomicBool, Ordering};
        unsafe extern "C" {
            fn isatty(fd: c_int) -> c_int;
            fn __android_log_write(priority: c_int, tag: *const u8, text: *const u8) -> c_int;
        }
        const ERROR: c_int = 6;
        static BUSY: AtomicBool = AtomicBool::new(false);
        static mut LINE: [u8; 1001] = [0; 1001];
        static mut USED: usize = 0;
        // SAFETY: plain calls; `LINE` and `USED` change only under `BUSY`,
        // and the text given to the log ends with a zero byte.
        unsafe {
            if fcntl(2, F_GETPIPE_SZ) > 0 || isatty(2) == 1 || BUSY.swap(true, Ordering::Acquire) {
                return;
            }
            let line = &raw mut LINE;
            for &b in bytes {
                if b != b'\n' {
                    (*line)[USED] = b;
                    USED += 1;
                }
                if USED > 0 && (b == b'\n' || USED == 1000) {
                    (*line)[USED] = 0;
                    __android_log_write(ERROR, c"dovy".as_ptr().cast(), line.cast());
                    USED = 0;
                }
            }
            BUSY.store(false, Ordering::Release);
        }
    }

    pub fn abort() -> ! {
        // SAFETY: always safe to call.
        unsafe { c_abort() }
    }

    pub fn exit(code: i32) -> ! {
        crate::record::ended(code, false);
        crate::stats::report();
        #[cfg(target_os = "android")]
        leave_app(code);
        // SAFETY: always safe to call; the runtime buffers no output.
        #[cfg(not(target_os = "android"))]
        unsafe {
            c_exit(code)
        }
    }

    /// An application's standard error is a pipe a Java thread copies into
    /// the log: what a failure said is lost if the process ends first, so
    /// this waits, a second at most, until the pipe is empty and the line
    /// written. It ends without the C library's exit handlers, which destroy
    /// what the system's drawing threads still use.
    #[cfg(target_os = "android")]
    fn leave_app(code: i32) -> ! {
        unsafe extern "C" {
            fn ioctl(fd: c_int, request: c_int, ...) -> c_int;
            fn usleep(micros: u32) -> c_int;
            fn _exit(code: c_int) -> !;
        }
        const FIONREAD: c_int = 0x541b;
        // SAFETY: plain system calls; `left` outlives the call it is given to.
        unsafe {
            if fcntl(2, F_GETPIPE_SZ) > 0 {
                let mut waited = 0;
                let mut left: c_int = 0;
                while waited < 100 && ioctl(2, FIONREAD, &raw mut left) == 0 && left > 0 {
                    usleep(10_000);
                    waited += 1;
                }
                usleep(50_000);
            }
            _exit(code)
        }
    }

    /// Sets the system's allocator. On glibc a block above a threshold is
    /// a mapping of its own, which goes back to the system when freed; the
    /// threshold adapts, but only up, one freed block at a time (to 32 MiB
    /// at most), so what a program holds after freeing depends on the
    /// order it freed in. Here it is fixed at 1 MiB: blocks of that size
    /// or more are mappings, which the runtime keeps for the next request
    /// of their size within the program's peak (`pool.rs`, `HUGE_FROM`),
    /// and smaller ones come from the heap, which gives memory back to the
    /// system only above 128 MiB free at its end, so that a loop's blocks
    /// are found again without page faults. The number of arenas is left
    /// alone: with a single one the page faults and the peak were lower
    /// still, but tasks that allocate at the same time ran 3.6 times
    /// slower on four carriers.
    /// Left alone when `GLIBC_TUNABLES` is set: the person running the
    /// program chose.
    /// Gives the free memory of the C library's heap back to the system,
    /// where the library has a call for it.
    pub fn trim() {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        // SAFETY: `malloc_trim` takes any value.
        unsafe {
            malloc_trim(0);
        }
    }

    pub fn tune_allocator() {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        // SAFETY: `mallopt` takes any values and `getenv` a C string.
        unsafe {
            if !getenv(c"GLIBC_TUNABLES".as_ptr()).is_null() {
                return;
            }
            const M_TRIM_THRESHOLD: c_int = -1;
            const M_MMAP_THRESHOLD: c_int = -3;
            const M_TOP_PAD: c_int = -2;
            mallopt(M_MMAP_THRESHOLD, 1 << 20);
            mallopt(M_TRIM_THRESHOLD, 128 << 20);
            // The heap grows by a megabyte at a time, not by 128 kilobytes:
            // a program that builds a large table asks the system eight times
            // less often, and is given larger pages. What it doesn't touch
            // takes no memory.
            mallopt(M_TOP_PAD, 1 << 20);
        }
    }

    pub fn alloc(size: usize) -> *mut u8 {
        // SAFETY: `malloc` accepts any size. Its result is aligned for any
        // fundamental type, which covers every Dovy layout.
        unsafe { malloc(size.max(1)).cast() }
    }

    /// `size` bytes aligned to `align`, a power of two, never freed; null
    /// when there is no memory.
    ///
    /// On Android the memory comes from the system: `malloc`'s addresses
    /// carry a tag in their top byte on arm64 (Android 11 and later), and
    /// the pool finds a block's chunk by its address.
    #[cfg(target_os = "android")]
    pub fn alloc_aligned(size: usize, align: usize) -> *mut u8 {
        stacks_reserve(align, size.div_ceil(align))
    }

    #[cfg(not(target_os = "android"))]
    pub fn alloc_aligned(size: usize, align: usize) -> *mut u8 {
        let mut p = core::ptr::null_mut();
        // SAFETY: `p` is writable; `align` is a power of two and a
        // multiple of the pointer size.
        if unsafe { posix_memalign(&mut p, align, size) } != 0 {
            return core::ptr::null_mut();
        }
        p.cast()
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn dealloc(p: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { free(p.cast()) }
    }

    /// How many bytes the block `p` can hold.
    ///
    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn usable_size(p: *mut u8) -> usize {
        // SAFETY: guaranteed by the caller.
        unsafe { c_usable_size(p.cast()) }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
        // SAFETY: guaranteed by the caller.
        unsafe { c_realloc(p.cast(), size.max(1)).cast() }
    }

    /// Set the environment variable `name` to `value` (both with a final
    /// NUL) unless it is set: what the `python` package does before Python
    /// starts (12.11). Values read before stay valid.
    pub fn env_default(name: &[u8], value: &[u8]) {
        // SAFETY: both end with a NUL byte.
        unsafe { setenv(name.as_ptr().cast(), value.as_ptr().cast(), 0) };
    }

    /// Whether the file or directory `path` (with a final NUL) exists.
    pub fn path_exists(path: &[u8]) -> bool {
        // SAFETY: `path` ends with a NUL byte; F_OK is 0.
        unsafe { access(path.as_ptr().cast(), 0) == 0 }
    }

    /// The path of the running executable, into `buf`: its length, or 0
    /// when the system does not say.
    pub fn exe_path(buf: &mut [u8]) -> usize {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            // SAFETY: `buf` is writable for its length.
            let n = unsafe { readlink(c"/proc/self/exe".as_ptr(), buf.as_mut_ptr().cast(), buf.len()) };
            if n > 0 && (n as usize) < buf.len() { n as usize } else { 0 }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let mut size = buf.len() as u32;
            // SAFETY: `buf` is writable for `size` bytes.
            if unsafe { _NSGetExecutablePath(buf.as_mut_ptr().cast(), &mut size) } != 0 {
                return 0;
            }
            buf.iter().position(|b| *b == 0).unwrap_or(0)
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios")))]
        {
            let _ = buf;
            0
        }
    }

    /// Whether the environment variable `name` (with a final NUL) is set.
    pub fn env_set(name: &[u8]) -> bool {
        // SAFETY: `name` ends with a NUL byte.
        !unsafe { getenv(name.as_ptr().cast()) }.is_null()
    }

    /// Remove the environment variable `name` (with a final NUL): a
    /// recorded run's own, once it is copied and before any Dovy code
    /// runs (33.4).
    pub fn env_remove(name: &[u8]) {
        unsafe extern "C" {
            fn unsetenv(name: *const core::ffi::c_char) -> c_int;
        }
        // SAFETY: `name` ends with a NUL byte.
        unsafe { unsetenv(name.as_ptr().cast()) };
    }

    /// The value of the environment variable `name` (with a final NUL).
    pub fn env_value(name: &[u8]) -> Option<&'static [u8]> {
        // SAFETY: `name` ends with a NUL byte; the value is a C string
        // that stays while the environment is not changed, which the
        // runtime never does.
        unsafe {
            let p = getenv(name.as_ptr().cast());
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            Some(core::slice::from_raw_parts(p.cast(), n))
        }
    }

    #[cfg(not(target_os = "android"))]
    unsafe extern "C" {
        fn getentropy(buf: *mut c_void, len: usize) -> c_int;
    }

    /// Fill `buf` (at most 256 bytes) from the system's secure random
    /// source; false if it has none.
    #[cfg(not(target_os = "android"))]
    pub fn random_bytes(buf: &mut [u8]) -> bool {
        // SAFETY: `buf` is writable for its length, which `getentropy`
        // accepts up to 256 bytes.
        buf.len() <= 256 && unsafe { getentropy(buf.as_mut_ptr().cast(), buf.len()) } == 0
    }

    // Android's C library has `getentropy` from API level 28 only; the
    // runtime links for 26, so it asks the kernel (`getrandom`, Linux 3.17).
    #[cfg(target_os = "android")]
    unsafe extern "C" {
        fn syscall(number: core::ffi::c_long, ...) -> core::ffi::c_long;
    }

    #[cfg(all(target_os = "android", target_arch = "x86_64"))]
    const SYS_GETRANDOM: core::ffi::c_long = 318;
    #[cfg(all(target_os = "android", target_arch = "aarch64"))]
    const SYS_GETRANDOM: core::ffi::c_long = 278;
    #[cfg(all(target_os = "android", target_arch = "arm"))]
    const SYS_GETRANDOM: core::ffi::c_long = 384;
    #[cfg(all(target_os = "android", target_arch = "x86"))]
    const SYS_GETRANDOM: core::ffi::c_long = 355;

    /// Fill `buf` (at most 256 bytes) from the system's secure random
    /// source; false if it has none.
    #[cfg(target_os = "android")]
    pub fn random_bytes(buf: &mut [u8]) -> bool {
        // SAFETY: `buf` is writable for its length; `getrandom` fills up to
        // 256 bytes at once without being interrupted.
        let n = unsafe { syscall(SYS_GETRANDOM, buf.as_mut_ptr(), buf.len(), 0 as c_int) };
        buf.len() <= 256 && n == buf.len() as core::ffi::c_long
    }

    // Fiber stacks and time (chapter 11.1).

    unsafe extern "C" {
        fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> c_int;
        fn mprotect(addr: *mut c_void, len: usize, prot: c_int) -> c_int;
        fn madvise(addr: *mut u8, len: usize, advice: i32) -> i32;
        fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
        fn sched_yield() -> c_int;
        fn nanosleep(request: *const [i64; 2], left: *mut [i64; 2]) -> c_int;
    }

    /// Gives the rest of this thread's time slice to another thread.
    pub fn yield_thread() {
        // SAFETY: no arguments; it cannot fail in a way that matters here.
        unsafe { sched_yield() };
    }

    /// Puts this thread to sleep for a tenth of a millisecond.
    pub fn nap() {
        // Seconds and nanoseconds.
        let short = [0i64, 100_000];
        // SAFETY: `short` is a valid time; what is left of it is not asked.
        unsafe { nanosleep(&short, core::ptr::null_mut()) };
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
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const CLOCK_PROCESS_CPUTIME_ID: c_int = 12;
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    const CLOCK_PROCESS_CPUTIME_ID: c_int = 2;

    /// Memory for a stack of `size` bytes (a multiple of the page size),
    /// whose lowest page faults when touched; null when there is none.
    pub fn stack_alloc(size: usize) -> *mut u8 {
        // SAFETY: an anonymous private mapping of a fresh range.
        let p = unsafe { mmap(core::ptr::null_mut(), size, PROT_RW, MAP_PRIVATE | MAP_ANON, -1, 0) };
        if p as isize == -1 {
            return core::ptr::null_mut();
        }
        // SAFETY: the first page belongs to the mapping just made. A stack
        // with no guard (the system has a limit of mappings) is no stack.
        unsafe {
            if mprotect(p, GUARD, PROT_NONE) != 0 {
                munmap(p, size);
                return core::ptr::null_mut();
            }
        }
        p.cast()
    }

    /// # Safety
    /// `p` must come from `stack_alloc(size)`.
    pub unsafe fn stack_free(p: *mut u8, size: usize) {
        // SAFETY: guaranteed by the caller.
        unsafe { munmap(p.cast(), size) };
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe extern "C" {
        fn mremap(addr: *mut c_void, old: usize, new: usize, flags: c_int, ...) -> *mut c_void;
    }

    /// A mapping of `len` bytes (a multiple of the page size) for a block
    /// that grows: a new one when `old` is null, else the mapping `old` of
    /// `old_len` bytes made `len` long, moved if it must be, its bytes
    /// kept. Null when there is no memory, `old` then being as it was, and
    /// always where the system does not lengthen mappings.
    ///
    /// # Safety
    /// `old` is null or came from here with `old_len`, and nothing else
    /// uses it.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub unsafe fn remap(old: *mut u8, old_len: usize, len: usize) -> *mut u8 {
        const MREMAP_MAYMOVE: c_int = 1;
        // SAFETY: a fresh anonymous mapping, or the caller's own.
        let p = unsafe {
            if old.is_null() {
                mmap(core::ptr::null_mut(), len, PROT_RW, MAP_PRIVATE | MAP_ANON, -1, 0)
            } else {
                mremap(old.cast(), old_len, len, MREMAP_MAYMOVE)
            }
        };
        if p as isize == -1 { core::ptr::null_mut() } else { p.cast() }
    }

    /// # Safety
    /// As the other `remap`; it never gives a mapping.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    pub unsafe fn remap(_old: *mut u8, _old_len: usize, _len: usize) -> *mut u8 {
        core::ptr::null_mut()
    }

    /// Ask for the two-megabyte pages inside `len` bytes at `p`, where
    /// the system gives them only to memory that asks (Linux with
    /// transparent huge pages set to `madvise`, its usual setting).
    pub fn advise_large(p: *mut u8, len: usize) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            const TWO_MB: usize = 2 << 20;
            const MADV_HUGEPAGE: c_int = 14;
            let first = (p as usize).next_multiple_of(TWO_MB);
            let end = (p as usize + len) & !(TWO_MB - 1);
            if end > first {
                // SAFETY: advice on a range inside the caller's block; the
                // system may ignore it.
                unsafe { madvise(first as *mut u8, end - first, MADV_HUGEPAGE) };
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _ = (p, len);
    }

    /// # Safety
    /// `p` must come from `remap` with `len`, and nothing uses it.
    pub unsafe fn unmap(p: *mut u8, len: usize) {
        // SAFETY: guaranteed by the caller.
        unsafe { munmap(p.cast(), len) };
    }

    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    const MAP_NORESERVE: c_int = 0x40;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    const MAP_NORESERVE: c_int = 0x4000;
    /// Give the pages back now; they read as zeros when touched again.
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    const MADV_GIVE_BACK: c_int = 5;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    const MADV_GIVE_BACK: c_int = 4;

    /// Addresses for `count` stacks of `size` bytes each (a power of two),
    /// the first at a multiple of `size`: memory is taken page by page as
    /// the stacks are touched, and no page faults. Null when the system
    /// has no addresses left.
    pub fn stacks_reserve(size: usize, count: usize) -> *mut u8 {
        let len = size * count;
        // One stack more, so that a multiple of `size` is inside.
        // SAFETY: an anonymous private mapping of a fresh range.
        let p =
            unsafe { mmap(core::ptr::null_mut(), len + size, PROT_RW, MAP_PRIVATE | MAP_ANON | MAP_NORESERVE, -1, 0) };
        if p as isize == -1 {
            return core::ptr::null_mut();
        }
        let at = p as usize;
        let first = (at + size - 1) & !(size - 1);
        // SAFETY: both ranges are parts of the mapping just made, outside
        // the stacks kept.
        unsafe {
            if first > at {
                munmap(p, first - at);
            }
            let end = first + len;
            if at + len + size > end {
                munmap(end as *mut c_void, at + len + size - end);
            }
            // A stack takes the pages it touches, not two megabytes at
            // the first one.
            #[cfg(any(target_os = "linux", target_os = "android"))]
            madvise(first as *mut u8, len, 15);
        }
        first as *mut u8
    }

    /// Make the lowest bytes of a stack fault when touched.
    ///
    /// # Safety
    /// `p` must be the lowest address of a stack this module mapped.
    pub unsafe fn stack_guard(p: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { mprotect(p.cast(), GUARD, PROT_NONE) };
    }

    /// Give the memory of a stack back to the system and keep its
    /// addresses, above its lowest `skip` bytes.
    ///
    /// # Safety
    /// `p` must be a stack of `size` bytes this module mapped, which
    /// nothing uses.
    pub unsafe fn stack_discard(p: *mut u8, skip: usize, size: usize) {
        // SAFETY: guaranteed by the caller.
        unsafe { madvise(p.add(skip), size - skip, MADV_GIVE_BACK) };
    }

    /// Nanoseconds on a clock that never goes back.
    pub fn now() -> u64 {
        let mut ts = Timespec { sec: 0, nsec: 0 };
        // SAFETY: `ts` is writable.
        unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
        ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
    }

    /// Nanoseconds of processor time the process has used, on every thread.
    pub fn cpu_time() -> u64 {
        let mut ts = Timespec { sec: 0, nsec: 0 };
        // SAFETY: `ts` is writable.
        unsafe { clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
        ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
    }

    /// Nanoseconds since 1970-01-01 UTC on the system's clock.
    pub fn wall_now() -> i64 {
        let mut ts = Timespec { sec: 0, nsec: 0 };
        // SAFETY: `ts` is writable.
        unsafe { clock_gettime(CLOCK_REALTIME, &mut ts) };
        (ts.sec as i64).saturating_mul(1_000_000_000).saturating_add(ts.nsec as i64)
    }

    // Threads, locks and thread-local data, for the scheduler.

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    type Key = core::ffi::c_ulong;
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    type Key = core::ffi::c_uint;

    unsafe extern "C" {
        fn pthread_attr_init(attr: *mut c_void) -> c_int;
        fn pthread_attr_setstack(attr: *mut c_void, stack: *mut c_void, size: usize) -> c_int;
        fn pthread_attr_destroy(attr: *mut c_void) -> c_int;
        fn pthread_create(
            t: *mut usize,
            attr: *const c_void,
            f: extern "C" fn(*mut c_void) -> *mut c_void,
            arg: *mut c_void,
        ) -> c_int;
        fn pthread_detach(t: usize) -> c_int;
        fn pthread_mutex_init(m: *mut c_void, attr: *const c_void) -> c_int;
        fn pthread_mutex_lock(m: *mut c_void) -> c_int;
        fn pthread_mutex_trylock(m: *mut c_void) -> c_int;
        fn pthread_mutex_unlock(m: *mut c_void) -> c_int;
        fn pthread_cond_init(c: *mut c_void, attr: *const c_void) -> c_int;
        fn pthread_cond_wait(c: *mut c_void, m: *mut c_void) -> c_int;
        fn pthread_cond_timedwait(c: *mut c_void, m: *mut c_void, abstime: *const Timespec) -> c_int;
        fn pthread_cond_signal(c: *mut c_void) -> c_int;
        fn pthread_key_create(key: *mut Key, dtor: *const c_void) -> c_int;
        fn pthread_getspecific(key: Key) -> *mut c_void;
        fn pthread_setspecific(key: Key, v: *const c_void) -> c_int;
        fn sysconf(name: c_int) -> core::ffi::c_long;
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const SC_NPROCESSORS_ONLN: c_int = 58;
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    const SC_NPROCESSORS_ONLN: c_int = 84;
    const CLOCK_REALTIME: c_int = 0;
    /// Enough for a `pthread_mutex_t` or `pthread_cond_t` on every target.
    const SYNC_BYTES: usize = 64;

    /// How many cores' time a container gives this process at most
    /// (`docker --cpus`, a limit in Kubernetes), rounded up, or a number
    /// that no machine has: `cpu.max` of its control group, as a container
    /// sees it, or the two files of version 1.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn cpu_quota() -> usize {
        // The first two numbers of a file, 0 for what is not one (`max`).
        fn numbers(path: &core::ffi::CStr) -> Option<(u64, u64)> {
            unsafe extern "C" {
                fn open(path: *const core::ffi::c_char, flags: c_int, ...) -> c_int;
                fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
                fn close(fd: c_int) -> c_int;
            }
            const CLOEXEC: c_int = 0o2000000;
            let mut text = [0u8; 64];
            // SAFETY: a path that ends in 0; `text` has the room said.
            let n = unsafe {
                let fd = open(path.as_ptr(), CLOEXEC);
                if fd < 0 {
                    return None;
                }
                let n = read(fd, text.as_mut_ptr().cast(), text.len());
                close(fd);
                n
            };
            let mut found = text[..usize::try_from(n).ok()?].split(|b| b.is_ascii_whitespace()).map(|word| {
                word.iter().try_fold(0u64, |n, b| {
                    let digit = b.is_ascii_digit().then(|| u64::from(b - b'0'))?;
                    n.checked_mul(10)?.checked_add(digit)
                })
            });
            Some((found.next()?.unwrap_or(0), found.next().flatten().unwrap_or(0)))
        }
        let (quota, period) = match numbers(c"/sys/fs/cgroup/cpu.max") {
            Some(both) => both,
            None => (
                numbers(c"/sys/fs/cgroup/cpu/cpu.cfs_quota_us").map_or(0, |n| n.0),
                numbers(c"/sys/fs/cgroup/cpu/cpu.cfs_period_us").map_or(0, |n| n.0),
            ),
        };
        if quota == 0 || period == 0 { usize::MAX } else { quota.div_ceil(period) as usize }
    }

    /// The cores this process may run on: those of the machine, or the fewer
    /// ones it was given (`taskset`, `docker --cpuset-cpus`). More threads
    /// than that only take turns.
    pub fn cpu_count() -> usize {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            unsafe extern "C" {
                fn sched_getaffinity(pid: c_int, size: usize, mask: *mut u64) -> c_int;
            }
            // Room for 8,192 cores; the call fails on a machine with more.
            let mut mask = [0u64; 128];
            // SAFETY: `mask` is writable and as large as said.
            if unsafe { sched_getaffinity(0, core::mem::size_of_val(&mask), mask.as_mut_ptr()) } == 0 {
                let given: u32 = mask.iter().map(|w| w.count_ones()).sum();
                if given > 0 {
                    return (given as usize).min(cpu_quota());
                }
            }
        }
        // SAFETY: always safe to call.
        (unsafe { sysconf(SC_NPROCESSORS_ONLN) }).max(1) as usize
    }

    pub fn lock_new() -> *mut u8 {
        let m = alloc(SYNC_BYTES);
        // SAFETY: `m` is fresh memory large enough for a mutex.
        unsafe { pthread_mutex_init(m.cast(), core::ptr::null()) };
        m
    }

    /// # Safety
    /// `m` must come from `lock_new`.
    pub unsafe fn lock(m: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { pthread_mutex_lock(m.cast()) };
    }

    /// Take `m` if it is free; whether it was.
    ///
    /// # Safety
    /// `m` must come from `lock_new`.
    pub unsafe fn try_lock(m: *mut u8) -> bool {
        // SAFETY: guaranteed by the caller.
        unsafe { pthread_mutex_trylock(m.cast()) == 0 }
    }

    /// # Safety
    /// `m` must be held by this thread.
    pub unsafe fn unlock(m: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { pthread_mutex_unlock(m.cast()) };
    }

    pub fn cond_new() -> *mut u8 {
        let c = alloc(SYNC_BYTES);
        // SAFETY: `c` is fresh memory large enough for a condition.
        unsafe { pthread_cond_init(c.cast(), core::ptr::null()) };
        c
    }

    /// Wait until signalled, at most `nanos` when given, with `m` released
    /// meanwhile.
    ///
    /// # Safety
    /// `c` must come from `cond_new`, and `m` be held by this thread.
    pub unsafe fn cond_wait(c: *mut u8, m: *mut u8, nanos: Option<u64>) {
        // SAFETY: guaranteed by the caller.
        unsafe {
            match nanos {
                None => {
                    pthread_cond_wait(c.cast(), m.cast());
                }
                Some(n) => {
                    let mut ts = Timespec { sec: 0, nsec: 0 };
                    clock_gettime(CLOCK_REALTIME, &mut ts);
                    let total = ts.nsec as u64 + n % 1_000_000_000;
                    ts.sec += (n / 1_000_000_000 + total / 1_000_000_000) as i64;
                    ts.nsec = (total % 1_000_000_000) as i64;
                    pthread_cond_timedwait(c.cast(), m.cast(), &ts);
                }
            }
        }
    }

    /// # Safety
    /// `c` must come from `cond_new`.
    pub unsafe fn cond_signal(c: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { pthread_cond_signal(c.cast()) };
    }

    extern "C" fn thread_main(arg: *mut c_void) -> *mut c_void {
        // SAFETY: `arg` is the pair `thread_spawn` made.
        unsafe {
            let pair = arg.cast::<(fn(*mut u8), *mut u8)>();
            let (f, a) = pair.read();
            dealloc(pair.cast());
            fault_thread();
            f(a);
        }
        core::ptr::null_mut()
    }

    /// Start a thread running `f(arg)`.
    pub fn thread_spawn(f: fn(*mut u8), arg: *mut u8) -> bool {
        // From here on, counts that threads share are changed atomically.
        crate::SOLO.store(false, core::sync::atomic::Ordering::SeqCst);
        let pair = alloc(core::mem::size_of::<(fn(*mut u8), *mut u8)>()).cast::<(fn(*mut u8), *mut u8)>();
        let mut t = 0usize;
        // SAFETY: `pair` is fresh memory for the pair; the thread frees it.
        unsafe {
            pair.write((f, arg));
            // Where compiled code checks its stack, a thread's stack is
            // laid out for the check like any other: the thread may run
            // compiled code (the release of an object, a blocking call).
            let mut attr = [0u64; 16];
            let mut given: *const c_void = core::ptr::null();
            if crate::fiber::CHECKED {
                let stack = crate::fiber::stack_forever();
                if !stack.is_null()
                    && pthread_attr_init(attr.as_mut_ptr().cast()) == 0
                    && pthread_attr_setstack(attr.as_mut_ptr().cast(), stack.cast(), crate::fiber::STACK_SIZE) == 0
                {
                    given = attr.as_ptr().cast();
                }
            }
            let failed = pthread_create(&mut t, given, thread_main, pair.cast()) != 0;
            if !given.is_null() {
                pthread_attr_destroy(attr.as_mut_ptr().cast());
            }
            if failed {
                dealloc(pair.cast());
                return false;
            }
            pthread_detach(t);
        }
        true
    }

    // Stack overflow (chapter 9.6). A stack ends in pages that fault when
    // touched: the fiber stacks' own (`stack_alloc`), and the system's
    // under a thread's stack. A handler for that fault, which runs on a
    // stack of its own, tells an overflow by where the fault is (just
    // under the stack pointer) and reports it as a failure.

    /// Wait until no one can write to the standard input any more, noticed
    /// within a second. False when it is not something that tells.
    pub fn input_closed() -> bool {
        #[repr(C)]
        struct Asked {
            fd: c_int,
            events: i16,
            revents: i16,
        }
        unsafe extern "C" {
            // The count is an `unsigned` or an `unsigned long`: one word
            // of the call either way.
            fn poll(asked: *mut Asked, count: usize, millis: c_int) -> c_int;
        }
        const POLLHUP: i16 = 0x10;
        loop {
            // Asked for by name: macOS reports it only then.
            let mut asked = Asked { fd: 0, events: POLLHUP, revents: 0 };
            // SAFETY: `asked` is one entry, alive during the call.
            let n = unsafe { poll(&mut asked, 1, 1000) };
            if n > 0 {
                return asked.revents & POLLHUP != 0;
            }
            // Asked again each second: once data went through the pipe,
            // a call of macOS that is already waiting misses its end.
        }
    }

    /// End the program at once with `code`, running nothing else: safe in
    /// a signal handler.
    pub fn exit_now(code: i32) -> ! {
        unsafe extern "C" {
            fn _exit(code: c_int) -> !;
        }
        // SAFETY: always safe to call.
        unsafe { _exit(code) }
    }

    #[cfg(any(
        all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
        all(any(target_os = "macos", target_os = "ios"), any(target_arch = "x86_64", target_arch = "aarch64")),
    ))]
    mod fault {
        use super::{GUARD, MAP_ANON, MAP_PRIVATE, PROT_RW, SIGPROF, mmap};
        use core::ffi::c_int;
        use core::sync::atomic::{AtomicUsize, Ordering};

        #[cfg(target_os = "linux")]
        mod os {
            use core::ffi::{c_int, c_void};
            pub const SIGBUS: c_int = 7;
            pub const SA_SIGINFO: c_int = 4;
            pub const SA_ONSTACK: c_int = 0x0800_0000;
            pub const SA_RESTART: c_int = 0x1000_0000;
            /// Where `siginfo_t` holds the address of the fault.
            pub const SI_ADDR: usize = 16;
            #[repr(C)]
            pub struct SigAction {
                pub handler: usize,
                pub mask: [u64; 16],
                pub flags: c_int,
                pub restorer: usize,
            }
            pub const DEFAULT: SigAction = SigAction { handler: 0, mask: [0; 16], flags: 0, restorer: 0 };
            /// The set of one signal.
            pub const fn only(sig: c_int) -> [u64; 16] {
                let mut mask = [0; 16];
                mask[0] = 1 << (sig - 1);
                mask
            }
            #[repr(C)]
            pub struct Stack {
                pub sp: *mut c_void,
                pub flags: c_int,
                pub size: usize,
            }
            /// The program counter, stack pointer and frame pointer the
            /// fault interrupted, from the handler's `ucontext_t`.
            ///
            /// # Safety
            /// `ctx` must be the third argument of a `SA_SIGINFO` handler.
            pub unsafe fn registers(ctx: *const u8) -> (usize, usize, usize) {
                // SAFETY: the offsets of `uc_mcontext`'s registers in the
                // kernel's layout, which the C libraries share.
                unsafe {
                    let at = |off: usize| ctx.add(off).cast::<usize>().read_unaligned();
                    // gregs start at 40: REG_RIP 16, REG_RSP 15, REG_RBP 10.
                    #[cfg(target_arch = "x86_64")]
                    return (at(40 + 16 * 8), at(40 + 15 * 8), at(40 + 10 * 8));
                    // mcontext starts at 176: fault_address, x0..x30, sp, pc.
                    #[cfg(target_arch = "aarch64")]
                    return (at(184 + 32 * 8), at(184 + 31 * 8), at(184 + 29 * 8));
                }
            }
            /// The link register then, 0 where there is none.
            ///
            /// # Safety
            /// As for [`registers`].
            pub unsafe fn link(ctx: *const u8) -> usize {
                // SAFETY: as in `registers`: x30.
                #[cfg(target_arch = "aarch64")]
                return unsafe { ctx.add(184 + 30 * 8).cast::<usize>().read_unaligned() };
                #[cfg(not(target_arch = "aarch64"))]
                {
                    let _ = ctx;
                    0
                }
            }
            /// Where the general registers are, and how many.
            ///
            /// # Safety
            /// As for [`registers`].
            pub unsafe fn general(ctx: *const u8) -> (*const usize, usize) {
                let (at, n) = if cfg!(target_arch = "aarch64") { (184, 31) } else { (40, 16) };
                // SAFETY: as in `registers`.
                (unsafe { ctx.add(at) }.cast(), n)
            }
        }

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        mod os {
            use core::ffi::{c_int, c_void};
            pub const SIGBUS: c_int = 10;
            pub const SA_SIGINFO: c_int = 0x40;
            pub const SA_ONSTACK: c_int = 1;
            pub const SA_RESTART: c_int = 2;
            pub const SI_ADDR: usize = 24;
            #[repr(C)]
            pub struct SigAction {
                pub handler: usize,
                pub mask: u32,
                pub flags: c_int,
            }
            pub const DEFAULT: SigAction = SigAction { handler: 0, mask: 0, flags: 0 };
            /// The set of one signal.
            pub const fn only(sig: c_int) -> u32 {
                1 << (sig - 1)
            }
            #[repr(C)]
            pub struct Stack {
                pub sp: *mut c_void,
                pub size: usize,
                pub flags: c_int,
            }
            /// As on Linux.
            ///
            /// # Safety
            /// `ctx` must be the third argument of a `SA_SIGINFO` handler.
            pub unsafe fn registers(ctx: *const u8) -> (usize, usize, usize) {
                // SAFETY: `uc_mcontext` is the pointer at 48; it holds the
                // exception state (16 bytes), then the thread state.
                unsafe {
                    let m = ctx.add(48).cast::<*const u8>().read_unaligned();
                    let at = |off: usize| m.add(off).cast::<usize>().read_unaligned();
                    // rax rbx rcx rdx rdi rsi rbp rsp r8..r15 rip
                    #[cfg(target_arch = "x86_64")]
                    return (at(16 + 16 * 8), at(16 + 7 * 8), at(16 + 6 * 8));
                    // x0..x28, fp, lr, sp, pc
                    #[cfg(target_arch = "aarch64")]
                    return (at(16 + 32 * 8), at(16 + 31 * 8), at(16 + 29 * 8));
                }
            }
            /// As on Linux.
            ///
            /// # Safety
            /// As for [`registers`].
            pub unsafe fn link(ctx: *const u8) -> usize {
                // SAFETY: as in `registers`: lr.
                #[cfg(target_arch = "aarch64")]
                return unsafe {
                    ctx.add(48).cast::<*const u8>().read_unaligned().add(16 + 30 * 8).cast::<usize>().read_unaligned()
                };
                #[cfg(not(target_arch = "aarch64"))]
                {
                    let _ = ctx;
                    0
                }
            }
            /// As on Linux.
            ///
            /// # Safety
            /// As for [`registers`].
            pub unsafe fn general(ctx: *const u8) -> (*const usize, usize) {
                // SAFETY: as in `registers`.
                let m = unsafe { ctx.add(48).cast::<*const u8>().read_unaligned().add(16) };
                (m.cast(), if cfg!(target_arch = "aarch64") { 31 } else { 16 })
            }
        }

        const SIGSEGV: c_int = 11;
        /// The bytes of the stack a thread handles faults on.
        const HANDLER_STACK: usize = 64 * 1024;
        /// How far under the stack pointer a fault is still an overflow:
        /// a function may reach that far into its new frame first.
        const REACH: usize = 256 * 1024;

        unsafe extern "C" {
            fn sigaction(sig: c_int, new: *const os::SigAction, old: *mut os::SigAction) -> c_int;
            fn sigaltstack(new: *const os::Stack, old: *mut os::Stack) -> c_int;
            fn raise(sig: c_int) -> c_int;
        }

        /// What reports an overflow, given the program counter and frame
        /// pointer it interrupted; it does not return.
        static REPORT: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn on_fault(sig: c_int, info: *const u8, ctx: *const u8) {
            // SAFETY: the arguments of a `SA_SIGINFO` handler.
            let (addr, (pc, sp, fp)) =
                unsafe { (info.add(os::SI_ADDR).cast::<usize>().read_unaligned(), os::registers(ctx)) };
            let report = REPORT.load(Ordering::Relaxed);
            if report != 0 && addr < sp.saturating_add(GUARD) && addr.saturating_add(REACH) >= sp {
                // SAFETY: `REPORT` holds a `fn(usize, usize) -> !`.
                let report: fn(usize, usize) -> ! = unsafe { core::mem::transmute(report) };
                report(pc, fp);
            }
            // A handler that was there before, such as the Go runtime's of
            // a Go archive linked into the program (chapter 15.11), which
            // turns a fault in Go code into a Go panic: it gets the fault.
            let prev = if sig == SIGSEGV { &PREV_SEGV } else { &PREV_BUS };
            let handler = prev[0].load(Ordering::Relaxed);
            if handler > 1 {
                // SAFETY: the handler and its flags as `sigaction` gave them.
                unsafe {
                    if prev[1].load(Ordering::Relaxed) as c_int & os::SA_SIGINFO != 0 {
                        let f: unsafe extern "C" fn(c_int, *const u8, *const u8) = core::mem::transmute(handler);
                        f(sig, info, ctx);
                    } else {
                        let f: unsafe extern "C" fn(c_int) = core::mem::transmute(handler);
                        f(sig);
                    }
                }
                return;
            }
            // Any other fault, or the signal sent by something else, ends
            // the program as it would have without this handler: with the
            // default action back, the signal is raised again, and it
            // arrives when this handler returns. (The signal's code cannot
            // tell the two apart on every system.)
            crate::flight::ended();
            crate::record::ended(crate::FAILURE_STATUS, true);
            // SAFETY: `DEFAULT` is the default action.
            unsafe {
                sigaction(sig, &os::DEFAULT, core::ptr::null_mut());
                raise(sig);
            }
        }

        /// Run `handler` when `sig` arrives, on the thread's handler
        /// stack where it has one (a fiber's own stack may be nearly
        /// full), restarting the system call the signal interrupted.
        pub fn handle(sig: c_int, handler: unsafe extern "C" fn(c_int)) {
            let mut action = os::DEFAULT;
            action.handler = handler as *const () as usize;
            action.flags = os::SA_ONSTACK | os::SA_RESTART;
            // SAFETY: `action` is a complete `struct sigaction`.
            unsafe { sigaction(sig, &action, core::ptr::null_mut()) };
        }

        /// Run `handler`, given the signal's information and the registers
        /// it interrupted, when `sig` arrives; false, changing nothing,
        /// when the program or its parent chose another action for it.
        pub fn handle_free(sig: c_int, handler: unsafe extern "C" fn(c_int, *const u8, *const u8)) -> bool {
            let mut action = os::DEFAULT;
            action.handler = handler as *const () as usize;
            action.flags = os::SA_SIGINFO | os::SA_ONSTACK | os::SA_RESTART;
            // A look at this thread's stack waits until the handler is
            // done: `SIGQUIT` wakes the thread that asks for one, which may
            // do so at once, and would find the handler and its own stack
            // in place of the fiber's.
            action.mask = os::only(SIGPROF);
            let mut old = os::DEFAULT;
            // SAFETY: `action` and `old` are complete `struct sigaction`s.
            unsafe {
                if sigaction(sig, core::ptr::null(), &mut old) != 0 {
                    return false;
                }
                old.handler == action.handler
                    || (old.handler == 0 && sigaction(sig, &action, core::ptr::null_mut()) == 0)
            }
        }

        pub use os::{general, link, registers};

        /// Give `sig` its default action back and send it to the program
        /// again: it arrives when the handler that called returns.
        pub fn again(sig: c_int) {
            // SAFETY: `DEFAULT` is the default action; both calls are
            // safe in a signal handler.
            unsafe {
                sigaction(sig, &os::DEFAULT, core::ptr::null_mut());
                raise(sig);
            }
        }

        /// Give this thread the stack its fault handler runs on.
        pub fn thread() {
            if REPORT.load(Ordering::Relaxed) == 0 {
                return;
            }
            // SAFETY: an anonymous private mapping of a fresh range, kept
            // for the life of the thread.
            unsafe {
                let p = mmap(core::ptr::null_mut(), HANDLER_STACK, PROT_RW, MAP_PRIVATE | MAP_ANON, -1, 0);
                if p as isize != -1 {
                    sigaltstack(&os::Stack { sp: p, flags: 0, size: HANDLER_STACK }, core::ptr::null_mut());
                }
            }
        }

        /// The handler of `SIGSEGV` and of `SIGBUS` before the runtime's,
        /// and its flags: faults that are not overflows go to it.
        static PREV_SEGV: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
        static PREV_BUS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

        /// Report stack overflows of the program's threads with `report`.
        pub fn init(report: fn(usize, usize) -> !) {
            REPORT.store(report as usize, Ordering::Relaxed);
            thread();
            let mut action = os::DEFAULT;
            action.handler = on_fault as *const () as usize;
            action.flags = os::SA_SIGINFO | os::SA_ONSTACK;
            for (sig, prev) in [(SIGSEGV, &PREV_SEGV), (os::SIGBUS, &PREV_BUS)] {
                let mut old = os::DEFAULT;
                // SAFETY: `action` and `old` are complete `struct sigaction`s.
                unsafe { sigaction(sig, &action, &mut old) };
                if old.handler != action.handler {
                    prev[1].store(old.flags as usize, Ordering::Relaxed);
                    prev[0].store(old.handler, Ordering::Relaxed);
                }
            }
        }
    }

    #[cfg(not(any(
        all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
        all(any(target_os = "macos", target_os = "ios"), any(target_arch = "x86_64", target_arch = "aarch64")),
    )))]
    mod fault {
        use core::ffi::c_int;

        unsafe extern "C" {
            fn signal(sig: c_int, handler: usize) -> usize;
            fn raise(sig: c_int) -> c_int;
        }

        pub fn thread() {}
        pub fn init(_report: fn(usize, usize) -> !) {}

        pub fn handle_free(_: c_int, _: unsafe extern "C" fn(c_int, *const u8, *const u8)) -> bool {
            false
        }

        /// # Safety
        /// None: there is nothing to read here.
        pub unsafe fn registers(_: *const u8) -> (usize, usize, usize) {
            (0, 0, 0)
        }

        /// # Safety
        /// None: there is nothing to read here.
        pub unsafe fn link(_: *const u8) -> usize {
            0
        }

        /// # Safety
        /// None: there is nothing to read here.
        pub unsafe fn general(_: *const u8) -> (*const usize, usize) {
            (core::ptr::null(), 0)
        }

        /// Run `handler` when `sig` arrives.
        pub fn handle(sig: c_int, handler: unsafe extern "C" fn(c_int)) {
            // SAFETY: `handler` is a signal handler.
            unsafe { signal(sig, handler as *const () as usize) };
        }

        /// Give `sig` its default action back and send it again.
        pub fn again(sig: c_int) {
            // SAFETY: 0 is `SIG_DFL`; both calls are safe in a handler.
            unsafe {
                signal(sig, 0);
                raise(sig);
            }
        }
    }

    /// What the system asked of the program since it began to listen: 0
    /// nothing, 1 to stop (Ctrl-C, `SIGINT`), 2 to end (`SIGTERM`).
    static ASKED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    static LISTENING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    const SIGINT: c_int = 2;
    const SIGTERM: c_int = 15;

    /// The pipe a signal the program listens for is told through: the
    /// handler writes a byte to it, and a thread that waits for those
    /// bytes wakes the fibers in `os.awaitShutdown` and in
    /// `SignalEvents.next`. A handler may do little else: it runs in the
    /// middle of any code, the scheduler's included.
    static WAKE_READ: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
    static WAKE_WRITE: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);

    unsafe extern "C" fn on_ask(sig: c_int) {
        use core::sync::atomic::Ordering;
        let kind = if sig == SIGINT { 1 } else { 2 };
        // Asked a second time, the program ends as it would have without
        // listening: whoever asks twice is not waiting any longer.
        if ASKED.compare_exchange(0, kind, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            fault::again(sig);
            return;
        }
        tell_watcher();
    }

    /// From a handler: wake the thread that wakes the fibers.
    fn tell_watcher() {
        use core::sync::atomic::Ordering;
        let fd = WAKE_WRITE.load(Ordering::SeqCst);
        if fd >= 0 {
            let byte = 1u8;
            // SAFETY: `write` is safe in a handler, and does not wait (a
            // full pipe already holds a byte that wakes the thread); the
            // code interrupted finds its `errno` as it left it.
            unsafe {
                let saved = *errno_location();
                write(fd, (&raw const byte).cast(), 1);
                *errno_location() = saved;
            }
        }
    }

    /// The thread that waits for the signals the program listens for and
    /// wakes the fibers waiting for them, which each look at what they
    /// wait for.
    fn ask_watcher(_: *mut u8) {
        use core::sync::atomic::Ordering;
        let fd = WAKE_READ.load(Ordering::SeqCst);
        let mut bytes = [0u8; 64];
        loop {
            // SAFETY: `bytes` is writable.
            let n = unsafe { read(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
            // SAFETY: errno is thread-local and always readable.
            if n < 0 && unsafe { *errno_location() } == EINTR {
                continue;
            }
            if n <= 0 {
                return;
            }
            crate::fiber::wake_asked();
        }
    }

    /// Make the pipe and its thread, once. Without them a fiber that
    /// waits looks again when its sleep ends.
    fn watch_signals() {
        use core::sync::atomic::Ordering;
        static MADE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        if MADE.swap(true, Ordering::SeqCst) {
            return;
        }
        unsafe extern "C" {
            fn pipe(fds: *mut c_int) -> c_int;
            fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        const O_NONBLOCK: c_int = 0o4000;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        const O_NONBLOCK: c_int = 4;
        let mut fds: [c_int; 2] = [-1, -1];
        // SAFETY: `fds` holds two descriptors.
        if unsafe { pipe(fds.as_mut_ptr()) } == 0 {
            // SAFETY: descriptors just made. F_SETFD with FD_CLOEXEC: the
            // programs this one starts do not get the pipe. F_SETFL: a
            // handler never waits to write.
            unsafe {
                fcntl(fds[0], 2, 1 as c_int);
                fcntl(fds[1], 2, 1 as c_int);
                fcntl(fds[1], 4, O_NONBLOCK);
            }
            WAKE_READ.store(fds[0], Ordering::SeqCst);
            if thread_spawn(ask_watcher, core::ptr::null_mut()) {
                WAKE_WRITE.store(fds[1], Ordering::SeqCst);
            }
        }
    }

    /// The signals a program may take as events of its own
    /// (`os.signals`), by kind: 1 the hang-up, 2 and 3 the two left to
    /// programs.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const EVENT_SIGNALS: [c_int; 4] = [0, 1, 10, 12];
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const EVENT_SIGNALS: [c_int; 4] = [0, 1, 30, 31];
    /// How many times each arrived since the program listens for it.
    static HEARD: [core::sync::atomic::AtomicUsize; 4] = [const { core::sync::atomic::AtomicUsize::new(0) }; 4];
    static HEARING: [core::sync::atomic::AtomicBool; 4] = [const { core::sync::atomic::AtomicBool::new(false) }; 4];

    unsafe extern "C" fn on_event(sig: c_int) {
        use core::sync::atomic::Ordering;
        for kind in 1..EVENT_SIGNALS.len() {
            if EVENT_SIGNALS[kind] == sig {
                HEARD[kind].fetch_add(1, Ordering::SeqCst);
            }
        }
        tell_watcher();
    }

    /// How many times the signal of `kind` arrived since the program
    /// listens for it, which it does from the first call: the signal no
    /// longer ends the program. 0 for a kind there is not.
    pub fn signal_count(kind: i64) -> i64 {
        use core::sync::atomic::Ordering;
        if !(1..EVENT_SIGNALS.len() as i64).contains(&kind) {
            return 0;
        }
        let kind = kind as usize;
        if !HEARING[kind].swap(true, Ordering::SeqCst) {
            watch_signals();
            fault::handle(EVENT_SIGNALS[kind], on_event);
        }
        HEARD[kind].load(Ordering::SeqCst) as i64
    }

    /// What the system asked of the program (0 nothing, 1 to stop, 2 to
    /// end). From the first call the program no longer ends by itself on
    /// the first `SIGINT` or `SIGTERM`: it is told here.
    pub fn shutdown_asked() -> i64 {
        use core::sync::atomic::Ordering;
        if !LISTENING.swap(true, Ordering::SeqCst) {
            watch_signals();
            fault::handle(SIGINT, on_ask);
            fault::handle(SIGTERM, on_ask);
        }
        ASKED.load(Ordering::SeqCst) as i64
    }

    pub use fault::{again, general, handle_free, link, registers};

    /// The signal a carrier is interrupted with, for a look at its stack.
    const SIGPROF: c_int = 27;

    /// Run `handler` when the profiler's signal, `SIGPROF`, arrives; false
    /// when the program uses that signal itself.
    pub fn handle_profile(handler: unsafe extern "C" fn(c_int, *const u8, *const u8)) -> bool {
        handle_free(SIGPROF, handler)
    }

    /// This thread, for [`interrupt`].
    pub fn thread_id() -> usize {
        unsafe extern "C" {
            fn pthread_self() -> usize;
        }
        // SAFETY: always safe to call.
        unsafe { pthread_self() }
    }

    /// Send `SIGPROF` to a thread that has not ended.
    pub fn interrupt(thread: usize) -> bool {
        unsafe extern "C" {
            fn pthread_kill(thread: usize, sig: c_int) -> c_int;
        }
        // SAFETY: the caller's thread lives.
        unsafe { pthread_kill(thread, SIGPROF) == 0 }
    }

    /// Stop this thread for `nanos` nanoseconds, less than a second.
    pub fn pause(nanos: u64) {
        unsafe extern "C" {
            fn usleep(micros: u32) -> c_int;
        }
        // SAFETY: always safe to call.
        unsafe { usleep((nanos / 1000).min(999_999) as u32) };
    }

    /// Report stack overflows as failures, from this thread on (the
    /// program's first) and on every thread `thread_spawn` starts.
    pub fn fault_init(report: fn(usize, usize) -> !) {
        fault::init(report)
    }

    fn fault_thread() {
        fault::thread()
    }

    pub fn tls_new() -> usize {
        let mut k: Key = 0;
        // SAFETY: `k` is writable.
        unsafe { pthread_key_create(&mut k, core::ptr::null()) };
        k as usize
    }

    pub fn tls_get(key: usize) -> *mut u8 {
        // SAFETY: `key` came from `tls_new`.
        unsafe { pthread_getspecific(key as Key).cast() }
    }

    pub fn tls_set(key: usize, v: *mut u8) {
        // SAFETY: `key` came from `tls_new`.
        unsafe { pthread_setspecific(key as Key, v.cast()) };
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
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn WriteFile(file: Handle, buf: *const u8, len: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn ReadFile(file: Handle, buf: *mut u8, len: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn ExitProcess(code: u32) -> !;
        fn GetModuleFileNameA(module: Handle, buf: *mut u8, size: u32) -> u32;
        fn GetFileAttributesA(path: *const u8) -> u32;
    }

    unsafe extern "C" {
        fn malloc(size: usize) -> *mut c_void;
        fn free(p: *mut c_void);
        fn _msize(p: *mut c_void) -> usize;
        fn _aligned_malloc(size: usize, align: usize) -> *mut c_void;
        fn _putenv_s(name: *const core::ffi::c_char, value: *const core::ffi::c_char) -> i32;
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

    /// Read from the standard input, blocking: the number of bytes read,
    /// 0 at its end or on an error (a closed pipe included).
    pub fn read_stdin(buf: &mut [u8]) -> usize {
        // SAFETY: GetStdHandle has no preconditions.
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let mut n = 0u32;
        let len = buf.len().min(u32::MAX as usize) as u32;
        // SAFETY: `buf` is writable for `len` bytes; no overlapped I/O.
        let ok = unsafe { ReadFile(handle, buf.as_mut_ptr(), len, &mut n, core::ptr::null_mut()) };
        if ok == 0 { 0 } else { n as usize }
    }

    /// No signal interrupts a thread here: [`crate::look`] stops it.
    pub fn handle_profile(_: unsafe extern "C" fn(i32, *const u8, *const u8)) -> bool {
        true
    }

    /// # Safety
    /// None: there is nothing to read here.
    pub unsafe fn registers(_: *const u8) -> (usize, usize, usize) {
        (0, 0, 0)
    }

    /// # Safety
    /// None: there is nothing to read here.
    pub unsafe fn link(_: *const u8) -> usize {
        0
    }

    /// # Safety
    /// None: there is nothing to read here.
    pub unsafe fn general(_: *const u8) -> (*const usize, usize) {
        (core::ptr::null(), 0)
    }

    /// The environment block of this thread, which [`crate::look`] finds its
    /// number and the bounds of its stack in.
    pub fn thread_id() -> usize {
        let v: usize;
        // SAFETY: the block's own address is a field of it on x64, and a
        // register on Arm.
        unsafe {
            #[cfg(target_arch = "x86_64")]
            core::arch::asm!("mov {}, gs:[0x30]", out(reg) v, options(nostack, readonly, preserves_flags));
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!("mov {}, x18", out(reg) v, options(nomem, nostack, preserves_flags));
        }
        v
    }

    /// Stop this thread for `nanos` nanoseconds, less than a second. The
    /// system counts in milliseconds: for less than half of one, the thread
    /// only lets others run until it is over.
    pub fn pause(nanos: u64) {
        unsafe extern "system" {
            fn Sleep(ms: u32);
        }
        if nanos >= 500_000 {
            // SAFETY: always safe to call.
            unsafe { Sleep(nanos.div_ceil(1_000_000).min(999) as u32) };
            return;
        }
        let until = now() + nanos;
        while now() < until {
            // SAFETY: as above.
            unsafe { Sleep(0) };
        }
    }

    pub fn write_stderr(bytes: &[u8]) {
        write_handle(STD_ERROR_HANDLE, bytes)
    }

    pub fn abort() -> ! {
        // SAFETY: always safe to call.
        unsafe { ExitProcess(134) }
    }

    pub fn exit(code: i32) -> ! {
        crate::record::ended(code, false);
        crate::stats::report();
        crate::diag::leaving();
        // SAFETY: always safe to call; the runtime buffers no output.
        unsafe { ExitProcess(code as u32) }
    }

    pub fn exit_now(code: i32) -> ! {
        exit(code)
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(ms: u32) -> u32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<unsafe extern "system" fn(*const Exception) -> i32>) -> usize;
        fn SetThreadStackGuarantee(size: *mut u32) -> i32;
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*const Exception) -> i32,
        ) -> *mut c_void;
    }

    /// `EXCEPTION_POINTERS`: the exception's record, whose first field is
    /// its code, and the registers it interrupted.
    #[repr(C)]
    struct Exception {
        record: *const u32,
        context: *const u8,
    }

    const STACK_OVERFLOW: u32 = 0xC000_00FD;
    /// The stack a thread keeps back for the handler of its overflow.
    const GUARANTEE: u32 = 64 * 1024;

    static REPORT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

    /// The program counter and the frame the trace starts from, as the
    /// trace walks them: the stack pointer on x64, whose unwinder finds
    /// the frames, the frame pointer on ARM64.
    ///
    /// # Safety
    /// `ctx` must be the `CONTEXT` of an exception on this architecture.
    unsafe fn interrupted(ctx: *const u8) -> (usize, usize) {
        // SAFETY: the offsets of `CONTEXT`'s fields in the system headers.
        unsafe {
            let at = |off: usize| ctx.add(off).cast::<usize>().read_unaligned();
            #[cfg(target_arch = "x86_64")]
            return (at(0xF8), at(0x98));
            // ContextFlags, Cpsr, X0..X28, Fp, Lr, Sp, Pc.
            #[cfg(target_arch = "aarch64")]
            return (at(264), at(240));
        }
    }

    /// A fault nothing handled: a stack overflow is the program's failure
    /// (chapter 9.6); any other crash says what it was and where before
    /// the system ends the program with the exception's code.
    unsafe extern "system" fn unhandled(e: *const Exception) -> i32 {
        // SAFETY: the system passes a valid record and context.
        let (code, (pc, fp)) = unsafe { (*(*e).record, interrupted((*e).context)) };
        if code == STACK_OVERFLOW {
            let report = REPORT.load(core::sync::atomic::Ordering::Relaxed);
            if report != 0 {
                // SAFETY: `REPORT` holds the `fn` `fault_init` was given.
                let report: fn(usize, usize) -> ! = unsafe { core::mem::transmute(report) };
                report(pc, fp);
            }
        }
        crate::crashed(code, pc, fp);
        0 // EXCEPTION_CONTINUE_SEARCH: the system ends the program.
    }

    /// The overflow of a fiber's stack. The system calls `unhandled` from
    /// the first frame of a thread, which a fiber's stack does not have, so
    /// this handler, called before any frame is looked at, passes it on.
    /// Overflows of a thread's own stack are left to the frames.
    unsafe extern "system" fn fiber_overflow(e: *const Exception) -> i32 {
        // SAFETY: the system passes a valid record and context.
        unsafe {
            if *(*e).record == STACK_OVERFLOW && crate::fiber::memory_of_current().1 != 0 {
                return unhandled(e);
            }
        }
        0 // EXCEPTION_CONTINUE_SEARCH
    }

    /// Keep stack back on this thread for the handler of its overflow.
    fn fault_thread() {
        let mut size = GUARANTEE;
        // SAFETY: `size` is a valid in/out pointer.
        unsafe { SetThreadStackGuarantee(&mut size) };
    }

    /// Report stack overflows as failures, and other crashes with what
    /// they were and a trace, from this thread on (the program's first)
    /// and on every thread `thread_spawn` starts; the system finds the
    /// overflow of a fiber's stack in the same way (`stack_reserve`).
    ///
    /// At the start of the program, timers are made to fire to the
    /// millisecond, not Windows' default 15.6 ms tick, so that `sleep`,
    /// deadlines and timeouts keep the time they ask for, as elsewhere.
    pub fn fault_init(report: fn(usize, usize) -> !) {
        REPORT.store(report as usize, core::sync::atomic::Ordering::Relaxed);
        fault_thread();
        // SAFETY: `unhandled` lives as long as the program; no
        // preconditions otherwise. The period lasts as long as the process.
        unsafe {
            SetUnhandledExceptionFilter(Some(unhandled));
            AddVectoredExceptionHandler(0, fiber_overflow);
            timeBeginPeriod(1);
        }
    }

    /// Nothing to set here.
    pub fn tune_allocator() {}

    pub fn trim() {}

    pub fn alloc(size: usize) -> *mut u8 {
        // SAFETY: `malloc` accepts any size; its result is 16-byte aligned on
        // 64-bit Windows, which covers every Dovy layout.
        unsafe { malloc(size.max(1)).cast() }
    }

    /// `size` bytes aligned to `align`, a power of two, never freed; null
    /// when there is no memory.
    pub fn alloc_aligned(size: usize, align: usize) -> *mut u8 {
        // SAFETY: `align` is a power of two.
        unsafe { _aligned_malloc(size, align).cast() }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn dealloc(p: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { free(p.cast()) }
    }

    /// How many bytes the block `p` can hold.
    ///
    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn usable_size(p: *mut u8) -> usize {
        // SAFETY: guaranteed by the caller.
        unsafe { _msize(p.cast()) }
    }

    /// # Safety
    /// `p` must come from `alloc` and not be freed yet.
    pub unsafe fn realloc(p: *mut u8, size: usize) -> *mut u8 {
        // SAFETY: guaranteed by the caller.
        unsafe { c_realloc(p.cast(), size.max(1)).cast() }
    }

    /// Set the environment variable `name` to `value` (both with a final
    /// NUL) unless it is set.
    pub fn env_default(name: &[u8], value: &[u8]) {
        if !env_set(name) {
            // SAFETY: both end with a NUL byte.
            unsafe { _putenv_s(name.as_ptr().cast(), value.as_ptr().cast()) };
        }
    }

    /// Whether the file or directory `path` (with a final NUL) exists.
    pub fn path_exists(path: &[u8]) -> bool {
        // SAFETY: `path` ends with a NUL byte.
        unsafe { GetFileAttributesA(path.as_ptr()) != u32::MAX }
    }

    /// The path of the running executable, into `buf`: its length, or 0.
    pub fn exe_path(buf: &mut [u8]) -> usize {
        // SAFETY: `buf` is writable for its length.
        let n = unsafe { GetModuleFileNameA(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n < buf.len() { n } else { 0 }
    }

    /// Whether the environment variable `name` (with a final NUL) is set.
    pub fn env_set(name: &[u8]) -> bool {
        // SAFETY: `name` ends with a NUL byte.
        !unsafe { getenv(name.as_ptr().cast()) }.is_null()
    }

    /// Remove the environment variable `name` (with a final NUL): a
    /// recorded run's own, once it is copied (33.4).
    pub fn env_remove(name: &[u8]) {
        // SAFETY: both end with a NUL byte; an empty value removes it.
        unsafe { _putenv_s(name.as_ptr().cast(), c"".as_ptr()) };
    }

    /// The value of the environment variable `name` (with a final NUL).
    pub fn env_value(name: &[u8]) -> Option<&'static [u8]> {
        // SAFETY: `name` ends with a NUL byte; the value is a C string
        // that stays while the environment is not changed, which the
        // runtime never does.
        unsafe {
            let p = getenv(name.as_ptr().cast());
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            Some(core::slice::from_raw_parts(p.cast(), n))
        }
    }

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(alg: *mut c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
    }

    /// Fill `buf` from the system's secure random source; false if it
    /// has none.
    pub fn random_bytes(buf: &mut [u8]) -> bool {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 2;
        // SAFETY: `buf` is writable for its length.
        unsafe {
            BCryptGenRandom(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
                >= 0
        }
    }

    // Fiber stacks and time (chapter 11.1).

    unsafe extern "system" {
        fn VirtualAlloc(addr: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
        fn VirtualFree(addr: *mut c_void, size: usize, kind: u32) -> i32;
        fn VirtualProtect(addr: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
        fn QueryPerformanceCounter(count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(freq: *mut i64) -> i32;
        fn SwitchToThread() -> i32;
        fn Sleep(ms: u32);
        fn GetSystemTimePreciseAsFileTime(time: *mut u64);
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            process: *mut c_void,
            created: *mut u64,
            exited: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
    }

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_COMMIT_RESERVE: u32 = MEM_COMMIT | MEM_RESERVE;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_READWRITE: u32 = 0x04;
    const PAGE_GUARD: u32 = 0x100;

    /// The memory a fiber's stack starts with.
    pub const STACK_START: usize = 64 * 1024;

    /// The addresses of a fiber's stack of `size` bytes, laid out as the
    /// system lays out a thread's: memory for the first `STACK_START`, then
    /// guard pages. When one is touched the system gives the stack more
    /// memory and moves the guard pages down, for as long as the thread
    /// information block has the bounds of this stack; at its end it raises
    /// a stack overflow. The guard pages are as many as the system puts
    /// there after that, from the guarantee of `fault_thread`: a frame of up
    /// to that size cannot step over them. Null when there is no memory.
    pub fn stack_reserve(size: usize) -> *mut u8 {
        const GUARDS: usize = GUARANTEE as usize + GUARD;
        // SAFETY: fresh addresses, of which the top is given memory.
        unsafe {
            let p = VirtualAlloc(core::ptr::null_mut(), size, MEM_RESERVE, PAGE_READWRITE).cast::<u8>();
            if p.is_null() {
                return p;
            }
            let limit = p.add(size - STACK_START);
            if VirtualAlloc(limit.cast(), STACK_START, MEM_COMMIT, PAGE_READWRITE).is_null()
                || VirtualAlloc(limit.sub(GUARDS).cast(), GUARDS, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD).is_null()
            {
                VirtualFree(p.cast(), 0, MEM_RELEASE);
                return core::ptr::null_mut();
            }
            p
        }
    }

    /// Memory for a stack of `size` bytes, whose lowest page faults when
    /// touched; null when there is none.
    pub fn stack_alloc(size: usize) -> *mut u8 {
        // SAFETY: a fresh allocation.
        let p = unsafe { VirtualAlloc(core::ptr::null_mut(), size, MEM_COMMIT_RESERVE, PAGE_READWRITE) };
        if !p.is_null() {
            let mut old = 0;
            // SAFETY: the first page belongs to the allocation just made. A
            // stack with no guard is no stack.
            unsafe {
                if VirtualProtect(p, GUARD, PAGE_NOACCESS, &mut old) == 0 {
                    VirtualFree(p, 0, MEM_RELEASE);
                    return core::ptr::null_mut();
                }
            }
        }
        p.cast()
    }

    /// # Safety
    /// `p` must come from `stack_alloc`.
    pub unsafe fn stack_free(p: *mut u8, _size: usize) {
        // SAFETY: guaranteed by the caller.
        unsafe { VirtualFree(p.cast(), 0, MEM_RELEASE) };
    }

    /// Mappings that lengthen, for blocks that grow: not on this system.
    ///
    /// # Safety
    /// None: it never gives a mapping.
    pub unsafe fn remap(_old: *mut u8, _old_len: usize, _len: usize) -> *mut u8 {
        core::ptr::null_mut()
    }

    /// Nothing to ask here.
    pub fn advise_large(_p: *mut u8, _len: usize) {}

    /// # Safety
    /// Never called: `remap` gives no mapping here.
    pub unsafe fn unmap(_p: *mut u8, _len: usize) {}

    /// Gives the rest of this thread's time slice to another thread.
    pub fn yield_thread() {
        // SAFETY: no arguments; it only says whether another thread ran.
        unsafe { SwitchToThread() };
    }

    /// Puts this thread to sleep for the shortest time the system knows.
    pub fn nap() {
        // SAFETY: always safe to call.
        unsafe { Sleep(1) };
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

    /// Nanoseconds of processor time the process has used, on every thread.
    pub fn cpu_time() -> u64 {
        let (mut created, mut exited, mut kernel, mut user) = (0u64, 0u64, 0u64, 0u64);
        // SAFETY: all four are writable; the pseudo handle needs no closing.
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
        // 100-nanosecond intervals.
        (kernel + user).saturating_mul(100)
    }

    /// Nanoseconds since 1970-01-01 UTC on the system's clock.
    pub fn wall_now() -> i64 {
        let mut t = 0u64;
        // SAFETY: `t` is writable; this never fails.
        unsafe { GetSystemTimePreciseAsFileTime(&mut t) };
        // 100-nanosecond intervals since 1601-01-01.
        (t as i64 - 116_444_736_000_000_000).saturating_mul(100)
    }

    // Threads, locks and thread-local data, for the scheduler.

    unsafe extern "system" {
        fn TryAcquireSRWLockExclusive(lock: *mut c_void) -> u8;
        fn AcquireSRWLockExclusive(lock: *mut c_void);
        fn ReleaseSRWLockExclusive(lock: *mut c_void);
        fn SleepConditionVariableSRW(cv: *mut c_void, lock: *mut c_void, ms: u32, flags: u32) -> i32;
        fn WakeConditionVariable(cv: *mut c_void);
        fn CreateThread(
            attr: *const c_void,
            stack: usize,
            f: extern "system" fn(*mut c_void) -> u32,
            arg: *mut c_void,
            flags: u32,
            id: *mut u32,
        ) -> Handle;
        fn CloseHandle(h: Handle) -> i32;
        fn TlsAlloc() -> u32;
        fn TlsGetValue(index: u32) -> *mut c_void;
        fn TlsSetValue(index: u32, v: *mut c_void) -> i32;
        fn GetSystemInfo(info: *mut u8);
    }

    const INFINITE: u32 = 0xFFFF_FFFF;

    /// What the system asked of the program since it began to listen: 0
    /// nothing, 1 to stop (Ctrl-C, Ctrl-Break), 2 to end (the console
    /// closing, logoff, shutdown).
    static ASKED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    static LISTENING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
        #[link_name = "Sleep"]
        fn sleep_ms(ms: u32);
    }

    /// Windows has no signal a program takes as an event of its own
    /// (`os.signals`): none ever arrives.
    pub fn signal_count(_kind: i64) -> i64 {
        0
    }

    unsafe extern "system" fn on_ask(kind: u32) -> i32 {
        use core::sync::atomic::Ordering;
        // CTRL_C_EVENT 0 and CTRL_BREAK_EVENT 1; CTRL_CLOSE_EVENT 2,
        // CTRL_LOGOFF_EVENT 5 and CTRL_SHUTDOWN_EVENT 6.
        let ask = if kind <= 1 { 1 } else { 2 };
        if ASKED.compare_exchange(0, ask, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            // Asked a second time: the next handler, the system's, ends
            // the program.
            return 0;
        }
        // The system runs this handler on a thread of its own, which may
        // take the scheduler's lock: the fibers in `os.awaitShutdown`
        // wake.
        crate::fiber::wake_asked();
        if kind >= 2 {
            // The system ends the program when this handler returns, or
            // when its patience ends: the program has until then to end
            // in order.
            loop {
                // SAFETY: always safe to call.
                unsafe { sleep_ms(1000) };
            }
        }
        1
    }

    /// What the system asked of the program (0 nothing, 1 to stop, 2 to
    /// end). From the first call the program no longer ends by itself the
    /// first time it is asked: it is told here.
    pub fn shutdown_asked() -> i64 {
        use core::sync::atomic::Ordering;
        if !LISTENING.swap(true, Ordering::SeqCst) {
            // SAFETY: `on_ask` is a console control handler.
            unsafe { SetConsoleCtrlHandler(Some(on_ask), 1) };
        }
        ASKED.load(Ordering::SeqCst) as i64
    }

    pub fn cpu_count() -> usize {
        // SYSTEM_INFO: 48 bytes on 64-bit targets, the processor count at 32.
        let mut info = [0u8; 64];
        // SAFETY: `info` is larger than a SYSTEM_INFO.
        unsafe { GetSystemInfo(info.as_mut_ptr()) };
        (u32::from_le_bytes([info[32], info[33], info[34], info[35]]) as usize).max(1)
    }

    /// An SRW lock: one zeroed pointer.
    pub fn lock_new() -> *mut u8 {
        let m = alloc(8);
        // SAFETY: fresh memory for one pointer.
        unsafe { m.cast::<usize>().write(0) };
        m
    }

    /// # Safety
    /// `m` must come from `lock_new`.
    pub unsafe fn lock(m: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { AcquireSRWLockExclusive(m.cast()) };
    }

    /// Take `m` if it is free; whether it was.
    ///
    /// # Safety
    /// `m` must come from `lock_new`.
    pub unsafe fn try_lock(m: *mut u8) -> bool {
        // SAFETY: guaranteed by the caller.
        unsafe { TryAcquireSRWLockExclusive(m.cast()) != 0 }
    }

    /// # Safety
    /// `m` must be held by this thread.
    pub unsafe fn unlock(m: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { ReleaseSRWLockExclusive(m.cast()) };
    }

    pub fn cond_new() -> *mut u8 {
        lock_new()
    }

    /// # Safety
    /// `c` must come from `cond_new`, and `m` be held by this thread.
    pub unsafe fn cond_wait(c: *mut u8, m: *mut u8, nanos: Option<u64>) {
        let ms = nanos.map_or(INFINITE, |n| n.div_ceil(1_000_000).min(INFINITE as u64 - 1) as u32);
        // SAFETY: guaranteed by the caller.
        unsafe { SleepConditionVariableSRW(c.cast(), m.cast(), ms, 0) };
    }

    /// # Safety
    /// `c` must come from `cond_new`.
    pub unsafe fn cond_signal(c: *mut u8) {
        // SAFETY: guaranteed by the caller.
        unsafe { WakeConditionVariable(c.cast()) };
    }

    extern "system" fn thread_main(arg: *mut c_void) -> u32 {
        // SAFETY: `arg` is the pair `thread_spawn` made.
        unsafe {
            let pair = arg.cast::<(fn(*mut u8), *mut u8)>();
            let (f, a) = pair.read();
            dealloc(pair.cast());
            fault_thread();
            f(a);
        }
        0
    }

    /// Start a thread running `f(arg)`.
    pub fn thread_spawn(f: fn(*mut u8), arg: *mut u8) -> bool {
        // From here on, counts that threads share are changed atomically.
        crate::SOLO.store(false, core::sync::atomic::Ordering::SeqCst);
        let pair = alloc(core::mem::size_of::<(fn(*mut u8), *mut u8)>()).cast::<(fn(*mut u8), *mut u8)>();
        // SAFETY: `pair` is fresh memory for the pair; the thread frees it.
        unsafe {
            pair.write((f, arg));
            let h = CreateThread(core::ptr::null(), 0, thread_main, pair.cast(), 0, core::ptr::null_mut());
            if h.is_null() {
                dealloc(pair.cast());
                return false;
            }
            CloseHandle(h);
        }
        true
    }

    pub fn tls_new() -> usize {
        // SAFETY: always safe to call.
        unsafe { TlsAlloc() as usize }
    }

    pub fn tls_get(key: usize) -> *mut u8 {
        // SAFETY: `key` came from `tls_new`.
        unsafe { TlsGetValue(key as u32).cast() }
    }

    pub fn tls_set(key: usize, v: *mut u8) {
        // SAFETY: `key` came from `tls_new`.
        unsafe { TlsSetValue(key as u32, v.cast()) };
    }
}

pub use imp::*;

/// The worker of the current thread, kept in a thread-local slot of the
/// executable's static TLS block on x86-64 Linux: two instructions to
/// read, where `pthread_getspecific` is a call into libc. Every lock, every
/// allocation and every destruction looks it up, so it is on every hot
/// path. Zero (null) on a thread that never set it, as the key-based slot
/// of other systems is.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod worker_slot {
    core::arch::global_asm!(
        ".section .tbss,\"awT\",@nobits",
        ".p2align 3",
        ".globl dovy_rt_worker_slot",
        ".hidden dovy_rt_worker_slot",
        ".type dovy_rt_worker_slot, @object",
        ".size dovy_rt_worker_slot, 8",
        "dovy_rt_worker_slot:",
        ".zero 8",
        ".text",
    );

    #[inline(always)]
    pub fn get() -> *mut u8 {
        let v: *mut u8;
        // SAFETY: reads this thread's slot, at the offset the linker gives
        // it in the static TLS block (initial-exec, so it is also valid in
        // a shared library). Not `pure`: a fiber may resume on another
        // thread, so two reads must not be merged.
        unsafe {
            core::arch::asm!(
                "mov {v}, qword ptr [rip + dovy_rt_worker_slot@GOTTPOFF]",
                "mov {v}, qword ptr fs:[{v}]",
                v = out(reg) v,
                options(nostack, readonly, preserves_flags),
            );
        }
        v
    }

    pub fn set(w: *mut u8) {
        // SAFETY: as in `get`; writes this thread's slot only.
        unsafe {
            core::arch::asm!(
                "mov {o}, qword ptr [rip + dovy_rt_worker_slot@GOTTPOFF]",
                "mov qword ptr fs:[{o}], {w}",
                o = out(reg) _,
                w = in(reg) w,
                options(nostack, preserves_flags),
            );
        }
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
mod worker_slot {
    use core::sync::atomic::{AtomicUsize, Ordering};

    static KEY: AtomicUsize = AtomicUsize::new(usize::MAX);

    fn key() -> usize {
        let k = KEY.load(Ordering::Acquire);
        if k != usize::MAX {
            return k;
        }
        // Made by `set`, which `init` and `init_library` call before the
        // runtime starts any thread.
        let k = super::tls_new();
        KEY.store(k, Ordering::Release);
        k
    }

    #[inline(always)]
    pub fn get() -> *mut u8 {
        let k = KEY.load(Ordering::Acquire);
        if k == usize::MAX { core::ptr::null_mut() } else { super::tls_get(k) }
    }

    pub fn set(w: *mut u8) {
        super::tls_set(key(), w)
    }
}

pub use worker_slot::{get as worker_get, set as worker_set};

/// The free lists of the current thread's pool of small blocks, for the
/// code the release backend generates on x86-64 Linux: it pops and pushes
/// blocks of a known size class there itself, without a call (chapter
/// 10.12). Null on a thread without a pool, and everywhere in a run that
/// counts its blocks for the leak check, so that such code calls the
/// runtime instead.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod pool_slot {
    core::arch::global_asm!(
        ".section .tbss,\"awT\",@nobits",
        ".p2align 3",
        ".globl dovy_rt_pool_slot",
        ".hidden dovy_rt_pool_slot",
        ".type dovy_rt_pool_slot, @object",
        ".size dovy_rt_pool_slot, 8",
        "dovy_rt_pool_slot:",
        ".zero 8",
        ".text",
    );

    #[inline(always)]
    pub fn get() -> *mut u8 {
        let p: *mut u8;
        // SAFETY: reads this thread's slot only.
        unsafe {
            core::arch::asm!(
                "mov {p}, qword ptr [rip + dovy_rt_pool_slot@GOTTPOFF]",
                "mov {p}, qword ptr fs:[{p}]",
                p = out(reg) p,
                options(nostack, preserves_flags, readonly),
            );
        }
        p
    }

    pub fn set(p: *mut u8) {
        // SAFETY: writes this thread's slot only, as `worker_slot::set`.
        unsafe {
            core::arch::asm!(
                "mov {o}, qword ptr [rip + dovy_rt_pool_slot@GOTTPOFF]",
                "mov qword ptr fs:[{o}], {p}",
                o = out(reg) _,
                p = in(reg) p,
                options(nostack, preserves_flags),
            );
        }
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
mod pool_slot {
    #[inline(always)]
    pub fn get() -> *mut u8 {
        core::ptr::null_mut()
    }

    pub fn set(_: *mut u8) {}
}

pub use pool_slot::{get as pool_slot_get, set as pool_slot_set};

/// What the system says of this process (chapter 20.10): times in
/// nanoseconds, sizes in bytes; 0 where the system does not say.
#[derive(Default)]
pub struct ProcessStats {
    pub user_nanos: i64,
    pub system_nanos: i64,
    pub resident_bytes: i64,
    pub virtual_bytes: i64,
    pub peak_resident_bytes: i64,
    pub open_files: i64,
    pub threads: i64,
    pub minor_faults: i64,
    pub major_faults: i64,
    pub voluntary_switches: i64,
    pub involuntary_switches: i64,
}

pub use process_stats::get as process_stats;

#[cfg(unix)]
mod process_stats {
    use super::ProcessStats;
    use core::ffi::{c_char, c_int, c_long, c_void};

    #[repr(C)]
    struct Timeval {
        sec: i64,
        usec: c_long,
    }

    /// `struct rusage`: two times, then fourteen longs, on every unix the
    /// runtime supports.
    #[repr(C)]
    struct Rusage {
        utime: Timeval,
        stime: Timeval,
        maxrss: c_long,
        ixrss: c_long,
        idrss: c_long,
        isrss: c_long,
        minflt: c_long,
        majflt: c_long,
        nswap: c_long,
        inblock: c_long,
        oublock: c_long,
        msgsnd: c_long,
        msgrcv: c_long,
        nsignals: c_long,
        nvcsw: c_long,
        nivcsw: c_long,
    }

    unsafe extern "C" {
        fn getrusage(who: c_int, usage: *mut Rusage) -> c_int;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "opendir$INODE64")]
        fn opendir(name: *const c_char) -> *mut c_void;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "readdir$INODE64")]
        fn readdir(dir: *mut c_void) -> *const u8;
        fn closedir(dir: *mut c_void) -> c_int;
    }

    /// The entries of a directory, `.` and `..` included; 0 if it cannot
    /// be read.
    fn entries(path: &[u8]) -> i64 {
        // SAFETY: `path` ends with a NUL; the directory is closed once read.
        unsafe {
            let d = opendir(path.as_ptr().cast());
            if d.is_null() {
                return 0;
            }
            let mut n = 0;
            while !readdir(d).is_null() {
                n += 1;
            }
            closedir(d);
            n
        }
    }

    pub fn get() -> ProcessStats {
        let mut s = ProcessStats::default();
        // SAFETY: an all-zero `rusage` is valid, and `getrusage` fills it.
        let mut u: Rusage = unsafe { core::mem::zeroed() };
        // SAFETY: `RUSAGE_SELF` is 0 everywhere; `u` is writable.
        if unsafe { getrusage(0, &mut u) } == 0 {
            s.user_nanos = u.utime.sec * 1_000_000_000 + u.utime.usec as i64 * 1000;
            s.system_nanos = u.stime.sec * 1_000_000_000 + u.stime.usec as i64 * 1000;
            // Kilobytes on Linux and the BSDs, bytes on Apple's systems.
            let unit = if cfg!(any(target_os = "macos", target_os = "ios")) { 1 } else { 1024 };
            s.peak_resident_bytes = u.maxrss as i64 * unit;
            s.minor_faults = u.minflt as i64;
            s.major_faults = u.majflt as i64;
            s.voluntary_switches = u.nvcsw as i64;
            s.involuntary_switches = u.nivcsw as i64;
        }
        // The directory of open descriptors, less `.`, `..` and the one
        // reading it.
        let dir: &[u8] =
            if cfg!(any(target_os = "linux", target_os = "android")) { b"/proc/self/fd\0" } else { b"/dev/fd\0" };
        s.open_files = (entries(dir) - 3).max(0);
        #[cfg(target_os = "linux")]
        linux(&mut s);
        #[cfg(target_os = "macos")]
        macos(&mut s);
        s
    }

    /// Resident and virtual memory and threads, from the kernel's task
    /// information (`PROC_PIDTASKINFO`).
    #[cfg(target_os = "macos")]
    fn macos(s: &mut ProcessStats) {
        /// `struct proc_taskinfo`: six 64-bit figures, then twelve of 32.
        #[repr(C)]
        struct TaskInfo {
            virtual_size: u64,
            resident_size: u64,
            times: [u64; 4],
            counts: [i32; 12],
        }
        const THREADS: usize = 9;
        unsafe extern "C" {
            fn getpid() -> c_int;
            fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int) -> c_int;
        }
        let mut t = TaskInfo { virtual_size: 0, resident_size: 0, times: [0; 4], counts: [0; 12] };
        let size = core::mem::size_of::<TaskInfo>() as c_int;
        // SAFETY: `t` is writable and `size` bytes long.
        if unsafe { proc_pidinfo(getpid(), 4, 0, (&raw mut t).cast(), size) } == size {
            s.virtual_bytes = t.virtual_size as i64;
            s.resident_bytes = t.resident_size as i64;
            s.threads = i64::from(t.counts[THREADS]);
        }
    }

    /// Resident and virtual memory and threads, from `/proc`.
    #[cfg(target_os = "linux")]
    fn linux(s: &mut ProcessStats) {
        let mut buf = [0u8; 4096];
        let n = read_file(b"/proc/self/statm\0", &mut buf);
        let mut words = buf[..n].split(|b| *b == b' ').map(number);
        unsafe extern "C" {
            fn sysconf(name: c_int) -> c_long;
        }
        // SAFETY: always safe to call; `_SC_PAGESIZE` is 30 on Linux.
        let page = (unsafe { sysconf(30) } as i64).max(4096);
        s.virtual_bytes = words.next().unwrap_or(0) * page;
        s.resident_bytes = words.next().unwrap_or(0) * page;
        let n = read_file(b"/proc/self/status\0", &mut buf);
        for line in buf[..n].split(|b| *b == b'\n') {
            if let Some(rest) = line.strip_prefix(b"Threads:") {
                s.threads = number(rest);
            }
        }
    }

    /// The digits in `w`, as a number.
    #[cfg(target_os = "linux")]
    fn number(w: &[u8]) -> i64 {
        w.iter().filter(|b| b.is_ascii_digit()).fold(0i64, |v, b| v.wrapping_mul(10).wrapping_add(i64::from(b - b'0')))
    }

    #[cfg(target_os = "linux")]
    fn read_file(path: &[u8], buf: &mut [u8]) -> usize {
        unsafe extern "C" {
            fn open(path: *const c_char, flags: c_int, ...) -> c_int;
            fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
            fn close(fd: c_int) -> c_int;
        }
        // SAFETY: `path` ends with a NUL; `buf` is writable for its length.
        unsafe {
            let fd = open(path.as_ptr().cast(), 0);
            if fd < 0 {
                return 0;
            }
            let n = read(fd, buf.as_mut_ptr().cast(), buf.len());
            close(fd);
            n.max(0) as usize
        }
    }
}

#[cfg(windows)]
mod process_stats {
    use super::ProcessStats;
    use core::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct MemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            p: *mut c_void,
            created: *mut u64,
            exited: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
        fn K32GetProcessMemoryInfo(p: *mut c_void, counters: *mut MemoryCounters, cb: u32) -> i32;
        fn GetProcessHandleCount(p: *mut c_void, count: *mut u32) -> i32;
    }

    pub fn get() -> ProcessStats {
        let mut s = ProcessStats::default();
        // SAFETY: the pseudo-handle of this process, and writable outputs.
        unsafe {
            let me = GetCurrentProcess();
            let (mut created, mut exited, mut kernel, mut user) = (0u64, 0u64, 0u64, 0u64);
            if GetProcessTimes(me, &mut created, &mut exited, &mut kernel, &mut user) != 0 {
                // In units of 100 ns.
                s.user_nanos = user as i64 * 100;
                s.system_nanos = kernel as i64 * 100;
            }
            let mut m = MemoryCounters { cb: core::mem::size_of::<MemoryCounters>() as u32, ..Default::default() };
            if K32GetProcessMemoryInfo(me, &mut m, m.cb) != 0 {
                s.resident_bytes = m.working_set_size as i64;
                s.peak_resident_bytes = m.peak_working_set_size as i64;
                s.virtual_bytes = m.pagefile_usage as i64;
                s.minor_faults = i64::from(m.page_fault_count);
            }
            let mut handles = 0u32;
            if GetProcessHandleCount(me, &mut handles) != 0 {
                s.open_files = i64::from(handles);
            }
        }
        s
    }
}

/// The processor's own clock, in ticks of [`crate::counters::nanos_of`]'s
/// length: read in a few nanoseconds with no system call, for waits and
/// calls timed on every one of them. Elsewhere the monotonic clock.
#[inline]
pub fn ticks() -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        let t: u64;
        // SAFETY: the virtual counter is readable by programs on every
        // system the runtime supports.
        unsafe { core::arch::asm!("mrs {}, cntvct_el0", out(reg) t, options(nomem, nostack, preserves_flags)) };
        t
    }
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: every x86-64 processor has the instruction.
        unsafe { core::arch::x86_64::_rdtsc() }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    now()
}
