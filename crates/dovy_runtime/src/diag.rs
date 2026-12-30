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

    #[inline(never)]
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
        {
            unsafe extern "system" {
                fn WriteFile(h: isize, buf: *const u8, n: u32, wrote: *mut u32, overlapped: *mut u8) -> i32;
            }
            let mut n = 0;
            // SAFETY: `len` bytes at `ptr` were written; `fd` is a handle.
            unsafe { WriteFile(self.fd as isize, self.ptr, self.len as u32, &mut n, core::ptr::null_mut()) };
        }
        self.len = 0;
    }

    #[inline(never)]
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
    all(windows, any(target_arch = "x86_64", target_arch = "aarch64")),
)))]
mod os {
    pub fn init() {}
    pub fn use_monitor() {}
    #[inline]
    pub fn wanted() -> bool {
        false
    }
    pub fn start() {}
    pub fn ask(_: &[u8], _: &mut super::Text) -> bool {
        false
    }
    pub fn open_to_self(_: &mut super::Text) {}
    pub fn symbol(_: usize) -> &'static [u8] {
        b""
    }
    pub fn word_at(_: usize) -> Option<usize> {
        None
    }
    pub fn file(_: &[u8], _: fn(&mut super::Text)) {}
}

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
#[path = "diag_windows.rs"]
mod os;

#[cfg(any(
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
    all(target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")),
))]
mod os {
    use super::{Line, Next, Text};
    use crate::{fiber, sys};
    use core::ffi::{c_char, c_int, c_void};
    use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

    const SIGQUIT: c_int = 3;
    #[cfg(target_os = "linux")]
    const SIGURG: c_int = 23;
    #[cfg(target_os = "macos")]
    const SIGURG: c_int = 16;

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
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    const POLLIN: i16 = 1;

    /// What marks an executable as a Dovy program, for the tools that list
    /// the running ones: a section named among the first bytes of the file
    /// (Mach-O), or a note a program header points at (ELF).
    #[used]
    #[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__dovy"))]
    #[cfg_attr(target_os = "linux", unsafe(link_section = ".note.dovy"))]
    static MARK: [u32; 5] = [5, 4, 1, u32::from_ne_bytes(*b"Dovy"), 0x0000_0000];

