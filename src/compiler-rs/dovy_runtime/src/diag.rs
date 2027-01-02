// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The diagnostics of a running program (chapter 20.6): `SIGQUIT` prints
//! the stack of every fiber, and `dovy monitor` and `dovy profile` attach
//! to a program that was started with no flag for it.
//!
//! A program pays for this only once it is asked. At start it takes over
//! `SIGQUIT` and `SIGURG` (unless something else has), two system calls. A
//! tool that attaches makes the file `PID.attach` in `/tmp/dovy-UID`, a
//! directory only its user may enter, and sends `SIGURG`, which a program
//! that does not expect it ignores; the program then listens on the socket
//! `PID.sock` beside it, from a thread of its own. A signal handler cannot
//! start a thread, so one starts when a carrier first has nothing to run,
//! or at the next poll of compiled code after the signal.
//!
//! On Windows no signal reaches a program. There it listens from its first
//! tenth of a second on, on a socket in `%LOCALAPPDATA%\dovy\run`, which
//! Windows lets only its user enter, and a tool connects to that.
//!
//! A program that `dovy profile KIND -- PROGRAM` starts finds
//! `DOVY_PROFILED` in its environment: it listens at once, runs `fun main`
//! only when the tool says `go`, and when it ends it stays until the tool
//! has read the recording and leaves. So a recording holds the program from
//! its first instruction to its last, however short it runs.
//!
//! A request is a line; the answer is a line with its length in bytes,
//! then the bytes. An unknown request is answered with `?`.
//!
//! The thread takes no lock that Dovy code holds for longer than a few
//! instructions, and never `malloc`s while it holds one of those.

/// Text gathered before it is written.
pub(crate) struct Text {
    ptr: *mut u8,
    len: usize,
    cap: usize,
    /// Where the text goes each time `cap` bytes are full, instead of more
    /// memory; -1 for none.
    fd: i32,
}

impl Text {
    pub(crate) const fn new() -> Text {
        Text { ptr: core::ptr::null_mut(), len: 0, cap: 0, fd: -1 }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) {
        if self.fd >= 0 {
            for part in bytes.chunks(self.cap) {
                if self.len + part.len() > self.cap {
                    self.flush();
                }
                // SAFETY: there is room for `part` after `len`.
                unsafe { core::ptr::copy_nonoverlapping(part.as_ptr(), self.ptr.add(self.len), part.len()) };
                self.len += part.len();
            }
            return;
        }
        if self.len + bytes.len() > self.cap {
            let cap = (self.len + bytes.len()).max(self.cap * 2).max(1024);
            // SAFETY: `ptr` is null or came from here.
            let p =
                unsafe { if self.ptr.is_null() { crate::sys::alloc(cap) } else { crate::sys::realloc(self.ptr, cap) } };
            if p.is_null() {
                return;
            }
            (self.ptr, self.cap) = (p, cap);
        }
        // SAFETY: there is room for `bytes` after `len`.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ptr.add(self.len), bytes.len()) };
        self.len += bytes.len();
    }

    /// Text that goes to the file `fd` through the `cap` bytes at `ptr`.
    ///
    /// # Safety
    /// `ptr` is writable for `cap` bytes as long as the text lives, and
    /// `fd` is open.
    #[cfg(any(unix, windows))]
    unsafe fn to_file(ptr: *mut u8, cap: usize, fd: i32) -> Text {
        Text { ptr, len: 0, cap, fd }
    }

    /// Write what is gathered to the file.
    fn flush(&mut self) {
        #[cfg(unix)]
        {
            unsafe extern "C" {
                fn write(fd: core::ffi::c_int, buf: *const core::ffi::c_void, n: usize) -> isize;
            }
            // SAFETY: `len` bytes at `ptr` were written.
            unsafe { write(self.fd, self.ptr.cast(), self.len) };
        }
        #[cfg(windows)]
        // SAFETY: as above.
        crate::port::write_file(self.fd, unsafe { core::slice::from_raw_parts(self.ptr, self.len) });
        self.len = 0;
    }

    pub(crate) fn int(&mut self, v: u64) {
        let mut digits = [0u8; 20];
        let mut i = digits.len();
        let mut v = v;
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

    pub(crate) fn bytes(&self) -> &[u8] {
        if self.ptr.is_null() {
            return b"";
        }
        // SAFETY: `len` bytes were written.
        unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        if self.fd >= 0 {
            self.flush();
        } else if !self.ptr.is_null() {
            // SAFETY: from `sys::alloc`, and no longer used.
            unsafe { crate::sys::dealloc(self.ptr) };
        }
    }
}

pub(crate) use crate::walk::DEPTH;

/// [`crate::walk::walk`] in this program's code.
///
/// # Safety
/// The words from `sp` to `high` can be read.
pub(crate) unsafe fn walk(sp: usize, fp: usize, high: usize, out: &mut [usize; DEPTH], from: usize) -> usize {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::walk::walk(crate::trace::code(), sp, fp, high, out, from) }
}

#[cfg(not(any(
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
    all(target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")),
    windows,
)))]
mod os {
    pub fn init() {}
    pub fn use_monitor() {}
    #[inline]
    pub fn wanted() -> bool {
        false
    }
    pub fn start() {}
    pub fn ended() {}
    pub fn held() -> bool {
        false
    }
    pub fn symbol(_: usize) -> &'static [u8] {
        b""
    }
    pub fn word_at(_: usize) -> Option<usize> {
        None
    }
    pub fn file(_: &[u8], _: fn(&mut super::Text)) {}
    pub fn own(_: &[u8], out: &mut super::Text) {
        out.push(b"!this system has no profiler\n");
    }
    pub fn with_copy(_: &crate::heap::Roots, out: &mut super::Text) {
        out.push(b"!this system has no profiler\n");
    }
}

