// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Running other programs, for the standard library's `os` package
//! (chapter 17): `os.run` starts a program with its arguments, working
//! directory and environment, writes its standard input, collects its
//! standard output and error, and waits for it, killing it past a
//! deadline. The call blocks, so it runs on the scheduler's I/O threads
//! while the calling fiber is parked, as file operations do (`fs`).
//!
//! The package calls `dovy_rt_fs` with [`RUN`]: `a` holds the request as
//! fields, each `LENGTH:BYTES`, in this order: the deadline in
//! milliseconds (`-1` for none), `1` to start from an empty environment,
//! `1` to let the program write to this process's standard output and
//! error instead of collecting them, the working directory (empty to keep the caller's), the program, the
//! count of arguments and the arguments, the count of environment changes
//! and the changes (`NAME=VALUE` sets a variable, `NAME` removes it). `b`
//! is the standard input. The result is `STATUS TIMED_OUT OUT_LEN
//! ERR_LEN`, a line break, then the output and the error output, each
//! made valid UTF-8 (a byte that is not is replaced by U+FFFD). `STATUS`
//! is the exit status, or minus the signal that ended the program.

use crate::fs::Job;
use crate::sys;

/// The operation, as the package numbers it.
pub const RUN: i64 = 28;

/// Whether `op` is this module's.
pub fn owns(op: i64) -> bool {
    op == RUN
}

/// The kinds of `IoErrorKind` in the package, counted from 1.
const NOT_FOUND: i64 = 1;
const PERMISSION_DENIED: i64 = 2;
const INVALID_DATA: i64 = 7;
const OTHER: i64 = 9;

/// How long the output of a program killed at its deadline is still read,
/// in case a program it started keeps the pipes open.
const GRACE_NS: u64 = 2_000_000_000;

/// A request, read from the job's `a`.
struct Request<'a> {
    deadline_ms: i64,
    clear_env: bool,
    /// Where the program's standard output and error go.
    out: To<'a>,
    err: To<'a>,
    dir: &'a [u8],
    program: &'a [u8],
    args: List<'a>,
    env: List<'a>,
}

/// Where one of the program's output streams goes: collected through a
/// pipe, this process's own stream, or a file made or emptied for it.
#[derive(Clone, Copy, PartialEq)]
enum To<'a> {
    Collect,
    Inherit,
    File(&'a [u8]),
}

/// A counted list of fields, read again each time it is walked.
#[derive(Clone, Copy)]
struct List<'a> {
    bytes: &'a [u8],
    count: usize,
}

impl<'a> List<'a> {
    fn iter(self) -> impl Iterator<Item = &'a [u8]> {
        let mut f = Fields { bytes: self.bytes, at: 0 };
        (0..self.count).map_while(move |_| f.next())
    }
}

/// The name of an environment entry, up to its `=`.
fn name_of(e: &[u8]) -> &[u8] {
    &e[..e.iter().position(|b| *b == b'=').unwrap_or(e.len())]
}

/// The fields of `bytes`, each `LENGTH:BYTES`.
struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    fn next(&mut self) -> Option<&'a [u8]> {
        let mut len = 0usize;
        loop {
            let c = *self.bytes.get(self.at)?;
            self.at += 1;
            if c == b':' {
                break;
            }
            if !c.is_ascii_digit() {
                return None;
            }
            len = len.checked_mul(10)?.checked_add(usize::from(c - b'0'))?;
        }
        let end = self.at.checked_add(len)?;
        let field = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(field)
    }

    fn number(&mut self) -> Option<i64> {
        let f = self.next()?;
        let (neg, digits) = match f.split_first() {
            Some((b'-', rest)) => (true, rest),
            _ => (false, f),
        };
        if digits.is_empty() {
            return None;
        }
        let mut v: i64 = 0;
        for &c in digits {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v.checked_mul(10)?.checked_add(i64::from(c - b'0'))?;
        }
        Some(if neg { -v } else { v })
    }

    /// A count, then that many fields.
    fn list(&mut self) -> Option<List<'a>> {
        let count = usize::try_from(self.number()?).ok()?;
        let start = self.at;
        for _ in 0..count {
            self.next()?;
        }
        Some(List { bytes: &self.bytes[start..self.at], count })
    }
}

fn parse(bytes: &[u8]) -> Option<Request<'_>> {
    let mut f = Fields { bytes, at: 0 };
    let deadline_ms = f.number()?;
    let clear_env = f.number()? == 1;
    // 0: both collected; 1: both inherited; otherwise 10 + out + 3 * err
    // with 0 collected, 1 inherited and 2 a file, whose paths end the
    // request.
    let streams = f.number()?;
    let dir = f.next()?;
    let program = f.next()?;
    let args = f.list()?;
    let env = f.list()?;
    let (mut out, mut err) = match streams {
        0 => (To::Collect, To::Collect),
        1 => (To::Inherit, To::Inherit),
        10..=18 => {
            let mode = |m: i64| if m == 0 { To::Collect } else { To::Inherit };
            (mode((streams - 10) % 3), mode((streams - 10) / 3))
        }
        _ => return None,
    };
    if streams >= 10 {
        let (o, e) = (f.next()?, f.next()?);
        if (streams - 10) % 3 == 2 {
            out = To::File(o);
        }
        if (streams - 10) / 3 == 2 {
            err = To::File(e);
        }
        if [out, err].iter().any(|t| matches!(t, To::File(p) if p.is_empty() || p.contains(&0))) {
            return None;
        }
    }
    let r = Request { deadline_ms, clear_env, out, err, dir, program, args, env };
    let names_ok = env.iter().all(|e| !name_of(e).is_empty() && !e.contains(&0));
    (f.at == bytes.len() && !program.is_empty() && names_ok).then_some(r)
}

