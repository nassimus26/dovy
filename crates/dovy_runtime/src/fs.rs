// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Files and directories for the standard library's `fs` package (chapter
//! 17.2). Each operation blocks, so it runs on the scheduler's I/O threads
//! while the calling fiber is parked (`fiber::offload`), as console input
//! does.
//!
//! The package calls one entry, `dovy_rt_fs(out, op, a, b)`: `op` names
//! the operation, `a` is a path, `b` a second path or the text to write,
//! and the text result (a file's contents, a directory's names) goes to
//! `out`. The status, 0 or a failure, is kept for the fiber and read by
//! `dovy_rt_fs_status`: `kind * 10000 + errno`, with the kinds of the
//! package's `IoErrorKind` counted from 1.
//!
//! Open files (`fs.File`) are descriptors that the package keeps as an
//! `Int` and passes back in decimal: `OPEN` returns one, the operations on
//! it take it in `a`, and numbers they need (a count, an offset) follow
//! it, separated by spaces. Text read from a file never ends inside a
//! UTF-8 sequence: a read that would completes the sequence first.

use crate::{Str, fiber, sys};

/// The operations, as the package numbers them.
const READ: i64 = 0;
const WRITE: i64 = 1;
const APPEND: i64 = 2;
const EXISTS: i64 = 3;
const REMOVE: i64 = 4;
const CREATE_DIR: i64 = 5;
const LIST: i64 = 6;
const RENAME: i64 = 7;
const INFO: i64 = 8;
const REMOVE_DIR: i64 = 9;
/// Open files: `a` is the descriptor in decimal, except for `OPEN` and
/// `SYNC_DIR`, which take a path.
const OPEN: i64 = 10;
const CLOSE: i64 = 11;
const READ_FD: i64 = 12;
const WRITE_FD: i64 = 13;
const READ_AT: i64 = 14;
const WRITE_AT: i64 = 15;
const SYNC: i64 = 16;
const SYNC_DATA: i64 = 17;
const SYNC_DIR: i64 = 18;
const SIZE: i64 = 19;
/// Where a symbolic link points, and an environment variable (empty and
/// not found when unset): what `TimeZone.system()` reads.
const READ_LINK: i64 = 20;
const ENV: i64 = 21;
/// Reserve space: `a` is the descriptor and the offset, `b` the length.
const ALLOCATE: i64 = 22;
/// `a` a path, `b` "l" not to follow a final link: "kind device inode
/// size", the kind `d`, `f`, `l` or `o` (for `fs.walk`).
const STAT: i64 = 23;
/// The allocator's use (`memory.stats()`), computed on the fiber.
const MEMORY: i64 = 24;
/// Ask for huge pages under a list's elements (`Bytes.allocate(size,
/// hugePages = true)`): `a` is the list block's address and the byte
/// count, in decimal; the result is "1" when the system took the advice.
const HUGE_PAGES: i64 = 25;
/// The path of the running executable (`os.executablePath()`).
const EXE_PATH: i64 = 26;
/// Whether descriptor `a` is a terminal, and its size as `columns rows`
/// (`0 0` when the system does not tell it) (`term.size()`).
const TERMINAL: i64 = 27;
/// The target the program was built for, `ARCH-VENDOR-OS[-ENV]` as Rust
/// and LLVM spell it (`os.target`).
const TARGET: i64 = 29;

/// Flags added to an operation, in thousands: bytes rather than text, and
/// direct I/O, whose transfers go through a buffer aligned to
/// [`DIRECT_ALIGN`] (the package checks the offsets and counts).
const BINARY: i64 = 1;
const DIRECT: i64 = 2;
const DIRECT_ALIGN: usize = 4096;

/// `IoErrorKind` in the package, counted from 1.
const NOT_FOUND: i64 = 1;
const PERMISSION_DENIED: i64 = 2;
const ALREADY_EXISTS: i64 = 3;
const NOT_A_DIRECTORY: i64 = 4;
const IS_A_DIRECTORY: i64 = 5;
const DIRECTORY_NOT_EMPTY: i64 = 6;
const INVALID_DATA: i64 = 7;
const UNSUPPORTED: i64 = 8;
const OTHER: i64 = 9;