#[cfg(any(
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
    all(target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")),
    windows,
))]
mod os {
    use super::Text;
    #[cfg(unix)]
    use crate::sys::{again, handle_free};
    use crate::{fiber, sys};
    #[cfg(unix)]
    use core::ffi::c_char;
    use core::ffi::{c_int, c_void};
    use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

    const SIGQUIT: c_int = 3;
    #[cfg(target_os = "linux")]
    const SIGURG: c_int = 23;
    #[cfg(target_os = "macos")]
    const SIGURG: c_int = 16;
    /// None of the two comes on Windows, where the program listens from its
    /// start and is not told that a tool attaches.
    #[cfg(windows)]
    const SIGURG: c_int = 0;

    #[cfg(windows)]
    use crate::port::*;
    #[cfg(windows)]
    pub use crate::port::{leaving, symbol, with_copy, word_at};
    #[cfg(unix)]
    unsafe extern "C" {
        fn getpid() -> c_int;
        fn getuid() -> u32;
        fn mkdir(path: *const c_char, mode: u32) -> c_int;
        fn unlink(path: *const c_char) -> c_int;
        fn chmod(path: *const c_char, mode: u32) -> c_int;
        fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
        fn bind(fd: c_int, addr: *const c_void, len: u32) -> c_int;
        fn listen(fd: c_int, backlog: c_int) -> c_int;
        fn accept(fd: c_int, addr: *mut c_void, len: *mut u32) -> c_int;
        fn pipe(fds: *mut c_int) -> c_int;
        fn pthread_create(
            t: *mut usize,
            attr: *const c_void,
            f: extern "C" fn(*mut c_void) -> *mut c_void,
            arg: *mut c_void,
        ) -> c_int;
        fn pthread_detach(t: usize) -> c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
        fn close(fd: c_int) -> c_int;
        fn poll(fds: *mut PollFd, n: usize, timeout: c_int) -> c_int;
        fn atexit(f: extern "C" fn()) -> c_int;
        fn unsetenv(name: *const c_char) -> c_int;
    }

    #[cfg(unix)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    #[cfg(unix)]
    const POLLIN: i16 = 1;

    /// What marks an executable as a Dovy program, for the tools that list
    /// the running ones: a section named among the first bytes of the file
    /// (Mach-O), or a note a program header points at (ELF).
    #[cfg(unix)]
    #[used]
    #[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__dovy"))]
    #[cfg_attr(target_os = "linux", unsafe(link_section = ".note.dovy"))]
    static MARK: [u32; 5] = [5, 4, 1, u32::from_ne_bytes(*b"Dovy"), 0x0000_0000];

    /// `SIGQUIT` came, `SIGURG` came, and nothing has answered it yet.
    static QUIT: AtomicBool = AtomicBool::new(false);
    static ATTACH: AtomicBool = AtomicBool::new(false);
    /// 0 with no thread, 1 as it starts, 2 while it runs, 3 when it cannot.
    static STATE: AtomicU32 = AtomicU32::new(0);
    /// One of the signals is the runtime's.
    static TAKEN: AtomicBool = AtomicBool::new(false);
    /// `dovy test` started the process: it ends once its stacks are written.
    static ENDS: AtomicBool = AtomicBool::new(false);
    static WAKE: [AtomicI32; 2] = [AtomicI32::new(-1), AtomicI32::new(-1)];

    /// Set by `dovy test`, which ends a process whose test does not stop.
    const ENDS_NAME: &[u8] = b"DOVY_QUIT_ENDS\0";
    /// The exit status of a process that ended so: 128 and the signal.
    const ENDED: i32 = 131;

    unsafe extern "C" fn on_signal(sig: c_int, _: *const u8, _: *const u8) {
        let asked = if sig == SIGQUIT { &QUIT } else { &ATTACH };
        asked.store(true, Ordering::SeqCst);
        if STATE.load(Ordering::SeqCst) == 2 {
            wake();
        } else {
            // Compiled code polls this flag; the poll starts the thread.
            fiber::dovy_rt_preempt.store(1, Ordering::SeqCst);
        }
    }

    fn asked() -> bool {
        QUIT.load(Ordering::SeqCst) || ATTACH.load(Ordering::SeqCst)
    }

    /// Wake the thread; safe in a signal handler.
    fn wake() {
        let fd = WAKE[1].load(Ordering::SeqCst);
        let byte = 1u8;
        // SAFETY: `write` to a pipe that does not wait; the interrupted
        // code finds its `errno` as it left it.
        unsafe {
            #[cfg(unix)]
            let saved = *sys::errno_location();
            write(fd, (&raw const byte).cast(), 1);
            #[cfg(unix)]
            {
                *sys::errno_location() = saved;
            }
        }
    }