    /// `SIGQUIT` came, `SIGURG` came, and nothing has answered it yet.
    static QUIT: AtomicBool = AtomicBool::new(false);
    static ATTACH: AtomicBool = AtomicBool::new(false);
    /// The program itself wants the socket ([`open_to_self`]).
    static LISTEN: AtomicBool = AtomicBool::new(false);
    /// 0 with no thread, 1 as it starts, 2 while it runs.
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
            let saved = *sys::errno_location();
            write(fd, (&raw const byte).cast(), 1);
            *sys::errno_location() = saved;
        }
    }

    /// Take over both signals, unless something else has or
    /// `DOVY_DIAGNOSTICS` is `off`.
    pub fn init() {
        core::hint::black_box(&MARK);
        // For this process alone: not for the programs that it starts.
        if sys::env_value(ENDS_NAME).is_some() {
            unsafe extern "C" {
                fn unsetenv(name: *const c_char) -> c_int;
            }
            ENDS.store(true, Ordering::Relaxed);
            // SAFETY: a C string; no other thread runs yet.
            unsafe { unsetenv(ENDS_NAME.as_ptr().cast()) };
        }
        let begin = BEGIN.load(Ordering::Relaxed);
        if !begin.is_null() {
            // SAFETY: only `use_monitor` stores here, a `fn()`.
            let begin: fn() = unsafe { core::mem::transmute(begin) };
            begin();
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
        if sys::env_value(b"DOVY_DIAGNOSTICS\0") != Some(b"off") {
            let quit = sys::handle_free(SIGQUIT, on_signal);
            let attach = sys::handle_free(SIGURG, on_signal);
            TAKEN.store(quit || attach, Ordering::Relaxed);
            if quit || attach {
                crate::flight::init();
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

    /// Have the thread answer `line` into `out`, as a tool's request; false
    /// when the program has no such thread.
    pub fn ask(line: &[u8], out: &mut Text) -> bool {
        start();
        let until = sys::now() + 1_000_000_000;
        while STATE.load(Ordering::SeqCst) != 2 {
            if STATE.load(Ordering::SeqCst) == 0 || sys::now() > until {
                return false;
            }
            sys::pause(20_000);
        }
        super::line::ask(line, out, wake);
        true
    }

    /// Have the thread listen, with no tool's word for it: the program
    /// asked. `out` gets the path of the socket, nothing when there is no
    /// thread to answer.
    pub fn open_to_self(out: &mut Text) {
        start();
        if STATE.load(Ordering::SeqCst) == 0 {
            return;
        }
        LISTEN.store(true, Ordering::SeqCst);
        ATTACH.store(true, Ordering::SeqCst);
        if STATE.load(Ordering::SeqCst) == 2 {
            wake();
        }
        let named = path(b".sock");
        out.push(&named.bytes()[..named.bytes().len() - 1]);
    }

    #[cold]
    fn start_thread() {
        if STATE.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
        let mut fds: [c_int; 2] = [-1, -1];
        // SAFETY: `fds` holds two descriptors; F_SETFD with FD_CLOEXEC, and
        // F_SETFL so that a handler never waits to write.
        unsafe {
            if pipe(fds.as_mut_ptr()) != 0 {
                return;
            }
            fcntl(fds[0], 2, 1 as c_int);
            fcntl(fds[1], 2, 1 as c_int);
            fcntl(fds[0], 4, NONBLOCK);
            fcntl(fds[1], 4, NONBLOCK);
        }
        WAKE[0].store(fds[0], Ordering::SeqCst);
        WAKE[1].store(fds[1], Ordering::SeqCst);
        crate::trace::find_code();
        // Not `sys::thread_spawn`: this thread touches no object of the
        // program, whose counts may stay as they are for one thread.
        let mut t = 0;
        // SAFETY: `t` is writable; the thread needs no argument.
        let started = unsafe { pthread_create(&mut t, core::ptr::null(), serve, core::ptr::null_mut()) == 0 };
        if started {
            // SAFETY: the thread just started, which nothing joins.
            unsafe { pthread_detach(t) };
            STATE.store(2, Ordering::SeqCst);
            // The signal may have come before the state said to write.
            if asked() {
                wake();
            }
        }
    }

    #[cfg(target_os = "linux")]
    const NONBLOCK: c_int = 0o4000;
    #[cfg(target_os = "macos")]
    const NONBLOCK: c_int = 4;

    /// `/tmp/dovy-UID/PID` followed by `end` and a zero byte.
    fn path(end: &[u8]) -> Text {
        let mut t = Text::new();
        path_to(&mut t, end);
        t
    }

    fn path_to(t: &mut Text, end: &[u8]) {
        t.push(b"/tmp/dovy-");
        // SAFETY: always safe to call.
        let (uid, pid) = unsafe { (getuid(), getpid()) };
        t.int(u64::from(uid));
        if !end.is_empty() {
            t.push(b"/");
            t.int(pid as u64);
            t.push(end);
        }
        t.push(b"\0");
    }

    /// Write what `write` gives to `/tmp/dovy-UID/PID` followed by `end`,
    /// and tell the standard error where it is. Safe in a signal handler:
    /// names are built on the stack.
    pub fn file(end: &[u8], write: fn(&mut Text)) {
        unsafe extern "C" {
            fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        }
        #[cfg(target_os = "linux")]
        const FLAGS: c_int = 0o1 | 0o100 | 0o1000 | 0o2_000_000;
        // O_WRONLY, O_CREAT, O_TRUNC and O_CLOEXEC.
        #[cfg(target_os = "macos")]
        const FLAGS: c_int = 0x1 | 0x200 | 0x400 | 0x100_0000;
        static mut ROOM: [u8; 4096] = [0; 4096];
        let mut names = [[0u8; 64]; 2];
        for (name, end) in names.iter_mut().zip([&b""[..], end]) {
            // SAFETY: the text only gathers, in fewer bytes than it has.
            let mut t = core::mem::ManuallyDrop::new(unsafe { Text::to_file(name.as_mut_ptr(), 64, 0) });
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
            crate::trace::find_code();
            write(&mut Text::to_file((&raw mut ROOM).cast(), 4096, fd));
            close(fd);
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
        // in two bytes on Linux, then the path.
        let mut addr = [0u8; 106];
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

    /// Whether a tool left word that it attaches; the file is removed.
    fn attach_asked() -> bool {
        // SAFETY: a C string.
        unsafe { unlink(path(b".attach").bytes().as_ptr().cast()) == 0 }
    }

    /// The thread: answers the signal and the tools attached.
    extern "C" fn serve(_: *mut c_void) -> *mut c_void {
        const CLIENTS: usize = 8;
        let mut fds = [PollFd { fd: -1, events: POLLIN, revents: 0 }; CLIENTS + 2];
        let mut lines = [const { Line::new() }; CLIENTS];
        fds[0].fd = WAKE[0].load(Ordering::SeqCst);
        loop {
            // SAFETY: `fds` holds the descriptors counted; one of -1 is
            // left out.
            unsafe { poll(fds.as_mut_ptr(), fds.len(), crate::sampler::wait_millis()) };
            crate::sampler::tick();
            if fds[0].revents != 0 {
                let mut bytes = [0u8; 64];
                // SAFETY: `bytes` is writable; the pipe does not wait.
                while unsafe { read(fds[0].fd, bytes.as_mut_ptr().cast(), bytes.len()) } > 0 {}
            }
            super::line::answer_ask();
            if ATTACH.swap(false, Ordering::SeqCst) {
                let asked = attach_asked() | LISTEN.swap(false, Ordering::SeqCst);
                if asked && fds[1].fd < 0 {
                    fds[1].fd = open_socket();
                }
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
                        lines[i] = Line::opened();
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
                if fds[i + 2].fd < 0 || fds[i + 2].revents == 0 {
                    continue;
                }
                let next = lines[i].answer(fds[i + 2].fd);
                if next != Next::Stays {
                    // SAFETY: a client's descriptor, used no more.
                    unsafe { close(fds[i + 2].fd) };
                    fds[i + 2].fd = -1;
                    fds[i + 2].revents = 0;
                }
                if next == Next::Left {
                    lines[i].left();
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

    #[cfg(target_os = "linux")]
    fn no_sigpipe(_: c_int) {}

    /// A tool's connection.
    pub type Client = c_int;

    /// Read what a tool sent: how much, 0 when it left; none to try again.
    pub fn receive(fd: Client, to: &mut [u8]) -> Option<usize> {
        // SAFETY: `to` is writable; errno is thread-local and always readable.
        unsafe {
            let n = read(fd, to.as_mut_ptr().cast(), to.len());
            if n < 0 && *sys::errno_location() == 4 { None } else { Some(n.max(0) as usize) }
        }
    }

    /// Write all of `bytes` to a tool; false when it left.
    pub fn send(fd: c_int, bytes: &[u8]) -> bool {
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
            #[cfg(target_os = "macos")]
            // SAFETY: `bytes` is readable.
            let n = unsafe { write(fd, bytes.as_ptr().add(at).cast(), bytes.len() - at) };
            if n <= 0 {
                // SAFETY: errno is thread-local and always readable.
                if n < 0 && unsafe { *sys::errno_location() } == 4 {
                    continue;
                }
                return false;
            }
            at += n as usize;
        }
        true
    }

    /// This process is a copy made to look at the heap, with no file of the
    /// program's: [`word_at`] gets a pipe of its own.
    pub fn alone() {
        let mut fds: [c_int; 2] = [-1, -1];
        // SAFETY: `fds` holds two descriptors; F_SETFL.
        unsafe {
            pipe(fds.as_mut_ptr());
            fcntl(fds[0], 4, NONBLOCK);
            fcntl(fds[1], 4, NONBLOCK);
        }
        WAKE[0].store(fds[0], Ordering::SeqCst);
        WAKE[1].store(fds[1], Ordering::SeqCst);
    }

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

/// The requests of the tools attached.
#[cfg(all(
    any(target_os = "linux", target_os = "macos", windows),
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod line {
    use super::Text;
    use super::os::{Client, receive, send};
    use crate::sys;
    use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

    /// The number of the last connection.
    static LAST: AtomicU64 = AtomicU64::new(0);
    /// The profilers, each of which makes one recording at a time.
    const KINDS: [&[u8]; 3] = [b"cpu", b"waits", b"memory"];
    /// Of each, the number of the connection that started its recording; 0
    /// when that one is another process's now.
    static RECORDS: [AtomicU64; KINDS.len()] = [const { AtomicU64::new(0) }; KINDS.len()];
    /// In `RECORDS`, the program itself (`perf.profile`), which no tool's
    /// leaving stops.
    pub const PROGRAM: u64 = u64::MAX;

    /// A request of the program itself (`perf.profile`, 19.14).
    struct Ask {
        line: *const [u8],
        out: *mut Text,
        done: AtomicBool,
    }

    static ASK: AtomicPtr<Ask> = AtomicPtr::new(core::ptr::null_mut());

    /// Have the thread that runs answer `line` into `out`, as a tool's
    /// request; `wake` ends its wait.
    pub fn ask(line: &[u8], out: &mut Text, wake: fn()) {
        let mut ask = Ask { line, out, done: AtomicBool::new(false) };
        let none = core::ptr::null_mut();
        // Another fiber's request goes first.
        while ASK.compare_exchange(none, &mut ask, Ordering::AcqRel, Ordering::Relaxed).is_err() {
            sys::pause(20_000);
        }
        wake();
        while !ask.done.load(Ordering::Acquire) {
            sys::pause(20_000);
        }
    }

    /// Called by the thread: answer the program's request, if there is one.
    pub fn answer_ask() {
        let ask = ASK.load(Ordering::Acquire);
        if ask.is_null() {
            return;
        }
        // SAFETY: `ask` waits until it is told that this is done, and
        // nothing else uses what it points at meanwhile.
        unsafe {
            request(&*(*ask).line, PROGRAM, &mut *(*ask).out);
            ASK.store(core::ptr::null_mut(), Ordering::Release);
            (*ask).done.store(true, Ordering::Release);
        }
    }

    /// Answer `request` of `who`. A recording that it starts is its own: until
    /// it ends, nobody else stops it or starts it anew, and neither does
    /// another part of the program itself.
    pub fn request(request: &[u8], who: u64, out: &mut Text) {
        let mut words = request.split(|b| *b == b' ').filter(|w| !w.is_empty());
        let kind = words.next().and_then(|w| KINDS.iter().position(|k| *k == w));
        let starts = match words.next() {
            Some(b"start" | b"peak") => true,
            Some(b"stop" | b"most") => false,
            _ => return crate::sampler::request(request, out),
        };
        let Some(kind) = kind else { return crate::sampler::request(request, out) };
        let by = RECORDS[kind].load(Ordering::Relaxed);
        let taken = by != 0 && (by != who || (who == PROGRAM && starts));
        if taken && crate::sampler::records(KINDS[kind]) {
            out.push(if by == PROGRAM {
                b"!the program is recording itself (`perf.profile`)\n"
            } else {
                b"!another tool is recording this program\n"
            });
            return;
        }
        crate::sampler::request(request, out);
        if starts && out.bytes().starts_with(b"ok") {
            RECORDS[kind].store(who, Ordering::Relaxed);
        }
    }

    /// What becomes of a tool's connection.
    #[derive(PartialEq)]
    pub enum Next {
        Stays,
        /// It left, or sent a line too long.
        Left,
        /// Another process answers it.
        #[cfg(unix)]
        HandedOn,
    }

    /// What a tool sent of its next request.
    pub struct Line {
        bytes: [u8; 256],
        len: usize,
        /// The connection's number.
        number: u64,
    }

    impl Line {
        /// Of no connection.
        pub const fn new() -> Line {
            Line { bytes: [0; 256], len: 0, number: 0 }
        }

        /// Of a new connection.
        pub fn opened() -> Line {
            Line { number: LAST.fetch_add(1, Ordering::Relaxed) + 1, ..Line::new() }
        }

        /// The tool left: the recordings that it started end, so that a tool
        /// that was killed leaves nothing running, and not those of another.
        pub fn left(&self) {
            for (kind, by) in KINDS.iter().zip(&RECORDS) {
                if [0, self.number].contains(&by.load(Ordering::Relaxed)) {
                    crate::sampler::stop(kind);
                }
            }
        }

        /// Read what came and answer each whole line.
        pub fn answer(&mut self, tool: Client) -> Next {
            match receive(tool, &mut self.bytes[self.len..]) {
                None => return Next::Stays,
                Some(0) => return Next::Left,
                Some(n) => self.len += n,
            }
            while let Some(end) = self.bytes[..self.len].iter().position(|b| *b == b'\n') {
                let mut out = Text::new();
                if &self.bytes[..end] == b"heap" {
                    #[cfg(unix)]
                    if crate::heap::answer(tool, &mut out) {
                        // The copy of the process answers, and has the
                        // connection.
                        for by in &RECORDS {
                            let _ = by.compare_exchange(self.number, 0, Ordering::Relaxed, Ordering::Relaxed);
                        }
                        return Next::HandedOn;
                    }
                    #[cfg(windows)]
                    crate::heap::answer(&mut out);
                } else {
                    request(&self.bytes[..end], self.number, &mut out);
                }
                if !send_answer(tool, &out) {
                    return Next::Left;
                }
                self.bytes.copy_within(end + 1..self.len, 0);
                self.len -= end + 1;
            }
            if self.len < self.bytes.len() { Next::Stays } else { Next::Left }
        }
    }

    /// Send a tool its answer, the length first; false when it left.
    pub fn send_answer(tool: Client, out: &Text) -> bool {
        let mut head = Text::new();
        head.int(out.bytes().len() as u64);
        head.push(b"\n");
        send(tool, head.bytes()) && send(tool, out.bytes())
    }
}

#[cfg(all(any(target_os = "linux", target_os = "macos"), any(target_arch = "x86_64", target_arch = "aarch64")))]
pub(crate) use line::send_answer;
#[cfg(all(
    any(target_os = "linux", target_os = "macos", windows),
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use line::{Line, Next};
pub(crate) use os::*;