/// Collected output: bytes in a growing `sys::alloc` buffer.
struct Buf {
    p: *mut u8,
    len: usize,
    cap: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { p: core::ptr::null_mut(), len: 0, cap: 0 }
    }

    fn push(&mut self, more: &[u8]) {
        if self.len + more.len() > self.cap {
            self.cap = (self.cap * 2).max(self.len + more.len()).max(4096);
            // SAFETY: `p` is null or from `sys::alloc`.
            self.p = unsafe { if self.p.is_null() { sys::alloc(self.cap) } else { sys::realloc(self.p, self.cap) } };
        }
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.p.add(self.len), more.len()) };
        self.len += more.len();
    }

    fn bytes(&self) -> &[u8] {
        if self.p.is_null() {
            &[]
        } else {
            // SAFETY: `p` holds `len` bytes.
            unsafe { core::slice::from_raw_parts(self.p, self.len) }
        }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        if !self.p.is_null() {
            // SAFETY: from `sys::alloc`, no longer used.
            unsafe { sys::dealloc(self.p) };
        }
    }
}

/// `bytes` as UTF-8, each invalid sequence replaced by U+FFFD.
fn push_lossy(job: &mut Job, bytes: &[u8]) {
    for chunk in bytes.utf8_chunks() {
        job.push(chunk.valid().as_bytes());
        if !chunk.invalid().is_empty() {
            job.push("\u{FFFD}".as_bytes());
        }
    }
}

fn lossy_len(bytes: &[u8]) -> usize {
    bytes.utf8_chunks().map(|c| c.valid().len() + if c.invalid().is_empty() { 0 } else { 3 }).sum()
}

/// What a finished run gives back.
fn finish(job: &mut Job, status: i64, timed_out: bool, out: &Buf, err: &Buf) {
    if status < 0 {
        job.push(b"-");
    }
    job.push_int(status.abs());
    job.push(if timed_out { b" 1 " } else { b" 0 " });
    job.push_int(lossy_len(out.bytes()) as i64);
    job.push(b" ");
    job.push_int(lossy_len(err.bytes()) as i64);
    job.push(b"\n");
    push_lossy(job, out.bytes());
    push_lossy(job, err.bytes());
}

/// Run the request in `job`.
pub fn run(job: &mut Job) {
    // SAFETY: `a` is NUL-terminated and stays alive for the job.
    let a = unsafe { core::slice::from_raw_parts(job.a, strlen(job.a)) };
    // SAFETY: `b` holds `b_len` bytes.
    let input = unsafe { core::slice::from_raw_parts(job.b, job.b_len) };
    let Some(request) = parse(a) else {
        job.status = INVALID_DATA * 10000;
        return;
    };
    imp::run(job, &request, input);
}

fn strlen(p: *const u8) -> usize {
    let mut n = 0;
    // SAFETY: `p` is NUL-terminated.
    unsafe {
        while p.add(n).read() != 0 {
            n += 1;
        }
    }
    n
}

/// A NUL-terminated copy, from `sys::alloc`.
#[cfg(unix)]
fn c_string(bytes: &[u8]) -> *mut u8 {
    let p = sys::alloc(bytes.len() + 1);
    // SAFETY: `p` has room for the bytes and the NUL.
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        p.add(bytes.len()).write(0);
    }
    p
}