    /// Set by a tool that starts the program and records all of it.
    const PROFILED_NAME: &[u8] = b"DOVY_PROFILED\0";
    /// Where a program that a tool started is: [`FREE`] when none did,
    /// [`READY`] until the tool says `go`, then [`RUNS`]; [`OVER`] once it
    /// has ended, and [`FREE`] again when the tool has left.
    static HELD: AtomicU32 = AtomicU32::new(FREE);
    const FREE: u32 = 0;
    const READY: u32 = 1;
    const RUNS: u32 = 2;
    const OVER: u32 = 3;
    /// Before the program knows whether it can answer.
    const ASKED_FOR: u32 = 4;
    /// The signal that ended it, 0 for none.
    static ENDED_BY: AtomicI32 = AtomicI32::new(0);
    /// The pipe the thread tells `main` through that `HELD` changed.
    static GATE: [AtomicI32; 2] = [AtomicI32::new(-1), AtomicI32::new(-1)];
    /// How long the program waits for the tool to say `go`, in nanoseconds.
    const GO_WITHIN: u64 = 10_000_000_000;

    /// Make a pipe that the programs this one starts do not get.
    fn new_pipe(to: &[AtomicI32; 2]) -> bool {
        let mut fds: [c_int; 2] = [-1, -1];
        // SAFETY: `fds` holds two descriptors; F_SETFD with FD_CLOEXEC, and
        // F_SETFL so that a handler never waits to write.
        unsafe {
            if pipe(fds.as_mut_ptr()) != 0 {
                return false;
            }
            for (fd, to) in fds.iter().zip(to) {
                fcntl(*fd, 2, 1 as c_int);
                fcntl(*fd, 4, NONBLOCK);
                to.store(*fd, Ordering::SeqCst);
            }
        }
        true
    }

    /// Wait until the thread says that `HELD` changed, a tenth of a second
    /// at most: the caller looks at it again.
    fn at_gate() {
        let mut gate = PollFd { fd: GATE[0].load(Ordering::SeqCst), events: POLLIN, revents: 0 };
        let mut byte = 0u8;
        // SAFETY: one descriptor, and a byte that is writable.
        unsafe {
            poll(&mut gate, 1, 100);
            read(gate.fd, (&raw mut byte).cast(), 1);
        }
    }

    /// Change `HELD` and tell `main`, which may wait for it.
    fn let_go(to: u32) {
        HELD.store(to, Ordering::SeqCst);
        let byte = 1u8;
        // SAFETY: `write` to a pipe that does not wait.
        unsafe { write(GATE[1].load(Ordering::SeqCst), (&raw const byte).cast(), 1) };
    }

    /// Listen, and wait for the tool that started the program.
    #[cold]
    fn hold() {
        // Looked for here, where it may take its time: a handler walks stacks.
        crate::trace::code();
        if !new_pipe(&GATE) {
            HELD.store(FREE, Ordering::SeqCst);
            return;
        }
        HELD.store(READY, Ordering::SeqCst);
        start_thread();
        settled();
        if STATE.load(Ordering::SeqCst) != 2 {
            HELD.store(FREE, Ordering::SeqCst);
            return;
        }
        // The signals that end a program end it after its recording is read,
        // unless the program listens for them itself.
        handle_free(SIGINT, on_end);
        handle_free(SIGTERM, on_end);
        handle_free(SIGHUP, on_end);
        // SAFETY: a function that lives as long as the program.
        unsafe { atexit(at_exit) };
        let until = sys::now() + GO_WITHIN;
        while HELD.load(Ordering::SeqCst) == READY {
            if sys::now() > until {
                let _ = HELD.compare_exchange(READY, FREE, Ordering::SeqCst, Ordering::SeqCst);
            }
            at_gate();
        }
        // What the tool asked for counts from the first instruction.
        fiber::dovy_rt_preempt_poll();
    }

    const SIGHUP: c_int = 1;
    const SIGINT: c_int = 2;
    const SIGTERM: c_int = 15;

    /// `SIGINT`, `SIGTERM` or `SIGHUP` came; a second one ends the program at once.
    unsafe extern "C" fn on_end(sig: c_int, _: *const u8, _: *const u8) {
        if HELD.load(Ordering::SeqCst) == RUNS && ENDED_BY.swap(sig, Ordering::SeqCst) == 0 {
            if HELD.compare_exchange(RUNS, OVER, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                wake();
            }
        } else {
            again(sig);
        }
    }

    extern "C" fn at_exit() {
        ended();
    }

    /// Whether the program waits for its tool: there is nothing to record.
    pub fn held() -> bool {
        matches!(HELD.load(Ordering::SeqCst), READY | OVER)
    }

    /// The program has ended, and what it holds is not released yet: a tool
    /// that started it reads its recording now. Without one, nothing.
    pub fn ended() {
        if HELD.load(Ordering::SeqCst) == FREE {
            return;
        }
        if HELD.compare_exchange(RUNS, OVER, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            wake();
        }
        while HELD.load(Ordering::SeqCst) == OVER {
            at_gate();
        }
    }

    /// The tool that started the program has left.
    fn released() {
        let sig = ENDED_BY.load(Ordering::SeqCst);
        if sig != 0 {
            // What waits in `ended` goes on waiting: the signal ends it.
            remove_socket();
            again(sig);
        }
        let_go(FREE);
    }

