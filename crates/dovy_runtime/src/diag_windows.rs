// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The part of the diagnostics that is Windows' (chapter 20.6). No signal
//! can ask a program to listen here, so one that has run for half a second
//! listens by itself, on the Unix socket `%LOCALAPPDATA%\dovy\PID.sock`, in a
//! directory only its user (and the system) may enter: the sockets there are
//! also the list of the programs that run. The thread that answers is
//! started when a carrier first has nothing to run, or after a second.

use super::{Line, Next, Text};
use crate::sys;
use core::ffi::{c_int, c_void};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

type Handle = *mut c_void;
/// A tool's connection.
pub type Client = usize;

const NONE: usize = usize::MAX;

#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSASocketW(af: c_int, kind: c_int, protocol: c_int, info: *const c_void, group: u32, flags: u32) -> usize;
    fn bind(s: usize, addr: *const u8, len: c_int) -> c_int;
    fn listen(s: usize, backlog: c_int) -> c_int;
    fn connect(s: usize, addr: *const u8, len: c_int) -> c_int;
    fn accept(s: usize, addr: *mut c_void, len: *mut c_int) -> usize;
    fn closesocket(s: usize) -> c_int;
    fn recv(s: usize, buf: *mut u8, len: c_int, flags: c_int) -> c_int;
    #[link_name = "send"]
    fn ws_send(s: usize, buf: *const u8, len: c_int, flags: c_int) -> c_int;
    fn WSAPoll(fds: *mut PollFd, n: u32, timeout: c_int) -> c_int;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetEnvironmentVariableW(name: *const u16, to: *mut u16, len: u32) -> u32;
    fn CreateDirectoryW(path: *const u16, security: *const c_void) -> i32;
    fn DeleteFileW(path: *const u16) -> i32;
    fn CreateFileW(
        path: *const u16,
        access: u32,
        share: u32,
        security: *const c_void,
        how: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn CloseHandle(h: Handle) -> i32;
    fn WideCharToMultiByte(
        page: u32,
        flags: u32,
        from: *const u16,
        len: c_int,
        to: *mut u8,
        room: c_int,
        default: *const u8,
        used: *mut i32,
    ) -> c_int;
    fn GetCurrentProcessId() -> u32;
    fn ReadProcessMemory(process: Handle, at: usize, to: *mut u8, n: usize, read: *mut usize) -> i32;
    fn VirtualQuery(at: usize, to: *mut Region, len: usize) -> usize;
    fn SetHandleInformation(h: usize, mask: u32, flags: u32) -> i32;
    fn CreateThread(
        attr: *const c_void,
        stack: usize,
        f: extern "system" fn(*mut c_void) -> u32,
        arg: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> Handle;
    fn CreateThreadpoolTimer(
        f: extern "system" fn(*mut c_void, *mut c_void, *mut c_void),
        arg: *mut c_void,
        env: *mut c_void,
    ) -> *mut c_void;
    fn SetThreadpoolTimer(timer: *mut c_void, due: *const i64, period: u32, window: u32);
    fn RtlPcToFileHeader(pc: usize, base: *mut usize) -> usize;
}

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> c_int;
}

