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
struct Job {
    op: i64,
    /// NUL-terminated copies, from `sys::alloc`.
    a: *mut u8,
    b: *mut u8,
    /// `b`'s bytes without the NUL.
    b_len: usize,
    /// The text result in a growing `sys::alloc` buffer.
    out: *mut u8,
    len: usize,
    cap: usize,
    status: i64,
}

impl Job {
    fn push(&mut self, more: &[u8]) {
        if self.len + more.len() > self.cap {
            self.cap = (self.cap * 2).max(self.len + more.len()).max(64);
            // SAFETY: `out` is null or from `sys::alloc`.
            self.out =
                unsafe { if self.out.is_null() { sys::alloc(self.cap) } else { sys::realloc(self.out, self.cap) } };
        }
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.out.add(self.len), more.len()) };
        self.len += more.len();
    }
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

/// Run `op` on paths `a` and `b` and write its text result to `out`.
///
/// # Safety
/// `out` is writable; `a` and `b` point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_fs(out: *mut Str, op: i64, a: *const Str, b: *const Str) {
    // SAFETY: guaranteed by the caller.
    let (a, b) = unsafe { ((*a).bytes(), (*b).bytes()) };
    let mut job =
        Job { op, a: c_copy(a), b: c_copy(b), b_len: b.len(), out: core::ptr::null_mut(), len: 0, cap: 0, status: 0 };
    if a.contains(&0) || (matches!(op, RENAME) && b.contains(&0)) {
        job.status = INVALID_DATA * 10000;
    } else {
        fiber::offload(run, (&raw mut job).cast());
    }
    // SAFETY: `out` holds `len` bytes when not null.
    let bytes: &[u8] = if job.out.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(job.out, job.len) } };
    if job.status == 0 && core::str::from_utf8(bytes).is_err() {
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

/// The status of the fiber's last `dovy_rt_fs`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fs_status() -> i64 {
    fiber::fs_status()
}

fn run(arg: *mut u8) {
    // SAFETY: `arg` is the parked fiber's job.
    let job = unsafe { &mut *arg.cast::<Job>() };
    imp::run(job);
}

#[cfg(unix)]
mod imp {
    use super::*;
    use core::ffi::{c_char, c_int, c_void};

    unsafe extern "C" {
        fn open(path: *const c_char, flags: c_int, mode: c_int) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;
        fn access(path: *const c_char, mode: c_int) -> c_int;
        fn unlink(path: *const c_char) -> c_int;
        fn mkdir(path: *const c_char, mode: u32) -> c_int;
        fn rmdir(path: *const c_char) -> c_int;
        fn rename(from: *const c_char, to: *const c_char) -> c_int;
        fn opendir(path: *const c_char) -> *mut c_void;
        fn readdir(dir: *mut c_void) -> *const u8;
        fn closedir(dir: *mut c_void) -> c_int;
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
        pub const CLOEXEC: i32 = 0o2000000;
        pub const ENOTEMPTY: i32 = 39;
        /// Where a `dirent`'s name starts.
        pub const NAME: usize = 19;
    }
    #[cfg(not(target_os = "linux"))]
    mod flags {
        pub const CREAT: i32 = 0x200;
        pub const TRUNC: i32 = 0x400;
        pub const APPEND: i32 = 0x8;
        #[cfg(target_os = "freebsd")]
        pub const CLOEXEC: i32 = 0x100000;
        #[cfg(not(target_os = "freebsd"))]
        pub const CLOEXEC: i32 = 0x1000000;
        pub const ENOTEMPTY: i32 = 66;
        #[cfg(target_os = "freebsd")]
        pub const NAME: usize = 24;
        #[cfg(not(target_os = "freebsd"))]
        pub const NAME: usize = 21;
    }
    const EINTR: i32 = 4;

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
                    let fd = open(a, flags::CLOEXEC, 0);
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
                    let fd = open(a, 1 | flags::CREAT | mode | flags::CLOEXEC, 0o666);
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
                    let fd = open(a, flags::CLOEXEC, 0);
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
                    let mut digits = [0u8; 20];
                    let mut i = digits.len();
                    let mut v = size as u64;
                    loop {
                        i -= 1;
                        digits[i] = b'0' + (v % 10) as u8;
                        v /= 10;
                        if v == 0 {
                            break;
                        }
                    }
                    job.push(&digits[i..]);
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