    /// Take over both signals, unless something else has or
    /// `DOVY_DIAGNOSTICS` is `off`.
    pub fn init() {
        #[cfg(unix)]
        core::hint::black_box(&MARK);
        // For this process alone: not for the programs that it starts.
        if sys::env_value(ENDS_NAME).is_some() {
            ENDS.store(true, Ordering::Relaxed);
            // SAFETY: a C string; no other thread runs yet.
            unsafe { unsetenv(ENDS_NAME.as_ptr().cast()) };
        }
        if sys::env_value(PROFILED_NAME).is_some() {
            // SAFETY: as above.
            unsafe { unsetenv(PROFILED_NAME.as_ptr().cast()) };
            HELD.store(ASKED_FOR, Ordering::SeqCst);
        }
        let begin = BEGIN.load(Ordering::Relaxed);
        if !begin.is_null() {
            // SAFETY: only `use_monitor` stores here, a `fn()`.
            let begin: fn() = unsafe { core::mem::transmute(begin) };
            begin();
        }
        // Without what answers a tool there is none to wait for.
        if HELD.load(Ordering::SeqCst) == ASKED_FOR {
            HELD.store(FREE, Ordering::SeqCst);
        }
    }

    /// What answers `dovy monitor` and `dovy profile`, and the flight
    /// recorder, are part of a program that enters the runtime through
    /// `dovy_rt_main`: one built with `[profile] monitor = false` does
    /// not, and their code is left out of it (chapter 20.6).
    ///
    /// Both have a name outside the runtime, so that nothing built with it
    /// takes what they hold for known: the code they name would then stay
    /// in every program.
    #[unsafe(export_name = "dovy_rt_monitor_begin")]
    static BEGIN: core::sync::atomic::AtomicPtr<()> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());
    #[unsafe(export_name = "dovy_rt_monitor_thread")]
    static THREAD: core::sync::atomic::AtomicPtr<()> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

    pub fn use_monitor() {
        BEGIN.store(begin as fn() as *mut (), Ordering::Relaxed);
        THREAD.store(start_thread as fn() as *mut (), Ordering::Relaxed);
    }

    fn begin() {
        let asked = sys::env_value(b"DOVY_DIAGNOSTICS\0");
        if asked != Some(b"off") {
            let quit = cfg!(windows) || handle_free(SIGQUIT, on_signal);
            let attach = cfg!(windows) || handle_free(SIGURG, on_signal);
            TAKEN.store(quit || attach, Ordering::Relaxed);
            if quit || attach {
                crate::flight::init();
                if HELD.load(Ordering::SeqCst) == ASKED_FOR {
                    hold();
                } else if cfg!(windows) || asked == Some(b"start") {
                    // `dovy dap` starts its programs so: one that only
                    // computes may never poll, and would not answer.
                    start_thread();
                    if asked == Some(b"start") {
                        begun();
                    }
                }
            }
        }
    }

    /// Whether the signal came before the thread that answers it exists.
    #[inline]
    pub fn wanted() -> bool {
        STATE.load(Ordering::Relaxed) == 0 && asked()
    }

    /// Start the thread, once; nothing when no signal was taken over.
    #[inline]
    pub fn start() {
        if STATE.load(Ordering::Relaxed) == 0 && TAKEN.load(Ordering::Relaxed) {
            // `TAKEN` is set only by a program that has the thread's code.
            let thread = THREAD.load(Ordering::Relaxed);
            if !thread.is_null() {
                // SAFETY: only `use_monitor` stores here, a `fn()`.
                let thread: fn() = unsafe { core::mem::transmute(thread) };
                thread();
            }
        }
    }

    #[cold]
    fn start_thread() {
        if STATE.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
        #[cfg(unix)]
        if !new_pipe(&WAKE) {
            STATE.store(3, Ordering::SeqCst);
            return;
        }
        // Not `sys::thread_spawn`: this thread touches no object of the
        // program, whose counts may stay as they are for one thread.
        let mut t = 0;
        // SAFETY: `t` is writable; the thread needs no argument.
        let started = unsafe { pthread_create(&mut t, core::ptr::null(), serve, core::ptr::null_mut()) == 0 };
        if !started {
            STATE.store(3, Ordering::SeqCst);
        } else if cfg!(unix) {
            // SAFETY: the thread just started, which nothing joins.
            unsafe { pthread_detach(t) };
            STATE.store(2, Ordering::SeqCst);
            // The signal may have come before the state said to write.
            if asked() {
                wake();
            }
        }
    }

    /// The thread was asked for: wait until it answers, or cannot.
    fn settled() {
        HURRY.store(true, Ordering::SeqCst);
        while STATE.load(Ordering::SeqCst) == 1 {
            sys::pause(1_000_000);
        }
    }

    /// Somebody waits for the thread: it starts to listen at once.
    static HURRY: AtomicBool = AtomicBool::new(false);

    /// The thread has begun to answer.
    static SERVES: AtomicBool = AtomicBool::new(false);

    /// Wait for the thread to answer, a tenth of a second at most: lldb
    /// counts a breakpoint twice that is hit while a thread begins, and the
    /// step after it goes nowhere.
    #[cold]
    fn begun() {
        HURRY.store(true, Ordering::SeqCst);
        for _ in 0..1_000 {
            if SERVES.load(Ordering::SeqCst) || STATE.load(Ordering::SeqCst) == 3 {
                break;
            }
            sys::pause(100_000);
        }
    }

    /// What it takes to listen on Windows is loaded by the thread, for a
    /// program that runs longer than most commands do.
    #[cfg(windows)]
    fn settle() -> bool {
        for _ in 0..20 {
            if HURRY.load(Ordering::SeqCst) {
                break;
            }
            sys::pause(5_000_000);
        }
        let ok = new_pipe(&WAKE);
        STATE.store(if ok { 2 } else { 3 }, Ordering::SeqCst);
        ok
    }

    #[cfg(target_os = "linux")]
    const NONBLOCK: c_int = 0o4000;
    #[cfg(target_os = "macos")]
    const NONBLOCK: c_int = 4;

    /// `/tmp/dovy-UID/PID`, on Windows `%LOCALAPPDATA%\dovy\run\PID`,
    /// followed by `end` and a zero byte.
    fn path(end: &[u8]) -> Text {
        let mut t = Text::new();
        path_to(&mut t, end);
        t
    }

    fn path_to(t: &mut Text, end: &[u8]) {
        #[cfg(unix)]
        {
            t.push(b"/tmp/dovy-");
            // SAFETY: always safe to call.
            t.int(u64::from(unsafe { getuid() }));
        }
        #[cfg(windows)]
        t.push(folder());
        if !end.is_empty() {
            t.push(if cfg!(windows) { b"\\" } else { b"/" });
            // SAFETY: always safe to call.
            t.int(unsafe { getpid() } as u64);
            t.push(end);
        }
        t.push(b"\0");
    }

    /// Write what `write` gives to `/tmp/dovy-UID/PID` followed by `end`,
    /// and tell the standard error where it is. Safe in a signal handler:
    /// names are built on the stack.
    pub fn file(end: &[u8], write: fn(&mut Text)) {
        #[cfg(unix)]
        unsafe extern "C" {
            fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        }
        /// Room for the name of a file.
        const LONGEST: usize = if cfg!(windows) { 512 } else { 64 };
        #[cfg(windows)]
        const FLAGS: c_int = 0;
        #[cfg(target_os = "linux")]
        const FLAGS: c_int = 0o1 | 0o100 | 0o1000 | 0o2_000_000;
        // O_WRONLY, O_CREAT, O_TRUNC and O_CLOEXEC.
        #[cfg(target_os = "macos")]
        const FLAGS: c_int = 0x1 | 0x200 | 0x400 | 0x100_0000;
        static mut ROOM: [u8; 4096] = [0; 4096];
        let mut names = [[0u8; LONGEST]; 2];
        for (name, end) in names.iter_mut().zip([&b""[..], end]) {
            // SAFETY: the text only gathers, in fewer bytes than it has.
            let mut t = core::mem::ManuallyDrop::new(unsafe { Text::to_file(name.as_mut_ptr(), LONGEST, 0) });
            path_to(&mut t, end);
        }
        // SAFETY: C strings; `chmod` succeeds only on a directory of this
        // user's. The program ends: nothing else uses `ROOM`.
        unsafe {
            mkdir(names[0].as_ptr().cast(), 0o700);
            if chmod(names[0].as_ptr().cast(), 0o700) != 0 {
                return;
            }
            let fd = open(names[1].as_ptr().cast(), FLAGS, 0o600 as c_int);
            if fd < 0 {
                return;
            }
            write(&mut Text::to_file((&raw mut ROOM).cast(), 4096, fd));
            #[cfg(unix)]
            close(fd);
            #[cfg(windows)]
            close_file(fd);
        }
        let len = names[1].iter().position(|b| *b == 0).unwrap_or(0);
        sys::write_stderr(b"flight recording: ");
        sys::write_stderr(&names[1][..len]);
        sys::write_stderr(b" (`dovy profile show` reads it)\n");
    }

    extern "C" fn remove_socket() {
        // SAFETY: a C string.
        unsafe { unlink(path(b".sock").bytes().as_ptr().cast()) };
    }

    /// Listen on the program's socket: its descriptor, or -1. The
    /// directory must be this user's alone: another user could otherwise
    /// have made it first and wait there.
    fn open_socket() -> c_int {
        let (dir, sock) = (path(b""), path(b".sock"));
        // `sockaddr_un`: a length byte and the family on macOS, the family
        // in two bytes elsewhere, then the path.
        let mut addr = [0u8; if cfg!(windows) { 110 } else { 106 }];
        if cfg!(target_os = "macos") {
            (addr[0], addr[1]) = (106, 1);
        } else {
            addr[0] = 1;
        }
        let name = sock.bytes();
        if name.len() > addr.len() - 2 {
            return -1;
        }
        addr[2..2 + name.len()].copy_from_slice(name);
        // SAFETY: C strings, and an address of the length given.
        unsafe {
            mkdir(dir.bytes().as_ptr().cast(), 0o700);
            // `chmod` succeeds only on a directory of this user's.
            if chmod(dir.bytes().as_ptr().cast(), 0o700) != 0 {
                return -1;
            }
            unlink(name.as_ptr().cast());
            let fd = socket(1, 1, 0);
            if fd < 0 {
                return -1;
            }
            fcntl(fd, 2, 1 as c_int);
            if bind(fd, addr.as_ptr().cast(), addr.len() as u32) != 0 || listen(fd, 8) != 0 {
                close(fd);
                return -1;
            }
            chmod(name.as_ptr().cast(), 0o600);
            atexit(remove_socket);
            fd
        }
    }

    /// A request of the program to itself: 0 for none, 1 while one is being
    /// written down, 2 once it is, 3 when the answer is there.
    static OWN: AtomicU32 = AtomicU32::new(0);
    static mut OWN_ASKS: &[u8] = b"";
    static mut OWN_TEXT: *mut Text = core::ptr::null_mut();

    /// Have the thread answer `line` as it answers a tool. Waits for the
    /// answer: not called on a carrier.
    pub fn own(line: &[u8], out: &mut Text) {
        start();
        settled();
        if STATE.load(Ordering::SeqCst) != 2 {
            out.push(b"!the program runs with DOVY_DIAGNOSTICS=off or was built with `[profile] monitor = false`\n");
            return;
        }
        while OWN.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            sys::pause(100_000);
        }
        // SAFETY: the one that set `OWN` to 1 writes these, the thread reads
        // them between 2 and 3, and both live until this returns.
        unsafe {
            OWN_ASKS = core::mem::transmute::<&[u8], &'static [u8]>(line);
            OWN_TEXT = out;
        }
        OWN.store(2, Ordering::SeqCst);
        wake();
        while OWN.load(Ordering::SeqCst) != 3 {
            sys::pause(50_000);
        }
        OWN.store(0, Ordering::SeqCst);
    }

    /// Answer the program's own request, if there is one.
    fn answer_own() {
        if OWN.load(Ordering::SeqCst) == 2 {
            // SAFETY: as in `own`.
            unsafe { crate::sampler::own_request(OWN_ASKS, &mut *OWN_TEXT) };
            OWN.store(3, Ordering::SeqCst);
        }
    }

    /// Whether a tool left word that it attaches; the file is removed.
    fn attach_asked() -> bool {
        // SAFETY: a C string.
        unsafe { unlink(path(b".attach").bytes().as_ptr().cast()) == 0 }
    }

    /// The thread: answers the signal and the tools attached.
    extern "C" fn serve(_: *mut c_void) -> *mut c_void {
        const CLIENTS: usize = 8;
        #[cfg(windows)]
        if !settle() {
            return core::ptr::null_mut();
        }
        let mut fds = [PollFd { fd: -1, events: POLLIN, revents: 0 }; CLIENTS + 2];
        let mut lines = [const { Line { bytes: [0; 256], len: 0, holds: false } }; CLIENTS];
        fds[0].fd = WAKE[0].load(Ordering::SeqCst);
        if cfg!(windows) || HELD.load(Ordering::SeqCst) != FREE {
            fds[1].fd = open_socket();
        }
        SERVES.store(true, Ordering::SeqCst);
        loop {
            // SAFETY: `fds` holds the descriptors counted; one of -1 is
            // left out.
            unsafe { poll(fds.as_mut_ptr(), fds.len(), crate::sampler::wait_millis()) };
            if HELD.load(Ordering::SeqCst) == OVER {
                crate::sampler::stop();
            }
            crate::sampler::tick();
            if fds[0].revents != 0 {
                let mut bytes = [0u8; 64];
                // SAFETY: `bytes` is writable; the pipe does not wait.
                while unsafe { read(fds[0].fd, bytes.as_mut_ptr().cast(), bytes.len()) } > 0 {}
            }
            answer_own();
            if ATTACH.swap(false, Ordering::SeqCst) && attach_asked() && fds[1].fd < 0 {
                fds[1].fd = open_socket();
            }
            if QUIT.swap(false, Ordering::SeqCst) {
                let mut out = Text::new();
                out.push(b"\n");
                crate::sampler::stacks(&mut out);
                sys::write_stderr(out.bytes());
                if ENDS.load(Ordering::Relaxed) {
                    sys::exit_now(ENDED);
                }
            }
            if fds[1].fd >= 0 && fds[1].revents != 0 {
                // SAFETY: the listening socket; the address is not asked.
                let c = unsafe { accept(fds[1].fd, core::ptr::null_mut(), core::ptr::null_mut()) };
                match (0..CLIENTS).find(|i| fds[i + 2].fd < 0) {
                    Some(i) if c >= 0 => {
                        // SAFETY: a descriptor just accepted. It waits: a
                        // tool that stops reading is cut off by its end.
                        unsafe { fcntl(c, 2, 1 as c_int) };
                        no_sigpipe(c);
                        fds[i + 2] = PollFd { fd: c, events: POLLIN, revents: 0 };
                        (lines[i].len, lines[i].holds) = (0, false);
                    }
                    _ => {
                        if c >= 0 {
                            // SAFETY: as above.
                            unsafe { close(c) };
                        }
                    }
                }
            }
            for i in 0..CLIENTS {
                if fds[i + 2].fd >= 0 && fds[i + 2].revents != 0 && !lines[i].answer(fds[i + 2].fd) {
                    // SAFETY: a client's descriptor, used no more.
                    unsafe { close(fds[i + 2].fd) };
                    fds[i + 2].fd = -1;
                    fds[i + 2].revents = 0;
                    crate::sampler::left();
                    if lines[i].holds {
                        released();
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn no_sigpipe(fd: c_int) {
        unsafe extern "C" {
            fn setsockopt(fd: c_int, level: c_int, name: c_int, v: *const c_void, len: u32) -> c_int;
        }
        let on: c_int = 1;
        // SAFETY: SO_NOSIGPIPE of SOL_SOCKET takes an int.
        unsafe { setsockopt(fd, 0xffff, 0x1022, (&raw const on).cast(), 4) };
    }

    #[cfg(not(target_os = "macos"))]
    fn no_sigpipe(_: c_int) {}

    /// Whether the last call ended early because a signal came.
    #[cfg(unix)]
    fn interrupted() -> bool {
        // SAFETY: errno is thread-local and always readable.
        unsafe { *sys::errno_location() == 4 }
    }

    /// Write all of `bytes` to a tool; false when it left.
    fn send(fd: c_int, bytes: &[u8]) -> bool {
        let mut at = 0;
        while at < bytes.len() {
            #[cfg(target_os = "linux")]
            // SAFETY: `bytes` is readable; MSG_NOSIGNAL.
            let n = unsafe {
                unsafe extern "C" {
                    fn send(fd: c_int, buf: *const c_void, n: usize, flags: c_int) -> isize;
                }
                send(fd, bytes.as_ptr().add(at).cast(), bytes.len() - at, 0x4000)
            };
            #[cfg(not(target_os = "linux"))]
            // SAFETY: `bytes` is readable.
            let n = unsafe { write(fd, bytes.as_ptr().add(at).cast(), bytes.len() - at) };
            if n <= 0 {
                if n < 0 && interrupted() {
                    continue;
                }
                return false;
            }
            at += n as usize;
        }
        true
    }

    /// What a tool sent of its next request.
    struct Line {
        bytes: [u8; 256],
        len: usize,
        /// The tool started the program, which stays until it leaves.
        holds: bool,
    }

    impl Line {
        /// Read what came and answer each whole line; false when the tool
        /// left or sent a line too long.
        fn answer(&mut self, fd: c_int) -> bool {
            // SAFETY: the rest of `bytes` is writable.
            let n = unsafe { read(fd, self.bytes.as_mut_ptr().add(self.len).cast(), self.bytes.len() - self.len) };
            if n <= 0 {
                return n < 0 && interrupted();
            }
            self.len += n as usize;
            while let Some(end) = self.bytes[..self.len].iter().position(|b| *b == b'\n') {
                let mut out = Text::new();
                match &self.bytes[..end] {
                    b"go" => {
                        crate::sampler::restart();
                        self.holds = HELD.load(Ordering::SeqCst) == READY;
                        if self.holds {
                            let_go(RUNS);
                        }
                        out.push(if self.holds { b"ok\n" } else { b"!it runs already\n" });
                    }
                    b"state" => match (HELD.load(Ordering::SeqCst), ENDED_BY.load(Ordering::SeqCst)) {
                        (OVER, 0) => out.push(b"ended\n"),
                        (OVER, sig) => {
                            out.push(b"signal ");
                            out.int(sig as u64);
                            out.push(b"\n");
                        }
                        _ => out.push(b"runs\n"),
                    },
                    line => crate::sampler::tool_request(line, &mut out),
                }
                let mut head = Text::new();
                head.int(out.bytes().len() as u64);
                head.push(b"\n");
                if !send(fd, head.bytes()) || !send(fd, out.bytes()) {
                    return false;
                }
                self.bytes.copy_within(end + 1..self.len, 0);
                self.len -= end + 1;
            }
            self.len < self.bytes.len()
        }
    }

    #[cfg(unix)]
    pub use look::{symbol, with_copy, word_at};

    /// What the thread reads of the program, and finds in it.
    #[cfg(unix)]
    mod look {
        use super::*;

        /// The word at `a`, or none when the system cannot read that address:
        /// it refuses to write from there. Called by the diagnostics thread,
        /// which alone reads the pipe; bytes of a signal that came meanwhile
        /// are lost, and what they told of is still marked.
        pub fn word_at(a: usize) -> Option<usize> {
            let mut bytes = [0u8; 64];
            let from = WAKE[0].load(Ordering::SeqCst);
            // SAFETY: `bytes` is writable, the pipe waits for nothing, and
            // `write` checks the address it is given.
            unsafe {
                while read(from, bytes.as_mut_ptr().cast(), bytes.len()) > 0 {}
                if write(WAKE[1].load(Ordering::SeqCst), a as *const c_void, 8) != 8 {
                    return None;
                }
                let n = read(from, bytes.as_mut_ptr().cast(), 8);
                wake();
                (n == 8).then(|| usize::from_ne_bytes(bytes[..8].try_into().unwrap_or([0; 8])))
            }
        }

        /// This process's memory, in a copy of it that runs nothing else.
        struct Own {
            /// A pipe that no one else uses: the system refuses to write from
            /// an address where nothing is.
            pipe: [c_int; 2],
            /// The pages that were tried, by number: whether they can be read.
            tried: crate::heap::Table,
            /// The megabytes that are known to be there.
            known: crate::heap::Table,
        }

        impl Own {
            fn page(&mut self, page: usize) -> bool {
                if self.known.get(page >> 8, 0).is_some() {
                    return true;
                }
                if let Some(ok) = self.tried.get(page, 0) {
                    return ok == 1;
                }
                let mut byte = 0u8;
                // SAFETY: `write` checks the address it is given; `byte` is
                // writable, and the pipe holds one.
                let ok = unsafe {
                    write(self.pipe[1], (page << 12) as *const c_void, 1) == 1
                        && read(self.pipe[0], (&raw mut byte).cast(), 1) == 1
                };
                self.tried.put(page, 0, u32::from(ok));
                ok
            }
        }

        impl crate::heap::Memory for Own {
            fn read(&mut self, at: usize, to: &mut [u8]) -> bool {
                let Some(last) = at.checked_add(to.len().saturating_sub(1)) else { return false };
                if !(at >> 12..=last >> 12).all(|page| self.page(page)) {
                    return false;
                }
                // SAFETY: every page can be read, and no other thread runs here.
                unsafe { core::ptr::copy_nonoverlapping(at as *const u8, to.as_mut_ptr(), to.len()) };
                true
            }

            fn readable(&mut self, at: usize, len: usize) {
                for part in at >> 20..(at + len) >> 20 {
                    self.known.put(part, 0, 1);
                }
            }
        }

        /// Have a copy of this process, which shares its memory until one of the
        /// two writes, read the heap and answer. The program waits for the copy
        /// to be made and no longer, and nothing that goes wrong there harms it.
        pub fn with_copy(roots: &crate::heap::Roots, out: &mut Text) {
            unsafe extern "C" {
                fn fork() -> c_int;
                fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
                fn kill(pid: c_int, sig: c_int) -> c_int;
                fn _exit(status: c_int) -> !;
                fn signal(sig: c_int, handler: usize) -> usize;
                #[cfg(target_os = "linux")]
                fn alarm(seconds: u32) -> u32;
            }
            /// How long the copy may take, in milliseconds.
            const PATIENCE: c_int = 300_000;
            let mut fds: [c_int; 2] = [-1, -1];
            // SAFETY: `fds` holds two descriptors; F_SETFD with FD_CLOEXEC.
            unsafe {
                if pipe(fds.as_mut_ptr()) != 0 {
                    out.push(b"!the system gives no pipe\n");
                    return;
                }
                fcntl(fds[0], 2, 1 as c_int);
                fcntl(fds[1], 2, 1 as c_int);
            }
            // SAFETY: the copy has this thread alone. It takes no lock that
            // another thread may have held, `malloc`'s aside, which the C
            // library gives back to the copy, and leaves without running
            // anything of the program's.
            let pid = crate::watch::with_blocks(|| unsafe { fork() });
            if pid == 0 {
                // SAFETY: as above.
                unsafe {
                    close(fds[0]);
                    // SIGSEGV and SIGBUS end the copy and say nothing.
                    for sig in [11, if cfg!(target_os = "macos") { 10 } else { 7 }] {
                        signal(sig, 0);
                    }
                    #[cfg(target_os = "linux")]
                    alarm(PATIENCE as u32 / 1000);
                    let mut tries: [c_int; 2] = [-1, -1];
                    if pipe(tries.as_mut_ptr()) != 0 {
                        _exit(1);
                    }
                    let mut own =
                        Own { pipe: tries, tried: crate::heap::Table::new(), known: crate::heap::Table::new() };
                    let mut text = Text::new();
                    crate::heap::snapshot(&mut own, roots, &mut text);
                    let mut at = 0;
                    let bytes = text.bytes();
                    while at < bytes.len() {
                        let n = write(fds[1], bytes.as_ptr().add(at).cast(), bytes.len() - at);
                        if n <= 0 {
                            _exit(1);
                        }
                        at += n as usize;
                    }
                    _exit(0);
                }
            }
            // SAFETY: descriptors of this function; `buffer` is writable.
            unsafe {
                close(fds[1]);
                if pid < 0 {
                    close(fds[0]);
                    out.push(b"!the system has no room for a copy of the program\n");
                    return;
                }
                let until = sys::now() + PATIENCE as u64 * 1_000_000;
                let mut buffer = [0u8; 4096];
                loop {
                    let mut from = PollFd { fd: fds[0], events: POLLIN, revents: 0 };
                    let left = until.saturating_sub(sys::now()) / 1_000_000;
                    let ready = poll(&mut from, 1, left as c_int);
                    if ready < 0 && *sys::errno_location() == 4 {
                        continue;
                    }
                    let n = if ready > 0 { read(fds[0], buffer.as_mut_ptr().cast(), buffer.len()) } else { -1 };
                    if n < 0 && ready > 0 && *sys::errno_location() == 4 {
                        continue;
                    }
                    if n <= 0 {
                        break;
                    }
                    out.push(&buffer[..n as usize]);
                }
                close(fds[0]);
                // It is done, or takes too long.
                let mut status: c_int = 0;
                if sys::now() >= until {
                    kill(pid, 9);
                }
                while waitpid(pid, &mut status, 0) < 0 && *sys::errno_location() == 4 {}
                if status != 0 || out.bytes().is_empty() {
                    *out = Text::new();
                    out.push(b"!the heap could not be read\n");
                }
            }
        }

        /// The function of C or of the runtime that holds `pc`, when the
        /// executable still names it.
        pub fn symbol(pc: usize) -> &'static [u8] {
            #[repr(C)]
            struct Info {
                file: *const c_char,
                base: *mut c_void,
                name: *const c_char,
                at: *mut c_void,
            }
            unsafe extern "C" {
                fn dladdr(a: *const c_void, info: *mut Info) -> c_int;
            }
            let mut info = Info {
                file: core::ptr::null(),
                base: core::ptr::null_mut(),
                name: core::ptr::null(),
                at: core::ptr::null_mut(),
            };
            // SAFETY: `info` is writable; the name is a C string that lives as
            // long as its library.
            unsafe {
                if dladdr(pc as *const c_void, &mut info) == 0 || info.name.is_null() {
                    return b"";
                }
                core::ffi::CStr::from_ptr(info.name).to_bytes()
            }
        }
    }
}

pub(crate) use os::*;