/// The work an I/O thread does, and what it gives back.
pub(crate) struct Job {
    pub(crate) op: i64,
    /// NUL-terminated copies, from `sys::alloc`.
    pub(crate) a: *mut u8,
    pub(crate) b: *mut u8,
    /// `b`'s bytes without the NUL.
    pub(crate) b_len: usize,
    /// The text result in a growing `sys::alloc` buffer.
    pub(crate) out: *mut u8,
    pub(crate) len: usize,
    cap: usize,
    pub(crate) status: i64,
    /// Bytes, not text: no UTF-8 sequence is completed or checked.
    pub(crate) binary: bool,
    direct: bool,
}

impl Job {
    /// An empty job, for building text.
    pub(crate) fn scratch() -> Job {
        Job {
            op: -1,
            a: core::ptr::null_mut(),
            b: core::ptr::null_mut(),
            b_len: 0,
            out: core::ptr::null_mut(),
            len: 0,
            cap: 0,
            status: 0,
            binary: true,
            direct: false,
        }
    }

    /// Free the result of a scratch job.
    pub(crate) fn free(self) {
        if !self.out.is_null() {
            // SAFETY: from `sys::alloc`, no longer used.
            unsafe { sys::dealloc(self.out) };
        }
    }

    pub(crate) fn push_int(&mut self, v: i64) {
        let mut digits = [0u8; 20];
        let mut i = digits.len();
        let mut v = v.max(0) as u64;
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.push(&digits[i..]);
    }

    /// Room for `n` bytes in all.
    pub(crate) fn reserve(&mut self, n: usize) {
        if n > self.cap {
            self.cap = (self.cap * 2).max(n).max(64);
            // SAFETY: `out` is null or from `sys::alloc`.
            self.out =
                unsafe { if self.out.is_null() { sys::alloc(self.cap) } else { sys::realloc(self.out, self.cap) } };
        }
    }

    pub(crate) fn push(&mut self, more: &[u8]) {
        self.reserve(self.len + more.len());
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.out.add(self.len), more.len()) };
        self.len += more.len();
    }
}

/// The decimal numbers in `bytes`, separated by spaces; missing ones are -1.
fn numbers<const N: usize>(bytes: *const u8) -> [i64; N] {
    let mut out = [-1i64; N];
    let mut i = 0;
    let mut at = 0;
    // SAFETY: `bytes` is NUL-terminated.
    unsafe {
        while i < N {
            while bytes.add(at).read() == b' ' {
                at += 1;
            }
            let mut c = bytes.add(at).read();
            if !c.is_ascii_digit() {
                break;
            }
            let mut v: i64 = 0;
            while c.is_ascii_digit() {
                v = v.saturating_mul(10).saturating_add(i64::from(c - b'0'));
                at += 1;
                c = bytes.add(at).read();
            }
            out[i] = v;
            i += 1;
        }
    }
    out
}

/// How many more bytes the UTF-8 sequence cut at the end of `bytes` needs.
fn missing_tail(bytes: &[u8]) -> usize {
    let n = bytes.len();
    for back in 1..=n.min(3) {
        let b = bytes[n - back];
        if b & 0xC0 == 0x80 {
            continue;
        }
        let width: usize = if b < 0x80 {
            1
        } else if b >= 0xF0 {
            4
        } else if b >= 0xE0 {
            3
        } else if b >= 0xC0 {
            2
        } else {
            1
        };
        return width.saturating_sub(back);
    }
    0
}

/// A NUL-terminated copy of a string's bytes.
fn c_copy(bytes: &[u8]) -> *mut u8 {
    let p = sys::alloc(bytes.len() + 1);
    // SAFETY: `p` has room for the bytes and the NUL.
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        p.add(bytes.len()).write(0);
    }
    p
}