/// `MEMORY_BASIC_INFORMATION`.
#[repr(C)]
struct Region {
    base: usize,
    allocation: usize,
    made_as: u32,
    partition: u32,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
    rest: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PollFd {
    fd: usize,
    events: i16,
    revents: i16,
}

/// `POLLRDNORM`.
const POLLIN: i16 = 0x100;

/// How long a program runs before it listens, and how long one that never
/// waits runs before the thread is started, in nanoseconds: a program that
/// ends sooner leaves no file and starts no thread for it.
const LISTENS_AFTER: u64 = 500_000_000;
const STARTS_AFTER: u64 = 1_000_000_000;

/// 0 with no thread, 1 as it starts, 2 while it runs.
static STATE: AtomicU32 = AtomicU32::new(0);
/// Whether anything is to be answered.
static TAKEN: AtomicBool = AtomicBool::new(false);
/// When the program started.
static BEGAN: AtomicU64 = AtomicU64::new(0);
/// The program wants its own socket ([`open_to_self`]).
static WANTED: AtomicBool = AtomicBool::new(false);
/// The socket's file is there.
static OPENED: AtomicBool = AtomicBool::new(false);

/// As on the other systems: what answers is part of a program that enters
/// the runtime through `dovy_rt_main` alone, and has a name outside the
/// runtime so that nothing takes what it holds for known.
#[unsafe(export_name = "dovy_rt_monitor_begin")]
static BEGIN: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
#[unsafe(export_name = "dovy_rt_monitor_thread")]
static THREAD: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

pub fn use_monitor() {
    BEGIN.store(begin as fn() as *mut (), Ordering::Relaxed);
    THREAD.store(start_thread as fn() as *mut (), Ordering::Relaxed);
}

pub fn init() {
    let begin = BEGIN.load(Ordering::Relaxed);
    if !begin.is_null() {
        // SAFETY: only `use_monitor` stores here, a `fn()`.
        let begin: fn() = unsafe { core::mem::transmute(begin) };
        begin();
    }
}

fn begin() {
    if sys::env_value(b"DOVY_DIAGNOSTICS\0") == Some(b"off") {
        return;
    }
    BEGAN.store(sys::now(), Ordering::Relaxed);
    TAKEN.store(true, Ordering::Relaxed);
    // Not when the thread starts: the program may be ending by then, past the
    // functions it calls at its end.
    // SAFETY: a function that takes and returns nothing.
    unsafe { atexit(ends) };
    crate::flight::init();
    // For a program that computes and never waits. The system starts the
    // thread that runs this when it is due.
    let due = -((STARTS_AFTER / 100) as i64);
    // SAFETY: `late` lives as long as the program; a time from now, once.
    unsafe {
        let timer = CreateThreadpoolTimer(late, core::ptr::null_mut(), core::ptr::null_mut());
        if !timer.is_null() {
            SetThreadpoolTimer(timer, &due, 0, 100);
        }
    }
}

extern "system" fn late(_: *mut c_void, _: *mut c_void, _: *mut c_void) {
    start();
}

/// No signal comes here.
#[inline]
pub fn wanted() -> bool {
    false
}

/// Start the thread, once.
#[inline]
pub fn start() {
    if STATE.load(Ordering::Relaxed) == 0 && TAKEN.load(Ordering::Relaxed) {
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
    crate::trace::find_code();
    // Not `sys::thread_spawn`: this thread touches no object of the
    // program, whose counts may stay as they are for one thread.
    // SAFETY: a thread that needs no argument, with 256 KiB of addresses for
    // its stack (STACK_SIZE_PARAM_IS_A_RESERVATION).
    unsafe {
        let h =
            CreateThread(core::ptr::null(), 256 * 1024, serve, core::ptr::null_mut(), 0x1_0000, core::ptr::null_mut());
        if !h.is_null() {
            CloseHandle(h);
            STATE.store(2, Ordering::SeqCst);
        }
    }
}

/// Have the thread answer `line` into `out`, as a tool's request
/// (`perf.profile`, 19.14); false when the program has no such thread.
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

/// End the wait of the thread: a tool comes to its socket and leaves. One
/// that has no socket yet looks by itself soon.
fn wake() {
    if !OPENED.load(Ordering::SeqCst) {
        return;
    }
    let Some(addr) = address() else { return };
    // SAFETY: an address of the length given; the socket is used no more.
    unsafe {
        let s = WSASocketW(1, 1, 0, core::ptr::null(), 0, 0x81);
        if s != NONE {
            connect(s, addr.as_ptr(), addr.len() as c_int);
            closesocket(s);
        }
    }
}

/// Have the thread listen now: the program asked. `out` gets the path of the
/// socket, nothing when there is no thread to answer.
pub fn open_to_self(out: &mut Text) {
    start();
    if STATE.load(Ordering::SeqCst) == 0 {
        return;
    }
    WANTED.store(true, Ordering::SeqCst);
    let mut name = [0; NAME];
    let n = socket_name(&mut name);
    out.push(&name[..n]);
}

/// The most bytes of the socket's path that every version takes, and of a
/// path of the system.
const NAME: usize = 100;
const PATH: usize = 600;

/// `%LOCALAPPDATA%\dovy`, then `\PID` and `end` when that is not empty, and a
/// zero: how long it is, 0 for none. Uses no memory but `to`.
fn path(end: &[u8], to: &mut [u16; PATH]) -> usize {
    let name: [u16; 13] = core::array::from_fn(|i| u16::from(b"LOCALAPPDATA\0"[i]));
    // SAFETY: a name with its zero, and room for the length given.
    let n = unsafe { GetEnvironmentVariableW(name.as_ptr(), to.as_mut_ptr(), PATH as u32) } as usize;
    if n == 0 || n > PATH - 64 {
        return 0;
    }
    let mut n = n;
    let mut add = |bytes: &[u8]| {
        for b in bytes {
            to[n] = u16::from(*b);
            n += 1;
        }
    };
    add(b"\\dovy");
    if !end.is_empty() {
        add(b"\\");
        let mut digits = [0u8; 10];
        let mut at = digits.len();
        // SAFETY: always safe to call.
        let mut pid = unsafe { GetCurrentProcessId() };
        while pid != 0 {
            at -= 1;
            digits[at] = b'0' + (pid % 10) as u8;
            pid /= 10;
        }
        add(&digits[at..]);
        add(end);
    }
    to[n] = 0;
    n
}

/// `path` as UTF-8, how long, or 0 when it does not fit.
fn utf8(path: &[u16], to: &mut [u8]) -> usize {
    // SAFETY: both are as long as said.
    let n = unsafe {
        WideCharToMultiByte(
            65001,
            0,
            path.as_ptr(),
            path.len() as c_int,
            to.as_mut_ptr(),
            to.len() as c_int,
            core::ptr::null(),
            core::ptr::null_mut(),
        )
    };
    n.max(0) as usize
}

fn socket_name(to: &mut [u8; NAME]) -> usize {
    let mut wide = [0; PATH];
    let n = path(b".sock", &mut wide);
    utf8(&wide[..n], to)
}

/// The directory of the sockets, made when it is not there.
fn make_directory() {
    let mut wide = [0; PATH];
    if path(b"", &mut wide) != 0 {
        // SAFETY: a path with its zero. The profile's rights hold for it.
        unsafe { CreateDirectoryW(wide.as_ptr(), core::ptr::null()) };
    }
}

extern "C" fn ends() {
    closed();
}

/// The program ends: no thread is stopped any more, and its socket's file
/// goes.
pub fn closed() {
    crate::stacks_windows::no_more_looks();
    if OPENED.swap(false, Ordering::SeqCst) {
        let mut wide = [0; PATH];
        if path(b".sock", &mut wide) != 0 {
            // SAFETY: a path with its zero.
            unsafe { DeleteFileW(wide.as_ptr()) };
        }
    }
}

/// The `sockaddr_un` of the program's socket: the family in two bytes, then
/// the path.
fn address() -> Option<[u8; 110]> {
    let mut name = [0; NAME];
    let n = socket_name(&mut name);
    let mut addr = [0u8; 110];
    addr[0] = 1;
    addr[2..2 + n].copy_from_slice(&name[..n]);
    (n != 0).then_some(addr)
}

/// Listen on the program's socket: its number, or [`NONE`].
fn open_socket() -> usize {
    make_directory();
    let mut wide = [0; PATH];
    path(b".sock", &mut wide);
    let Some(addr) = address() else { return NONE };
    crate::net::startup();
    // SAFETY: a path with its zero, and an address of the length given. The
    // socket is no child process's (WSA_FLAG_OVERLAPPED, and
    // WSA_FLAG_NO_HANDLE_INHERIT).
    unsafe {
        DeleteFileW(wide.as_ptr());
        let s = WSASocketW(1, 1, 0, core::ptr::null(), 0, 0x81);
        if s == NONE {
            return NONE;
        }
        if bind(s, addr.as_ptr(), addr.len() as c_int) != 0 || listen(s, 8) != 0 {
            closesocket(s);
            return NONE;
        }
        OPENED.store(true, Ordering::SeqCst);
        s
    }
}

/// The thread: answers the tools attached.
extern "system" fn serve(_: *mut c_void) -> u32 {
    const CLIENTS: usize = 8;
    /// How long an answer to [`open_to_self`] may take, in milliseconds.
    const SOON: i32 = 50;
    let mut fds = [PollFd { fd: NONE, events: POLLIN, revents: 0 }; CLIENTS + 1];
    let mut lines = [const { Line::new() }; CLIENTS];
    let mut tried = false;
    loop {
        let wait = crate::sampler::wait_millis();
        if fds[0].fd == NONE {
            // The poll refuses to wait for nothing.
            let wait = if tried {
                if wait < 0 { 1000 } else { wait }
            } else {
                wait.clamp(0, SOON).max(if wait < 0 { SOON } else { 0 })
            };
            sys::pause(wait as u64 * 1_000_000);
        } else {
            // SAFETY: `fds` holds the sockets counted; one of `NONE` is left
            // out.
            unsafe { WSAPoll(fds.as_mut_ptr(), fds.len() as u32, wait) };
        }
        super::line::answer_ask();
        crate::sampler::tick();
        if !tried && (WANTED.load(Ordering::SeqCst) || sys::now() - BEGAN.load(Ordering::Relaxed) >= LISTENS_AFTER) {
            tried = true;
            fds[0].fd = open_socket();
        }
        if fds[0].fd == NONE {
            continue;
        }
        if fds[0].revents != 0 {
            // SAFETY: the listening socket; the address is not asked.
            let c = unsafe { accept(fds[0].fd, core::ptr::null_mut(), core::ptr::null_mut()) };
            if c != NONE {
                // SAFETY: a socket just accepted, for no child process.
                unsafe { SetHandleInformation(c, 1, 0) };
                match (0..CLIENTS).find(|i| fds[i + 1].fd == NONE) {
                    Some(i) => {
                        fds[i + 1] = PollFd { fd: c, events: POLLIN, revents: 0 };
                        lines[i] = Line::opened();
                    }
                    // SAFETY: as above.
                    None => {
                        unsafe { closesocket(c) };
                    }
                }
            }
        }
        for i in 0..CLIENTS {
            if fds[i + 1].fd == NONE || fds[i + 1].revents == 0 {
                continue;
            }
            if lines[i].answer(fds[i + 1].fd) == Next::Left {
                // SAFETY: a client's socket, used no more.
                unsafe { closesocket(fds[i + 1].fd) };
                fds[i + 1].fd = NONE;
                fds[i + 1].revents = 0;
                lines[i].left();
            }
        }
    }
}

/// Read what a tool sent: how much, 0 when it left; none to try again.
pub fn receive(s: Client, to: &mut [u8]) -> Option<usize> {
    // SAFETY: `to` is writable.
    Some(unsafe { recv(s, to.as_mut_ptr(), to.len() as c_int, 0) }.max(0) as usize)
}

/// Write all of `bytes` to a tool; false when it left.
pub fn send(s: Client, bytes: &[u8]) -> bool {
    for mut part in bytes.chunks(1 << 20) {
        while !part.is_empty() {
            // SAFETY: `part` is readable.
            let n = unsafe { ws_send(s, part.as_ptr(), part.len() as c_int, 0) };
            if n <= 0 {
                return false;
            }
            part = &part[n as usize..];
        }
    }
    true
}

/// The end of the memory around `a` that may be read, 0 where none may. A
/// guard page may not: a look at it would take the guard away.
pub fn readable(a: usize) -> usize {
    const COMMITTED: u32 = 0x1000;
    /// PAGE_NOACCESS, PAGE_EXECUTE and PAGE_GUARD.
    const CLOSED: u32 = 0x01 | 0x10 | 0x100;
    let mut r =
        Region { base: 0, allocation: 0, made_as: 0, partition: 0, size: 0, state: 0, protect: 0, kind: 0, rest: 0 };
    // SAFETY: `r` is writable and as long as said.
    let n = unsafe { VirtualQuery(a, &mut r, core::mem::size_of::<Region>()) };
    let open = n != 0 && r.state == COMMITTED && r.protect != 0 && r.protect & CLOSED == 0;
    if open { r.base + r.size } else { 0 }
}

/// The word at `a`, or none where there is no memory that may be read.
pub fn word_at(a: usize) -> Option<usize> {
    // SAFETY: the word is on a page that may be read, which nothing that is
    // asked about here gives back.
    (readable(a) != 0).then(|| unsafe { (a as *const usize).read_volatile() })
}

/// Copy the `n` bytes at `from`, which may go away meanwhile, to `to`;
/// whether they were all there.
///
/// # Safety
/// `to` is writable for `n` bytes.
pub unsafe fn copy_from(from: usize, to: *mut u8, n: usize) -> bool {
    let mut read = 0;
    let end = readable(from);
    // SAFETY: the system looks at each page itself, and `to` is as asked. The
    // pseudo handle -1 is this process.
    end != 0
        && end - from >= n
        && unsafe { ReadProcessMemory(usize::MAX as Handle, from, to, n, &mut read) } != 0
        && read == n
}

/// The function of a library of the system or of C that holds `pc`: the last
/// one before it that the library exports. The executable has no names.
pub fn symbol(pc: usize) -> &'static [u8] {
    // SAFETY: the headers of a loaded image, which stays: the ones of the
    // system and of C are never unloaded.
    unsafe {
        let mut base = 0;
        if RtlPcToFileHeader(pc, &mut base) == 0 {
            return b"";
        }
        let word = |at: usize| (at as *const u32).read_unaligned() as usize;
        let headers = base + word(base + 0x3c);
        // The first entry of the optional header's directories.
        let exports = word(headers + 24 + 112);
        if exports == 0 {
            return b"";
        }
        let exports = base + exports;
        let (count, functions, names, places) =
            (word(exports + 24), base + word(exports + 28), base + word(exports + 32), base + word(exports + 36));
        let at = pc - base;
        let mut best = (0, 0);
        for i in 0..count {
            let place = ((places + i * 2) as *const u16).read_unaligned() as usize;
            let start = word(functions + place * 4);
            if start <= at && start > best.0 {
                best = (start, word(names + i * 4));
            }
        }
        if best.1 == 0 {
            return b"";
        }
        core::ffi::CStr::from_ptr((base + best.1) as *const core::ffi::c_char).to_bytes()
    }
}

/// Write what `write` gives to `%LOCALAPPDATA%\dovy\PID` followed by `end`,
/// and tell the standard error where it is. It uses no memory but its own.
pub fn file(end: &[u8], write: fn(&mut Text)) {
    static mut ROOM: [u8; 4096] = [0; 4096];
    make_directory();
    let mut wide = [0; PATH];
    let n = path(end, &mut wide);
    if n == 0 {
        return;
    }
    // SAFETY: a path with its zero; GENERIC_WRITE, CREATE_ALWAYS and
    // FILE_ATTRIBUTE_NORMAL. The program ends: nothing else uses `ROOM`.
    unsafe {
        let h = CreateFileW(wide.as_ptr(), 0x4000_0000, 0, core::ptr::null(), 2, 0x80, core::ptr::null_mut());
        if h as isize == -1 {
            return;
        }
        crate::trace::find_code();
        // A handle has 32 bits that count.
        write(&mut Text::to_file((&raw mut ROOM).cast(), 4096, h as usize as i32));
        CloseHandle(h);
    }
    let mut name = [0; 3 * PATH];
    let n = utf8(&wide[..n], &mut name);
    sys::write_stderr(b"flight recording: ");
    sys::write_stderr(&name[..n]);
    sys::write_stderr(b" (`dovy profile show` reads it)\n");
}