/// The milliseconds left before `deadline` (nanoseconds on `sys::now`),
/// for a wait: -1 for none, at least 0.
fn left_ms(deadline: Option<u64>) -> i64 {
    match deadline {
        None => -1,
        Some(d) => {
            let now = sys::now();
            if now >= d { 0 } else { ((d - now) / 1_000_000 + 1).min(i64::from(i32::MAX) as u64) as i64 }
        }
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use core::ffi::{c_char, c_int, c_short, c_void};

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: c_short,
        revents: c_short,
    }

    unsafe extern "C" {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn pipe(fds: *mut c_int) -> c_int;
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn poll(fds: *mut PollFd, n: u64, timeout: c_int) -> c_int;
        fn kill(pid: c_int, sig: c_int) -> c_int;
        fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
        fn posix_spawnp(
            pid: *mut c_int,
            file: *const c_char,
            actions: *const c_void,
            attr: *const c_void,
            argv: *const *const c_char,
            envp: *const *const c_char,
        ) -> c_int;
        fn posix_spawn_file_actions_init(actions: *mut c_void) -> c_int;
        fn posix_spawn_file_actions_destroy(actions: *mut c_void) -> c_int;
        fn posix_spawn_file_actions_adddup2(actions: *mut c_void, fd: c_int, new: c_int) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn posix_spawn_file_actions_addinherit_np(actions: *mut c_void, fd: c_int) -> c_int;
        fn posix_spawn_file_actions_addchdir_np(actions: *mut c_void, path: *const c_char) -> c_int;
        fn posix_spawnattr_init(attr: *mut c_void) -> c_int;
        fn posix_spawnattr_destroy(attr: *mut c_void) -> c_int;
        fn posix_spawnattr_setflags(attr: *mut c_void, flags: c_short) -> c_int;
        fn posix_spawnattr_setsigmask(attr: *mut c_void, mask: *const c_void) -> c_int;
        fn posix_spawnattr_setsigdefault(attr: *mut c_void, set: *const c_void) -> c_int;
        fn sigemptyset(set: *mut c_void) -> c_int;
        fn sigaddset(set: *mut c_void, sig: c_int) -> c_int;
        fn pthread_sigmask(how: c_int, set: *const c_void, old: *mut c_void) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn _NSGetEnviron() -> *mut *const *const c_char;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(any(target_os = "freebsd", target_os = "android"), link_name = "__error")]
        fn errno_location() -> *mut c_int;
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    unsafe extern "C" {
        static environ: *const *const c_char;
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    mod c {
        pub const O_NONBLOCK: i32 = 0o4000;
        pub const O_CLOEXEC: i32 = 0o2000000;
        // O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC
        pub const CREATE: i32 = 1 | 0o100 | 0o1000 | 0o2000000;
        pub const EAGAIN: i32 = 11;
        pub const SIG_BLOCK: i32 = 0;
        pub const SPAWN_FLAGS: i16 = 0x04 | 0x08;
    }
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    mod c {
        pub const O_NONBLOCK: i32 = 4;
        #[cfg(target_os = "freebsd")]
        pub const O_CLOEXEC: i32 = 0x100000;
        // O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC
        #[cfg(target_os = "freebsd")]
        pub const CREATE: i32 = 1 | 0x200 | 0x400 | 0x100000;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        pub const CREATE: i32 = 1 | 0x200 | 0x400 | 0x1000000;
        pub const EAGAIN: i32 = 35;
        pub const SIG_BLOCK: i32 = 1;
        // POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK, and on Apple
        // systems POSIX_SPAWN_CLOEXEC_DEFAULT: the child gets only its
        // three standard descriptors.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        pub const SPAWN_FLAGS: i16 = 0x04 | 0x08 | 0x4000;
        #[cfg(target_os = "freebsd")]
        pub const SPAWN_FLAGS: i16 = 0x10 | 0x20;
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const F_SETFD: c_int = 2;
    const F_GETFL: c_int = 3;
    const F_SETFL: c_int = 4;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const FD_CLOEXEC: c_int = 1;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const F_SETNOSIGPIPE: c_int = 73;
    const EINTR: i32 = 4;
    const SIGKILL: c_int = 9;
    const SIGPIPE: c_int = 13;
    const POLLIN: c_short = 1;
    const POLLOUT: c_short = 4;

    fn errno() -> i32 {
        // SAFETY: errno is thread-local and always readable.
        unsafe { *errno_location() }
    }

    fn failed(e: i32) -> i64 {
        let kind = match e {
            2 | 20 => NOT_FOUND,
            1 | 13 => PERMISSION_DENIED,
            _ => OTHER,
        };
        kind * 10000 + i64::from(e)
    }

    /// The process's environment.
    fn environment() -> *const *const c_char {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        // SAFETY: always valid in a program.
        unsafe {
            *_NSGetEnviron()
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        // SAFETY: the C library's environment.
        unsafe {
            environ
        }
    }

    /// A pipe whose two ends are closed in programs this one starts. On
    /// Linux and FreeBSD both ends are made so atomically (`pipe2`), so a
    /// program another thread starts meanwhile cannot inherit them; Apple
    /// systems have no `pipe2`, and there each program is started with
    /// `POSIX_SPAWN_CLOEXEC_DEFAULT`, which closes every descriptor it is
    /// not given.
    fn pipe_pair() -> Option<[c_int; 2]> {
        let mut fds = [-1 as c_int; 2];
        // SAFETY: `fds` has room for two descriptors.
        unsafe {
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            if pipe2(fds.as_mut_ptr(), c::O_CLOEXEC) != 0 {
                return None;
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                if pipe(fds.as_mut_ptr()) != 0 {
                    return None;
                }
                for fd in fds {
                    fcntl(fd, F_SETFD, FD_CLOEXEC);
                }
            }
        }
        Some(fds)
    }

    fn close_all(fds: &[c_int]) {
        for &fd in fds {
            if fd >= 0 {
                // SAFETY: an open descriptor of this call's.
                unsafe { close(fd) };
            }
        }
    }

    fn nonblocking(fd: c_int) {
        // SAFETY: `fd` is open.
        unsafe {
            let fl = fcntl(fd, F_GETFL);
            fcntl(fd, F_SETFL, fl | c::O_NONBLOCK);
        }
    }

    /// The child's environment: the process's, or none, with the changes.
    /// The strings it points to are the process's, or copies that `run`
    /// frees (the entries past `kept`).
    fn child_env(request: &Request<'_>) -> (*mut *const c_char, usize, usize) {
        let mut count = 0usize;
        let env = environment();
        if !request.clear_env && !env.is_null() {
            // SAFETY: the environment is a null-terminated array.
            unsafe {
                while !(*env.add(count)).is_null() {
                    count += 1;
                }
            }
        }
        let size = core::mem::size_of::<*const c_char>();
        let list = sys::alloc((count + request.env.count + 1) * size).cast::<*const c_char>();
        let mut n = 0usize;
        // SAFETY: `list` has room for every entry and the null.
        unsafe {
            for i in 0..count {
                let e = *env.add(i);
                let bytes = core::slice::from_raw_parts(e.cast::<u8>(), strlen(e.cast()));
                let name = name_of(bytes);
                if !request.env.iter().any(|c| name_of(c) == name) {
                    *list.add(n) = e;
                    n += 1;
                }
            }
            let kept = n;
            for (i, c) in request.env.iter().enumerate() {
                // A later change to the same name wins.
                let later = request.env.iter().skip(i + 1).any(|d| name_of(d) == name_of(c));
                if c.contains(&b'=') && !later {
                    *list.add(n) = c_string(c).cast();
                    n += 1;
                }
            }
            *list.add(n) = core::ptr::null();
            (list, kept, n)
        }
    }

    pub fn run(job: &mut Job, request: &Request<'_>, input: &[u8]) {
        // The arguments, the program's name first.
        let size = core::mem::size_of::<*const c_char>();
        let argv = sys::alloc((request.args.count + 2) * size).cast::<*const c_char>();
        let program = c_string(request.program);
        // SAFETY: `argv` has room for the program, the arguments and null.
        unsafe {
            *argv = program.cast();
            for (i, a) in request.args.iter().enumerate() {
                *argv.add(i + 1) = c_string(a).cast();
            }
            *argv.add(request.args.count + 1) = core::ptr::null();
        }
        let (envp, kept, n_env) = child_env(request);
        let dir = (!request.dir.is_empty()).then(|| c_string(request.dir));
        spawn_and_wait(job, request, input, program, argv, envp, dir);
        // SAFETY: all from `sys::alloc`, no longer used.
        unsafe {
            for i in 0..=request.args.count {
                sys::dealloc((*argv.add(i)).cast_mut().cast());
            }
            for i in kept..n_env {
                sys::dealloc((*envp.add(i)).cast_mut().cast());
            }
            sys::dealloc(argv.cast());
            sys::dealloc(envp.cast());
            if let Some(d) = dir {
                sys::dealloc(d);
            }
        }
    }

    fn spawn_and_wait(
        job: &mut Job,
        request: &Request<'_>,
        input: &[u8],
        program: *mut u8,
        argv: *mut *const c_char,
        envp: *mut *const c_char,
        dir: Option<*mut u8>,
    ) {
        // A write to a pipe whose reader is gone gives EPIPE on this thread
        // instead of ending the process; the child starts with no signal
        // blocked (`SETSIGMASK`) and SIGPIPE at its default.
        let mut set = [0u64; 16];
        // SAFETY: `set` is larger than any system's `sigset_t`.
        unsafe {
            sigemptyset(set.as_mut_ptr().cast());
            sigaddset(set.as_mut_ptr().cast(), SIGPIPE);
            pthread_sigmask(c::SIG_BLOCK, set.as_ptr().cast(), core::ptr::null_mut());
        }
        let (Some(i), Some(o)) = (pipe_pair(), pipe_pair()) else {
            job.status = failed(errno());
            return;
        };
        let Some(e) = pipe_pair() else {
            let err = errno();
            close_all(&[i[0], i[1], o[0], o[1]]);
            job.status = failed(err);
            return;
        };
        // A stream that goes to a file: the file, made or emptied.
        let mut files = [-1 as c_int; 2];
        for (k, to) in [request.out, request.err].into_iter().enumerate() {
            let To::File(path) = to else { continue };
            let name = c_string(path);
            // SAFETY: `name` is NUL-terminated.
            let fd = unsafe { open(name.cast(), c::CREATE, 0o666 as c_int) };
            let err = errno();
            // SAFETY: from `c_string`.
            unsafe { sys::dealloc(name) };
            if fd < 0 {
                close_all(&[i[0], i[1], o[0], o[1], e[0], e[1]]);
                close_all(&files);
                job.status = failed(err);
                return;
            }
            files[k] = fd;
        }
        let mut actions = [0u64; 32];
        let mut attr = [0u64; 64];
        let mut empty = [0u64; 16];
        let mut pid: c_int = 0;
        // SAFETY: the buffers are larger than the systems' structures; the
        // strings are NUL-terminated and the arrays null-terminated.
        let spawned = unsafe {
            posix_spawn_file_actions_init(actions.as_mut_ptr().cast());
            posix_spawn_file_actions_adddup2(actions.as_mut_ptr().cast(), i[0], 0);
            for (k, (to, pipe)) in [(request.out, o[1]), (request.err, e[1])].into_iter().enumerate() {
                let fd = k as c_int + 1;
                match to {
                    To::Collect => {
                        posix_spawn_file_actions_adddup2(actions.as_mut_ptr().cast(), pipe, fd);
                    }
                    To::File(_) => {
                        posix_spawn_file_actions_adddup2(actions.as_mut_ptr().cast(), files[k], fd);
                    }
                    To::Inherit => {
                        // Apple systems close what is not named
                        // (`POSIX_SPAWN_CLOEXEC_DEFAULT`).
                        #[cfg(any(target_os = "macos", target_os = "ios"))]
                        posix_spawn_file_actions_addinherit_np(actions.as_mut_ptr().cast(), fd);
                    }
                }
            }
            if let Some(d) = dir {
                posix_spawn_file_actions_addchdir_np(actions.as_mut_ptr().cast(), d.cast());
            }
            posix_spawnattr_init(attr.as_mut_ptr().cast());
            posix_spawnattr_setflags(attr.as_mut_ptr().cast(), c::SPAWN_FLAGS);
            sigemptyset(empty.as_mut_ptr().cast());
            posix_spawnattr_setsigmask(attr.as_mut_ptr().cast(), empty.as_ptr().cast());
            posix_spawnattr_setsigdefault(attr.as_mut_ptr().cast(), set.as_ptr().cast());
            let r = posix_spawnp(&mut pid, program.cast(), actions.as_ptr().cast(), attr.as_ptr().cast(), argv, envp);
            posix_spawn_file_actions_destroy(actions.as_mut_ptr().cast());
            posix_spawnattr_destroy(attr.as_mut_ptr().cast());
            r
        };
        close_all(&[i[0], o[1], e[1]]);
        close_all(&files);
        if spawned != 0 {
            close_all(&[i[1], o[0], e[0]]);
            job.status = failed(spawned);
            return;
        }
        let (mut stdin, mut stdout, mut stderr) = (i[1], o[0], e[0]);
        // Only a collected stream is read.
        if request.out != To::Collect {
            close_all(&[stdout]);
            stdout = -1;
        }
        if request.err != To::Collect {
            close_all(&[stderr]);
            stderr = -1;
        }
        for fd in [stdin, stdout, stderr] {
            if fd >= 0 {
                nonblocking(fd);
            }
        }
        // Apple systems send the SIGPIPE of a write to a pipe whose reader
        // is gone to the whole process, where a thread that has it unblocked
        // takes it and the program ends: the pipe itself is told to give
        // EPIPE alone. A child that stops reading its input is no failure.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if stdin >= 0 {
            // SAFETY: `stdin` is our open descriptor.
            unsafe { fcntl(stdin, F_SETNOSIGPIPE, 1 as c_int) };
        }
        if input.is_empty() {
            close_all(&[stdin]);
            stdin = -1;
        }
        let deadline = (request.deadline_ms >= 0).then(|| sys::now() + request.deadline_ms as u64 * 1_000_000);
        let (mut out, mut err) = (Buf::new(), Buf::new());
        let mut written = 0usize;
        let mut timed_out = false;
        let mut grace: Option<u64> = None;
        let mut buf = [0u8; 64 * 1024];
        while stdout >= 0 || stderr >= 0 || stdin >= 0 {
            let mut fds: [PollFd; 3] = core::array::from_fn(|_| PollFd { fd: -1, events: 0, revents: 0 });
            fds[0] = PollFd { fd: stdin, events: POLLOUT, revents: 0 };
            fds[1] = PollFd { fd: stdout, events: POLLIN, revents: 0 };
            fds[2] = PollFd { fd: stderr, events: POLLIN, revents: 0 };
            let limit = grace.or(deadline);
            let wait = left_ms(limit);
            // SAFETY: `fds` holds three entries; negative ones are skipped.
            let ready = unsafe { poll(fds.as_mut_ptr(), 3, wait as c_int) };
            if ready < 0 {
                if errno() == EINTR {
                    continue;
                }
                break;
            }
            if ready == 0 && limit.is_some_and(|d| sys::now() >= d) {
                if grace.is_some() {
                    // Something the program started holds the pipes.
                    break;
                }
                // SAFETY: `pid` is our child, not yet waited for.
                unsafe { kill(pid, SIGKILL) };
                timed_out = true;
                close_all(&[stdin]);
                stdin = -1;
                grace = Some(sys::now() + GRACE_NS);
                continue;
            }
            if stdin >= 0 && fds[0].revents != 0 {
                let rest = &input[written..];
                // SAFETY: `rest` is readable for its length.
                let n = unsafe { write(stdin, rest.as_ptr().cast(), rest.len().min(buf.len())) };
                if n > 0 {
                    written += n as usize;
                }
                let gone = n < 0 && errno() != c::EAGAIN && errno() != EINTR;
                if written == input.len() || gone {
                    close_all(&[stdin]);
                    stdin = -1;
                }
            }
            for (k, fd, sink) in [(1usize, &mut stdout, &mut out), (2, &mut stderr, &mut err)] {
                if *fd < 0 || fds[k].revents == 0 {
                    continue;
                }
                // SAFETY: `buf` is writable for its length.
                let n = unsafe { read(*fd, buf.as_mut_ptr().cast(), buf.len()) };
                if n > 0 {
                    sink.push(&buf[..n as usize]);
                } else if n == 0 || (errno() != c::EAGAIN && errno() != EINTR) {
                    close_all(&[*fd]);
                    *fd = -1;
                }
            }
        }
        close_all(&[stdin, stdout, stderr]);
        let mut status: c_int = 0;
        loop {
            // SAFETY: `pid` is our child.
            let r = unsafe { waitpid(pid, &mut status, 0) };
            if r >= 0 || errno() != EINTR {
                break;
            }
        }
        let code = if status & 0x7f == 0 { i64::from((status >> 8) & 0xff) } else { -i64::from(status & 0x7f) };
        finish(job, code, timed_out, &out, &err);
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use core::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }

    #[repr(C)]
    struct StartupInfo {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        x_size: u32,
        y_size: u32,
        x_chars: u32,
        y_chars: u32,
        fill: u32,
        flags: u32,
        show: u16,
        reserved2: u16,
        reserved3: *mut u8,
        stdin: Handle,
        stdout: Handle,
        stderr: Handle,
    }

    #[repr(C)]
    struct ProcessInformation {
        process: Handle,
        thread: Handle,
        process_id: u32,
        thread_id: u32,
    }

    unsafe extern "system" {
        fn CreatePipe(read: *mut Handle, write: *mut Handle, attrs: *const SecurityAttributes, size: u32) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            attrs: *const SecurityAttributes,
            creation: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn SetHandleInformation(h: Handle, mask: u32, flags: u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn ReadFile(h: Handle, buf: *mut u8, n: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn WriteFile(h: Handle, buf: *const u8, n: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn CreateProcessW(
            app: *const u16,
            command: *mut u16,
            process_attrs: *const c_void,
            thread_attrs: *const c_void,
            inherit: i32,
            flags: u32,
            env: *const c_void,
            dir: *const u16,
            startup: *const StartupInfo,
            info: *mut ProcessInformation,
        ) -> i32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
        fn TerminateProcess(h: Handle, code: u32) -> i32;
        fn CreateThread(
            attrs: *const c_void,
            stack: usize,
            start: extern "system" fn(*mut c_void) -> u32,
            arg: *mut c_void,
            flags: u32,
            id: *mut u32,
        ) -> Handle;
        fn GetLastError() -> u32;
        fn CancelSynchronousIo(thread: Handle) -> i32;
        fn GetStdHandle(which: u32) -> Handle;
        fn GetCurrentProcess() -> Handle;
        fn DuplicateHandle(
            from_process: Handle,
            from: Handle,
            to_process: Handle,
            to: *mut Handle,
            access: u32,
            inherit: i32,
            options: u32,
        ) -> i32;
        fn SwitchToThread() -> i32;
        fn GetEnvironmentStringsW() -> *mut u16;
        fn FreeEnvironmentStringsW(env: *mut u16) -> i32;
        fn MultiByteToWideChar(page: u32, flags: u32, s: *const u8, n: i32, out: *mut u16, size: i32) -> i32;
    }

    const HANDLE_FLAG_INHERIT: u32 = 1;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const DUPLICATE_SAME_ACCESS: u32 = 2;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const FILE_SHARE_DELETE: u32 = 4;
    const CREATE_ALWAYS: u32 = 2;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

    /// Held while a program is started (see `run`).
    static SPAWNING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    struct SpawnLock;

    impl SpawnLock {
        fn take() -> SpawnLock {
            use core::sync::atomic::Ordering;
            while SPAWNING.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
                // SAFETY: gives up the rest of the time slice.
                unsafe { SwitchToThread() };
            }
            SpawnLock
        }
    }

    impl Drop for SpawnLock {
        fn drop(&mut self) {
            SPAWNING.store(false, core::sync::atomic::Ordering::Release);
        }
    }
    const STARTF_USESTDHANDLES: u32 = 0x100;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x400;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const INFINITE: u32 = 0xFFFF_FFFF;
    const WAIT_TIMEOUT: u32 = 0x102;
    const CP_UTF8: u32 = 65001;

    fn failed(e: u32) -> i64 {
        let kind = match e {
            2 | 3 | 267 => NOT_FOUND,
            5 => PERMISSION_DENIED,
            _ => OTHER,
        };
        kind * 10000 + i64::from(e)
    }

    /// UTF-16 text in a growing buffer.
    struct Wide {
        p: *mut u16,
        len: usize,
        cap: usize,
    }

    impl Wide {
        fn new() -> Wide {
            Wide { p: core::ptr::null_mut(), len: 0, cap: 0 }
        }

        fn push_unit(&mut self, u: u16) {
            if self.len + 1 > self.cap {
                self.cap = (self.cap * 2).max(256);
                // SAFETY: `p` is null or from `sys::alloc`.
                self.p = unsafe {
                    if self.p.is_null() { sys::alloc(self.cap * 2) } else { sys::realloc(self.p.cast(), self.cap * 2) }
                }
                .cast();
            }
            // SAFETY: room for one more unit.
            unsafe { self.p.add(self.len).write(u) };
            self.len += 1;
        }

        fn push_utf8(&mut self, s: &[u8]) {
            if s.is_empty() {
                return;
            }
            // SAFETY: the sizes are those of the buffers.
            unsafe {
                let n = MultiByteToWideChar(CP_UTF8, 0, s.as_ptr(), s.len() as i32, core::ptr::null_mut(), 0);
                for _ in 0..n {
                    self.push_unit(0);
                }
                self.len -= n as usize;
                MultiByteToWideChar(CP_UTF8, 0, s.as_ptr(), s.len() as i32, self.p.add(self.len), n);
                self.len += n as usize;
            }
        }
    }

    impl Drop for Wide {
        fn drop(&mut self) {
            if !self.p.is_null() {
                // SAFETY: from `sys::alloc`.
                unsafe { sys::dealloc(self.p.cast()) };
            }
        }
    }

    /// One argument quoted as the C runtime's command-line parser reads
    /// it back: backslashes doubled only before a quote.
    fn push_arg(cmd: &mut Wide, arg: &[u8]) {
        let plain = !arg.is_empty() && !arg.iter().any(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | b'"'));
        if plain {
            cmd.push_utf8(arg);
            return;
        }
        cmd.push_unit(u16::from(b'"'));
        let mut slashes = 0usize;
        let mut start = 0usize;
        for (k, &b) in arg.iter().enumerate() {
            if b == b'\\' {
                slashes += 1;
                continue;
            }
            if b == b'"' {
                cmd.push_utf8(&arg[start..k]);
                for _ in 0..=slashes {
                    cmd.push_unit(u16::from(b'\\'));
                }
                start = k;
            }
            slashes = 0;
        }
        cmd.push_utf8(&arg[start..]);
        for _ in 0..slashes {
            cmd.push_unit(u16::from(b'\\'));
        }
        cmd.push_unit(u16::from(b'"'));
    }

    /// What a pipe thread does: drain a handle into a buffer, or write the
    /// input to one and close it.
    struct Pump {
        handle: Handle,
        buf: Buf,
        input: *const u8,
        input_len: usize,
    }

    extern "system" fn drain(arg: *mut c_void) -> u32 {
        // SAFETY: the pump outlives the thread, which is waited for.
        let p = unsafe { &mut *arg.cast::<Pump>() };
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            // SAFETY: `chunk` is writable for its length.
            let ok =
                unsafe { ReadFile(p.handle, chunk.as_mut_ptr(), chunk.len() as u32, &mut n, core::ptr::null_mut()) };
            if ok == 0 || n == 0 {
                return 0;
            }
            p.buf.push(&chunk[..n as usize]);
        }
    }

    extern "system" fn feed(arg: *mut c_void) -> u32 {
        // SAFETY: the pump outlives the thread, which is waited for.
        let p = unsafe { &mut *arg.cast::<Pump>() };
        let mut at = 0usize;
        while at < p.input_len {
            let mut n = 0u32;
            let len = (p.input_len - at).min(1 << 20) as u32;
            // SAFETY: the input is readable for its length.
            let ok = unsafe { WriteFile(p.handle, p.input.add(at), len, &mut n, core::ptr::null_mut()) };
            if ok == 0 {
                break;
            }
            at += n as usize;
        }
        // SAFETY: the write end is the thread's to close.
        unsafe { CloseHandle(p.handle) };
        0
    }

    pub fn run(job: &mut Job, request: &Request<'_>, input: &[u8]) {
        // The command line: the program, then the arguments.
        let mut cmd = Wide::new();
        push_arg(&mut cmd, request.program);
        for a in request.args.iter() {
            cmd.push_unit(u16::from(b' '));
            push_arg(&mut cmd, a);
        }
        cmd.push_unit(0);
        let mut dir = Wide::new();
        if !request.dir.is_empty() {
            dir.push_utf8(request.dir);
            dir.push_unit(0);
        }
        // The environment block: `NAME=VALUE` entries, each ended by a
        // zero, and a zero after the last.
        let mut env = Wide::new();
        let changed = request.clear_env || request.env.count > 0;
        if changed {
            if !request.clear_env {
                // SAFETY: a block of zero-ended entries, ended by a zero.
                unsafe {
                    let block = GetEnvironmentStringsW();
                    let mut at = 0usize;
                    while !block.is_null() && *block.add(at) != 0 {
                        let start = at;
                        while *block.add(at) != 0 {
                            at += 1;
                        }
                        let entry = core::slice::from_raw_parts(block.add(start), at - start);
                        // Names compare without case, as Windows does; a
                        // name may start with `=` (`=C:`, the drive's
                        // directory).
                        let eq =
                            entry.iter().skip(1).position(|u| *u == u16::from(b'=')).map_or(entry.len(), |p| p + 1);
                        let name = &entry[..eq];
                        let replaced = request.env.iter().any(|c| {
                            let n = name_of(c);
                            n.len() == name.len()
                                && n.iter().zip(name).all(|(a, b)| *b < 128 && a.eq_ignore_ascii_case(&(*b as u8)))
                        });
                        if !replaced {
                            for u in entry {
                                env.push_unit(*u);
                            }
                            env.push_unit(0);
                        }
                        at += 1;
                    }
                    if !block.is_null() {
                        FreeEnvironmentStringsW(block);
                    }
                }
            }
            for (k, c) in request.env.iter().enumerate() {
                let later = request.env.iter().skip(k + 1).any(|d| name_of(d).eq_ignore_ascii_case(name_of(c)));
                if c.contains(&b'=') && !later {
                    env.push_utf8(c);
                    env.push_unit(0);
                }
            }
            if env.len == 0 {
                env.push_unit(0);
            }
            env.push_unit(0);
        }
        let attrs = SecurityAttributes {
            length: core::mem::size_of::<SecurityAttributes>() as u32,
            descriptor: core::ptr::null_mut(),
            inherit: 1,
        };
        let mut h = [core::ptr::null_mut::<c_void>(); 6];
        // Every inheritable handle goes to every program started while it
        // is open: the child's ends exist only inside this lock, so a
        // program another thread starts cannot hold them and keep a pipe
        // from ending.
        let _held = SpawnLock::take();
        // SAFETY: the handles are written by the calls.
        unsafe {
            for k in 0..3 {
                if CreatePipe(&mut h[2 * k], &mut h[2 * k + 1], &attrs, 0) == 0 {
                    let e = GetLastError();
                    for x in h.iter().filter(|x| !x.is_null()) {
                        CloseHandle(*x);
                    }
                    job.status = failed(e);
                    return;
                }
            }
            // This side's ends stay out of the child.
            SetHandleInformation(h[1], HANDLE_FLAG_INHERIT, 0);
            SetHandleInformation(h[2], HANDLE_FLAG_INHERIT, 0);
            SetHandleInformation(h[4], HANDLE_FLAG_INHERIT, 0);
            let me = GetCurrentProcess();
            for (k, which, to) in [(3usize, STD_OUTPUT_HANDLE, request.out), (5, STD_ERROR_HANDLE, request.err)] {
                match to {
                    To::Collect => {}
                    To::Inherit => {
                        // The program writes where this one does: an
                        // inheritable copy of the standard handle replaces
                        // the pipe's write end, which closes so the read
                        // ends at once.
                        let std = GetStdHandle(which);
                        let mut copy: Handle = core::ptr::null_mut();
                        if !std.is_null() && DuplicateHandle(me, std, me, &mut copy, 0, 1, DUPLICATE_SAME_ACCESS) != 0
                        {
                            CloseHandle(h[k]);
                            h[k] = copy;
                        }
                    }
                    To::File(path) => {
                        // The file, made or emptied, which others may
                        // read while the program writes it.
                        let mut name = Wide::new();
                        name.push_utf8(path);
                        name.push_unit(0);
                        let file = CreateFileW(
                            name.p,
                            GENERIC_WRITE,
                            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                            &attrs,
                            CREATE_ALWAYS,
                            FILE_ATTRIBUTE_NORMAL,
                            core::ptr::null_mut(),
                        );
                        if file as isize == -1 {
                            let e = GetLastError();
                            for x in h.iter().filter(|x| !x.is_null()) {
                                CloseHandle(*x);
                            }
                            job.status = failed(e);
                            return;
                        }
                        CloseHandle(h[k]);
                        h[k] = file;
                    }
                }
            }
        }
        let startup = StartupInfo {
            cb: core::mem::size_of::<StartupInfo>() as u32,
            reserved: core::ptr::null_mut(),
            desktop: core::ptr::null_mut(),
            title: core::ptr::null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_chars: 0,
            y_chars: 0,
            fill: 0,
            flags: STARTF_USESTDHANDLES,
            show: 0,
            reserved2: 0,
            reserved3: core::ptr::null_mut(),
            stdin: h[0],
            stdout: h[3],
            stderr: h[5],
        };
        let mut info = ProcessInformation {
            process: core::ptr::null_mut(),
            thread: core::ptr::null_mut(),
            process_id: 0,
            thread_id: 0,
        };
        // SAFETY: the strings are zero-ended and live through the call.
        let ok = unsafe {
            CreateProcessW(
                core::ptr::null(),
                cmd.p,
                core::ptr::null(),
                core::ptr::null(),
                1,
                CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                if changed { env.p.cast() } else { core::ptr::null() },
                if dir.len > 0 { dir.p } else { core::ptr::null() },
                &startup,
                &mut info,
            )
        };
        let error = if ok == 0 { unsafe { GetLastError() } } else { 0 };
        // SAFETY: the child's ends, now its own.
        unsafe {
            CloseHandle(h[0]);
            CloseHandle(h[3]);
            CloseHandle(h[5]);
        }
        drop(_held);
        if ok == 0 {
            // SAFETY: this side's ends.
            unsafe {
                CloseHandle(h[1]);
                CloseHandle(h[2]);
                CloseHandle(h[4]);
            }
            job.status = failed(error);
            return;
        }
        let mut pumps = [
            Pump { handle: h[1], buf: Buf::new(), input: input.as_ptr(), input_len: input.len() },
            Pump { handle: h[2], buf: Buf::new(), input: core::ptr::null(), input_len: 0 },
            Pump { handle: h[4], buf: Buf::new(), input: core::ptr::null(), input_len: 0 },
        ];
        let mut threads = [core::ptr::null_mut::<c_void>(); 3];
        // SAFETY: each pump outlives its thread, which is waited for below.
        unsafe {
            threads[0] = CreateThread(core::ptr::null(), 0, feed, (&raw mut pumps[0]).cast(), 0, core::ptr::null_mut());
            if threads[0].is_null() {
                CloseHandle(h[1]);
            }
            for k in 1..3 {
                threads[k] =
                    CreateThread(core::ptr::null(), 0, drain, (&raw mut pumps[k]).cast(), 0, core::ptr::null_mut());
            }
        }
        let deadline = (request.deadline_ms >= 0).then(|| sys::now() + request.deadline_ms as u64 * 1_000_000);
        let mut timed_out = false;
        // SAFETY: the process handle is ours.
        unsafe {
            let wait = match left_ms(deadline) {
                -1 => INFINITE,
                ms => ms as u32,
            };
            if WaitForSingleObject(info.process, wait) == WAIT_TIMEOUT {
                TerminateProcess(info.process, 1);
                timed_out = true;
                WaitForSingleObject(info.process, INFINITE);
            }
            if timed_out {
                // Output still comes until whatever else holds the pipes
                // lets go, up to the grace; then the reads are cancelled.
                let until = sys::now() + GRACE_NS;
                for t in threads.iter().filter(|t| !t.is_null()) {
                    while WaitForSingleObject(*t, left_ms(Some(until)).max(10) as u32) == WAIT_TIMEOUT {
                        CancelSynchronousIo(*t);
                    }
                }
            } else {
                for t in threads.iter().filter(|t| !t.is_null()) {
                    WaitForSingleObject(*t, INFINITE);
                }
            }
        }
        let mut code = 0u32;
        // SAFETY: the process and the threads have ended; the handles are
        // ours.
        unsafe {
            GetExitCodeProcess(info.process, &mut code);
            CloseHandle(info.process);
            CloseHandle(info.thread);
            for t in threads.iter().filter(|t| !t.is_null()) {
                CloseHandle(*t);
            }
            CloseHandle(h[2]);
            CloseHandle(h[4]);
        }
        // An exit code is unsigned on Windows: 0xC0000005 stays positive.
        finish(job, i64::from(code), timed_out, &pumps[1].buf, &pumps[2].buf);
    }
}