/// The target this runtime was built for, as `rustc` names it.
fn target_triple() -> &'static str {
    if cfg!(all(target_arch = "x86_64", target_os = "linux", target_env = "musl")) {
        "x86_64-unknown-linux-musl"
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux", target_env = "musl")) {
        "aarch64-unknown-linux-musl"
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux")) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "x86_64", target_os = "macos")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows", target_env = "gnu")) {
        "x86_64-pc-windows-gnu"
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_arch = "aarch64", target_os = "windows")) {
        "aarch64-pc-windows-msvc"
    } else if cfg!(all(target_arch = "x86_64", target_os = "freebsd")) {
        "x86_64-unknown-freebsd"
    } else if cfg!(all(target_arch = "aarch64", target_os = "freebsd")) {
        "aarch64-unknown-freebsd"
    } else if cfg!(target_arch = "wasm32") {
        "wasm32-wasip1"
    } else {
        "unknown-unknown-unknown"
    }
}

/// Run `op` on paths `a` and `b` and write its text result to `out`.
///
/// # Safety
/// `out` is writable; `a` and `b` point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_fs(out: *mut Str, op: i64, a: *const Str, b: *const Str) {
    // SAFETY: guaranteed by the caller.
    let (a, b) = unsafe { ((*a).bytes(), (*b).bytes()) };
    // `BINARY` added to an operation reads bytes, not text.
    let (op, flags) = (op % 1000, op / 1000);
    let mut job = Job {
        op,
        a: c_copy(a),
        b: c_copy(b),
        b_len: b.len(),
        out: core::ptr::null_mut(),
        len: 0,
        cap: 0,
        status: 0,
        binary: flags & BINARY != 0 || crate::net::binary(op) || crate::crypto::owns(op),
        direct: flags & DIRECT != 0,
    };
    if a.contains(&0) || (matches!(op, RENAME) && b.contains(&0)) {
        job.status = INVALID_DATA * 10000;
    } else if op == MEMORY {
        let (taken, stack) = fiber::memory_of_current();
        job.push(b"fiber ");
        job.push_int(taken as i64);
        job.push(b" ");
        job.push_int(stack as i64);
        let mut first = false;
        crate::pool::stats(&mut |label: &[u8], v: i64| {
            if label != b" " && !first {
                job.push(b"\n");
            }
            first = false;
            job.push(label);
            job.push_int(v);
        });
    } else if op == TARGET {
        job.push(target_triple().as_bytes());
    } else if op == HUGE_PAGES {
        let advised = huge_pages(a);
        job.push(if advised { b"1" } else { b"0" });
    } else if crate::crypto::owns(op) {
        // Computation, without waiting: on this fiber.
        crate::crypto::run(&mut job);
    } else if op >= crate::net::FIRST && !crate::net::blocks(op) {
        // Sockets wait in the scheduler, on this fiber.
        crate::net::run(&mut job);
    } else {
        fiber::offload(run, (&raw mut job).cast());
    }
    // SAFETY: `out` holds `len` bytes when not null.
    let bytes: &[u8] = if job.out.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(job.out, job.len) } };
    // Bytes from a socket stay bytes: the package reads them with `__byte`.
    if job.status == 0 && !job.binary && core::str::from_utf8(bytes).is_err() {
        job.status = INVALID_DATA * 10000;
    }
    let s = if job.status == 0 {
        crate::new_str(bytes.len(), |dst| dst.copy_from_slice(bytes))
    } else {
        Str { ptr: core::ptr::null(), len: 0 }
    };
    // SAFETY: from `sys::alloc`, and no longer used.
    unsafe {
        if !job.out.is_null() {
            sys::dealloc(job.out);
        }
        sys::dealloc(job.a);
        sys::dealloc(job.b);
        out.write(s);
    }
    fiber::set_fs_status(job.status);
}

/// Advise transparent huge pages for the whole 2 MiB pages inside the
/// elements of the list block at the address in `text`: Linux only, where
/// `madvise(MADV_HUGEPAGE)` asks the kernel to back them with huge pages
/// as they are first touched. Elsewhere, and for buffers smaller than a
/// huge page, nothing is done.
fn huge_pages(text: &[u8]) -> bool {
    let mut words = text.split(|b| *b == b' ').map(|w| {
        w.iter()
            .try_fold(0usize, |v, b| b.is_ascii_digit().then(|| v.wrapping_mul(10).wrapping_add(usize::from(b - b'0'))))
    });
    let (Some(Some(block)), Some(Some(len))) = (words.next(), words.next()) else { return false };
    if block == 0 {
        return false;
    }
    let start = block + crate::LIST_HEAD;
    const HUGE: usize = 2 << 20;
    let (from, to) = (start.next_multiple_of(HUGE), (start + len) / HUGE * HUGE);
    if to <= from {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn madvise(addr: *mut u8, len: usize, advice: i32) -> i32;
        }
        // SAFETY: the range lies inside the list's elements, which the
        // caller holds; advice changes no contents.
        unsafe { madvise(from as *mut u8, to - from, 14) == 0 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The status of the fiber's last `dovy_rt_fs`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fs_status() -> i64 {
    fiber::fs_status()
}

fn run(arg: *mut u8) {
    // SAFETY: `arg` is the parked fiber's job.
    let job = unsafe { &mut *arg.cast::<Job>() };
    if job.op >= crate::net::FIRST {
        crate::net::run(job);
    } else if crate::process::owns(job.op) {
        crate::process::run(job);
    } else {
        imp::run(job);
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use core::ffi::{c_char, c_int, c_void};

    unsafe extern "C" {
        // Variadic in C: on Apple's arm64 the mode goes on the stack, so
        // declaring it as a plain parameter gives files a mode of garbage.
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;
        fn pread(fd: c_int, buf: *mut c_void, count: usize, offset: i64) -> isize;
        fn pwrite(fd: c_int, buf: *const c_void, count: usize, offset: i64) -> isize;
        fn fsync(fd: c_int) -> c_int;
        fn ftruncate(fd: c_int, length: i64) -> c_int;
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
        fn posix_fallocate(fd: c_int, offset: i64, length: i64) -> c_int;
        #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "android"))]
        fn fdatasync(fd: c_int) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn access(path: *const c_char, mode: c_int) -> c_int;
        fn unlink(path: *const c_char) -> c_int;
        fn mkdir(path: *const c_char, mode: u32) -> c_int;
        fn rmdir(path: *const c_char) -> c_int;
        fn readlink(path: *const c_char, buf: *mut c_char, size: usize) -> isize;
        fn getenv(name: *const c_char) -> *const c_char;
        fn isatty(fd: c_int) -> c_int;
        fn ioctl(fd: c_int, request: core::ffi::c_ulong, ...) -> c_int;
        fn strlen(s: *const c_char) -> usize;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn _NSGetExecutablePath(buf: *mut c_char, size: *mut u32) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "realpath$DARWIN_EXTSN")]
        fn realpath(path: *const c_char, resolved: *mut c_char) -> *mut c_char;
        fn rename(from: *const c_char, to: *const c_char) -> c_int;
        // On Intel Macs the plain names keep 32-bit inodes, whose
        // `dirent` puts the name at 8, not at `flags::NAME`.
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "opendir$INODE64")]
        fn opendir(path: *const c_char) -> *mut c_void;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "readdir$INODE64")]
        fn readdir(dir: *mut c_void) -> *const u8;
        fn closedir(dir: *mut c_void) -> c_int;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "stat$INODE64")]
        fn stat(path: *const c_char, buf: *mut u8) -> c_int;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "lstat$INODE64")]
        fn lstat(path: *const c_char, buf: *mut u8) -> c_int;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(any(target_os = "freebsd", target_os = "android"), link_name = "__error")]
        fn errno_location() -> *mut c_int;
    }

    #[cfg(target_os = "linux")]
    mod flags {
        pub const CREAT: i32 = 0o100;
        pub const TRUNC: i32 = 0o1000;
        pub const APPEND: i32 = 0o2000;
        pub const EXCL: i32 = 0o200;
        pub const CLOEXEC: i32 = 0o2000000;
        pub const ENOTEMPTY: i32 = 39;
        #[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
        pub const DIRECT: i32 = 0o200000;
        #[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
        pub const DIRECT: i32 = 0o40000;
        /// Where a `dirent`'s name starts.
        pub const NAME: usize = 19;
    }
    #[cfg(not(target_os = "linux"))]
    mod flags {
        pub const CREAT: i32 = 0x200;
        pub const TRUNC: i32 = 0x400;
        pub const APPEND: i32 = 0x8;
        pub const EXCL: i32 = 0x800;
        #[cfg(target_os = "freebsd")]
        pub const CLOEXEC: i32 = 0x100000;
        #[cfg(not(target_os = "freebsd"))]
        pub const CLOEXEC: i32 = 0x1000000;
        pub const ENOTEMPTY: i32 = 66;
        /// `O_DIRECT` on FreeBSD; macOS uses `F_NOCACHE` after opening.
        #[cfg(target_os = "freebsd")]
        pub const DIRECT: i32 = 0x10000;
        #[cfg(not(target_os = "freebsd"))]
        pub const DIRECT: i32 = 0;
        #[cfg(target_os = "freebsd")]
        pub const NAME: usize = 24;
        #[cfg(not(target_os = "freebsd"))]
        pub const NAME: usize = 21;
    }
    const EINTR: i32 = 4;

    /// Where `struct stat` keeps the device, the inode, the mode and the
    /// size, and their widths: (device, device bytes, inode, mode, mode
    /// bytes, size), or `None` where the layout is not known here.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize)> = Some((0, 4, 8, 4, 2, 96));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize)> = Some((0, 8, 8, 24, 4, 48));
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize)> = Some((0, 8, 8, 16, 4, 48));
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))
    )))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize)> = None;

    /// A little-endian unsigned number of `n` bytes at `at`.
    fn field(buf: &[u8], at: usize, n: usize) -> u64 {
        let mut v = 0u64;
        for i in (0..n).rev() {
            v = (v << 8) | u64::from(buf[at + i]);
        }
        v
    }

    /// A buffer of `n` bytes aligned for direct I/O: the block to free and
    /// the aligned start.
    fn aligned(n: usize) -> (*mut u8, *mut u8) {
        let raw = sys::alloc(n + DIRECT_ALIGN);
        (raw, ((raw as usize + DIRECT_ALIGN - 1) & !(DIRECT_ALIGN - 1)) as *mut u8)
    }

    /// Reserve the bytes `offset..offset + length` of the file, growing it
    /// to their end; false with `errno` set if the system cannot.
    unsafe fn allocate(fd: c_int, offset: i64, length: i64) -> bool {
        if offset < 0 || length <= 0 {
            return length == 0 && offset >= 0;
        }
        // SAFETY: `fd` is open.
        unsafe {
            #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
            {
                let e = posix_fallocate(fd, offset, length);
                if e != 0 {
                    *errno_location() = e;
                    return false;
                }
                true
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                // `F_PREALLOCATE` reserves past the end without growing the
                // file; `ftruncate` then grows it.
                let end = offset + length;
                let size = lseek(fd, 0, 2);
                if size < 0 {
                    return false;
                }
                if end > size {
                    // fstore_t: flags, position mode, offset, length, bytes
                    // allocated. F_ALLOCATEALL, F_PEOFPOSMODE.
                    #[repr(C)]
                    struct FStore {
                        flags: u32,
                        posmode: i32,
                        offset: i64,
                        length: i64,
                        allocated: i64,
                    }
                    let mut store = FStore { flags: 4 | 2, posmode: 3, offset: 0, length: end - size, allocated: 0 };
                    if fcntl(fd, 42, &raw mut store) != 0 {
                        // Not contiguous, then.
                        store.flags = 4;
                        if fcntl(fd, 42, &raw mut store) != 0 {
                            return false;
                        }
                    }
                    return ftruncate(fd, end) == 0;
                }
                true
            }
            #[cfg(not(any(
                target_os = "linux",
                target_os = "android",
                target_os = "freebsd",
                target_os = "macos",
                target_os = "ios"
            )))]
            {
                let size = lseek(fd, 0, 2);
                size >= 0 && (offset + length <= size || ftruncate(fd, offset + length) == 0)
            }
        }
    }

    /// Wait until the file's data, and its metadata unless `data_only`, are
    /// on stable storage. macOS's `fsync` stops at the drive's cache, so
    /// there it asks for `F_FULLFSYNC`, and falls back to `fsync` on file
    /// systems that refuse it.
    unsafe fn sync_fd(fd: c_int, data_only: bool) -> bool {
        // SAFETY: `fd` is open.
        unsafe {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                let _ = data_only;
                fcntl(fd, 51) == 0 || fsync(fd) == 0
            }
            #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "android"))]
            {
                if data_only { fdatasync(fd) == 0 } else { fsync(fd) == 0 }
            }
            #[cfg(not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "linux",
                target_os = "freebsd",
                target_os = "android"
            )))]
            {
                let _ = data_only;
                fsync(fd) == 0
            }
        }
    }

    fn errno() -> i32 {
        // SAFETY: errno is thread-local and always readable.
        unsafe { *errno_location() }
    }

    /// The status of the failure `errno` says.
    fn failed() -> i64 {
        let e = errno();
        let kind = match e {
            2 => NOT_FOUND,
            1 | 13 => PERMISSION_DENIED,
            17 => ALREADY_EXISTS,
            20 => NOT_A_DIRECTORY,
            21 => IS_A_DIRECTORY,
            e if e == flags::ENOTEMPTY => DIRECTORY_NOT_EMPTY,
            _ => OTHER,
        };
        kind * 10000 + i64::from(e)
    }

    pub fn run(job: &mut Job) {
        let a = job.a.cast::<c_char>();
        let b = job.b.cast::<c_char>();
        // SAFETY: `a` and `b` are NUL-terminated; buffers are sized.
        unsafe {
            match job.op {
                READ => {
                    let fd = open(a, flags::CLOEXEC);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    let mut buf = [0u8; 64 * 1024];
                    loop {
                        let n = read(fd, buf.as_mut_ptr().cast(), buf.len());
                        if n < 0 {
                            if errno() == EINTR {
                                continue;
                            }
                            job.status = failed();
                            break;
                        }
                        if n == 0 {
                            break;
                        }
                        job.push(&buf[..n as usize]);
                    }
                    close(fd);
                }
                WRITE | APPEND => {
                    let mode = if job.op == WRITE { flags::TRUNC } else { flags::APPEND };
                    let fd = open(a, 1 | flags::CREAT | mode | flags::CLOEXEC, 0o666 as core::ffi::c_uint);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    let mut at = 0;
                    while at < job.b_len {
                        let n = write(fd, job.b.add(at).cast(), job.b_len - at);
                        if n < 0 {
                            if errno() == EINTR {
                                continue;
                            }
                            job.status = failed();
                            break;
                        }
                        at += n as usize;
                    }
                    if close(fd) != 0 && job.status == 0 {
                        job.status = failed();
                    }
                }
                EXISTS => {
                    if access(a, 0) != 0 {
                        job.status = failed();
                    }
                }
                REMOVE => {
                    if unlink(a) != 0 {
                        job.status = failed();
                    }
                }
                CREATE_DIR => {
                    if mkdir(a, 0o777) != 0 {
                        job.status = failed();
                    }
                }
                REMOVE_DIR => {
                    if rmdir(a) != 0 {
                        job.status = failed();
                    }
                }
                RENAME => {
                    if rename(a, b) != 0 {
                        job.status = failed();
                    }
                }
                LIST => {
                    let dir = opendir(a);
                    if dir.is_null() {
                        job.status = failed();
                        return;
                    }
                    loop {
                        let e = readdir(dir);
                        if e.is_null() {
                            break;
                        }
                        let name = e.add(flags::NAME);
                        let mut n = 0;
                        while name.add(n).read() != 0 {
                            n += 1;
                        }
                        let name = core::slice::from_raw_parts(name, n);
                        if name == b"." || name == b".." {
                            continue;
                        }
                        job.push(name);
                        job.push(&[0]);
                    }
                    closedir(dir);
                }
                INFO => {
                    // "d" for a directory, else "f" and the size in bytes.
                    let dir = opendir(a);
                    if !dir.is_null() {
                        closedir(dir);
                        job.push(b"d");
                        return;
                    }
                    let fd = open(a, flags::CLOEXEC);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    let size = lseek(fd, 0, 2);
                    close(fd);
                    if size < 0 {
                        job.status = failed();
                        return;
                    }
                    job.push(b"f");
                    job.push_int(size);
                }
                OPEN => {
                    // `b`: r read, w write (truncate), a append, x write a
                    // new file, u read and write without truncating.
                    let mode = match job.b.read() {
                        b'r' => 0,
                        b'w' => 1 | flags::CREAT | flags::TRUNC,
                        b'a' => 1 | flags::CREAT | flags::APPEND,
                        b'x' => 1 | flags::CREAT | flags::EXCL,
                        _ => 2 | flags::CREAT,
                    };
                    // A second letter `d`: direct I/O around the page cache.
                    let direct = job.b.add(1).read() == b'd';
                    let mode = if direct { mode | flags::DIRECT } else { mode };
                    let fd = open(a, mode | flags::CLOEXEC, 0o666 as core::ffi::c_uint);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    if direct {
                        // F_NOCACHE.
                        fcntl(fd, 48, 1);
                    }
                    job.push_int(i64::from(fd));
                }
                SYNC_DIR => {
                    let fd = open(a, flags::CLOEXEC);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    if fsync(fd) != 0 {
                        job.status = failed();
                    }
                    close(fd);
                }
                STAT => {
                    let Some((dev, dev_n, ino, mode, mode_n, size)) = STAT_LAYOUT else {
                        job.status = UNSUPPORTED * 10000;
                        return;
                    };
                    let mut buf = [0u8; 256];
                    let r = if job.b.read() == b'l' { lstat(a, buf.as_mut_ptr()) } else { stat(a, buf.as_mut_ptr()) };
                    if r != 0 {
                        job.status = failed();
                        return;
                    }
                    let kind: &[u8] = match field(&buf, mode, mode_n) & 0o170000 {
                        0o040000 => b"d",
                        0o100000 => b"f",
                        0o120000 => b"l",
                        _ => b"o",
                    };
                    job.push(kind);
                    for v in [field(&buf, dev, dev_n), field(&buf, ino, 8), field(&buf, size, 8)] {
                        job.push(b" ");
                        job.push_int(v as i64);
                    }
                }
                READ_LINK => {
                    let mut buf = [0u8; 4096];
                    let n = readlink(a, buf.as_mut_ptr().cast(), buf.len());
                    if n < 0 {
                        job.status = failed();
                        return;
                    }
                    job.push(&buf[..n as usize]);
                }
                EXE_PATH => {
                    let mut buf = [0u8; 4096];
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    {
                        let mut size = buf.len() as u32;
                        if _NSGetExecutablePath(buf.as_mut_ptr().cast(), &mut size) != 0 {
                            job.status = OTHER * 10000;
                            return;
                        }
                        // The path the program was started by may hold
                        // links and `..`: give the file itself.
                        let mut real = [0u8; 4096];
                        let found = if realpath(buf.as_ptr().cast(), real.as_mut_ptr().cast()).is_null() {
                            &buf
                        } else {
                            &real
                        };
                        let n = strlen(found.as_ptr().cast());
                        job.push(&found[..n]);
                    }
                    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
                    {
                        #[cfg(target_os = "freebsd")]
                        let link = c"/proc/curproc/file";
                        #[cfg(not(target_os = "freebsd"))]
                        let link = c"/proc/self/exe";
                        let n = readlink(link.as_ptr(), buf.as_mut_ptr().cast(), buf.len());
                        if n < 0 {
                            job.status = failed();
                            return;
                        }
                        job.push(&buf[..n as usize]);
                    }
                }
                TERMINAL => {
                    let [fd, _] = numbers::<2>(job.a);
                    let Ok(fd) = c_int::try_from(fd) else {
                        job.status = OTHER * 10000;
                        return;
                    };
                    if isatty(fd) != 1 {
                        job.status = NOT_FOUND * 10000;
                        return;
                    }
                    #[cfg(any(target_os = "linux", target_os = "android"))]
                    const TIOCGWINSZ: core::ffi::c_ulong = 0x5413;
                    #[cfg(not(any(target_os = "linux", target_os = "android")))]
                    const TIOCGWINSZ: core::ffi::c_ulong = 0x4008_7468;
                    // rows, columns, then pixels.
                    let mut size = [0u16; 4];
                    let (cols, rows) =
                        if ioctl(fd, TIOCGWINSZ, size.as_mut_ptr()) == 0 { (size[1], size[0]) } else { (0, 0) };
                    job.push_int(i64::from(cols));
                    job.push(b" ");
                    job.push_int(i64::from(rows));
                }
                ENV => {
                    let v = getenv(a);
                    if v.is_null() {
                        job.status = NOT_FOUND * 10000;
                        return;
                    }
                    job.push(core::slice::from_raw_parts(v.cast::<u8>(), strlen(v)));
                }
                _ => on_fd(job),
            }
        }
    }

    /// The operations on an open file.
    unsafe fn on_fd(job: &mut Job) {
        let [fd, x] = numbers::<2>(job.a);
        let Ok(fd) = c_int::try_from(fd) else {
            job.status = OTHER * 10000 + 9;
            return;
        };
        // SAFETY: `fd` is a descriptor the package opened, `b` holds `b_len`
        // bytes, and buffers are sized.
        unsafe {
            match job.op {
                CLOSE => {
                    if close(fd) != 0 {
                        job.status = failed();
                    }
                }
                READ_FD | READ_AT => {
                    // READ_FD: `b` is the most to read; READ_AT: `b` is the
                    // offset and the count.
                    let [p, q] = numbers::<2>(job.b);
                    let (mut offset, max) = if job.op == READ_FD { (-1, p) } else { (p, q) };
                    let mut want = max.clamp(0, 16 << 20) as usize;
                    if job.direct {
                        let (raw, buf) = aligned(want);
                        let n = loop {
                            let n = if offset < 0 {
                                read(fd, buf.cast(), want)
                            } else {
                                pread(fd, buf.cast(), want, offset)
                            };
                            if n < 0 && errno() == EINTR {
                                continue;
                            }
                            break n;
                        };
                        if n < 0 {
                            job.status = failed();
                        } else {
                            job.push(core::slice::from_raw_parts(buf, n as usize));
                        }
                        sys::dealloc(raw);
                        return;
                    }
                    job.reserve(want + 3);
                    let mut got = 0;
                    while got < want {
                        let p = job.out.add(got).cast();
                        let n = if offset < 0 { read(fd, p, want - got) } else { pread(fd, p, want - got, offset) };
                        if n < 0 {
                            if errno() == EINTR {
                                continue;
                            }
                            job.status = failed();
                            return;
                        }
                        if n == 0 {
                            break;
                        }
                        got += n as usize;
                        if offset >= 0 {
                            offset += n as i64;
                        }
                        if !job.binary && (got == want || job.op == READ_FD) {
                            // Finish a UTF-8 sequence cut at the end.
                            let more = missing_tail(core::slice::from_raw_parts(job.out, got));
                            if more == 0 {
                                break;
                            }
                            want = got + more;
                        }
                    }
                    job.len = got;
                }
                WRITE_FD | WRITE_AT => {
                    // Direct I/O writes from an aligned copy.
                    let (raw, from) = if job.direct {
                        let (raw, buf) = aligned(job.b_len);
                        core::ptr::copy_nonoverlapping(job.b, buf, job.b_len);
                        (raw, buf)
                    } else {
                        (core::ptr::null_mut(), job.b)
                    };
                    let mut at = 0;
                    while at < job.b_len {
                        let p = from.add(at).cast();
                        let n = if job.op == WRITE_FD {
                            write(fd, p, job.b_len - at)
                        } else {
                            pwrite(fd, p, job.b_len - at, x + at as i64)
                        };
                        if n < 0 {
                            if errno() == EINTR {
                                continue;
                            }
                            job.status = failed();
                            break;
                        }
                        at += n as usize;
                    }
                    if !raw.is_null() {
                        sys::dealloc(raw);
                    }
                }
                ALLOCATE => {
                    let [length] = numbers::<1>(job.b);
                    if !allocate(fd, x, length) {
                        job.status = failed();
                    }
                }
                SYNC | SYNC_DATA => {
                    if !sync_fd(fd, job.op == SYNC_DATA) {
                        job.status = failed();
                    }
                }
                SIZE => {
                    let here = lseek(fd, 0, 1);
                    let size = lseek(fd, 0, 2);
                    if here < 0 || size < 0 || lseek(fd, here, 0) < 0 {
                        job.status = failed();
                        return;
                    }
                    job.push_int(size);
                }
                _ => job.status = UNSUPPORTED * 10000,
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;

    /// Not yet on Windows (chapter 25.10, known deviations).
    pub fn run(job: &mut Job) {
        job.status = UNSUPPORTED * 10000;
    }
}
