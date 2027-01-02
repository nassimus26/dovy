// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The system under the diagnostics thread ([`crate::diag`]) on Windows:
//! what that file calls by the names of the other systems, over Winsock,
//! which has the same kind of socket for programs of one machine, and the
//! copy of the process that a snapshot of the heap is read from.
//!
//! A socket is a handle, whose number has 32 bits at most, so that it is
//! kept as a descriptor is.

use crate::diag::Text;
use crate::sys;
use core::ffi::{c_char, c_int, c_void};
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

type Handle = *mut c_void;
const INVALID: Handle = -1isize as Handle;

#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSAPoll(fds: *mut SystemPollFd, n: u32, timeout: c_int) -> c_int;
    #[link_name = "socket"]
    fn ws_socket(af: c_int, kind: c_int, protocol: c_int) -> usize;
    #[link_name = "bind"]
    fn ws_bind(s: usize, addr: *const u8, len: u32) -> c_int;
    #[link_name = "connect"]
    fn ws_connect(s: usize, addr: *const u8, len: u32) -> c_int;
    #[link_name = "getsockname"]
    fn ws_name(s: usize, addr: *mut u8, len: *mut u32) -> c_int;
    #[link_name = "listen"]
    fn ws_listen(s: usize, backlog: c_int) -> c_int;
    #[link_name = "accept"]
    fn ws_accept(s: usize, addr: *mut u8, len: *mut u32) -> usize;
    #[link_name = "send"]
    fn ws_send(s: usize, buf: *const c_void, len: c_int, flags: c_int) -> c_int;
    #[link_name = "recv"]
    fn ws_recv(s: usize, buf: *mut c_void, len: c_int, flags: c_int) -> c_int;
    fn closesocket(s: usize) -> c_int;
    fn ioctlsocket(s: usize, cmd: i32, arg: *mut u32) -> c_int;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> Handle;
    fn CloseHandle(h: Handle) -> i32;
    fn SetHandleInformation(h: Handle, mask: u32, flags: u32) -> i32;
    fn CreateThread(
        attr: *const c_void,
        stack: usize,
        f: extern "C" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> Handle;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        attr: *mut c_void,
        how: u32,
        flags: u32,
        like: Handle,
    ) -> Handle;
    fn WriteFile(h: Handle, buf: *const u8, n: u32, wrote: *mut u32, overlapped: *mut c_void) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CreateDirectoryW(name: *const u16, security: *mut c_void) -> i32;
    fn GetEnvironmentVariableW(name: *const u16, to: *mut u16, room: u32) -> u32;
    fn WideCharToMultiByte(
        page: u32,
        flags: u32,
        from: *const u16,
        n: c_int,
        to: *mut u8,
        room: c_int,
        none: *const u8,
        used: *mut i32,
    ) -> c_int;
    fn MultiByteToWideChar(page: u32, flags: u32, from: *const u8, n: c_int, to: *mut u16, room: c_int) -> c_int;
    fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    fn ExitProcess(code: u32) -> !;
    fn ReadProcessMemory(process: Handle, at: *const c_void, to: *mut c_void, n: usize, read: *mut usize) -> i32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn GetModuleHandleExW(flags: u32, at: *const c_void, module: *mut Handle) -> i32;
    fn GetModuleFileNameA(module: Handle, to: *mut u8, room: u32) -> u32;
    fn PssCaptureSnapshot(process: Handle, flags: u32, context: u32, snapshot: *mut Handle) -> u32;
    fn PssQuerySnapshot(snapshot: Handle, what: c_int, to: *mut c_void, len: u32) -> u32;
    fn PssFreeSnapshot(process: Handle, snapshot: Handle) -> u32;
}

const UTF8: u32 = 65001;

/// As `poll` has it; a descriptor of -1 is left out.
#[derive(Clone, Copy)]
pub struct PollFd {
    pub fd: c_int,
    pub events: i16,
    pub revents: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SystemPollFd {
    sock: usize,
    events: i16,
    revents: i16,
}

/// POLLRDNORM, which stands for `POLLIN`.
pub const POLLIN: i16 = 0x100;
pub const NONBLOCK: c_int = 1;

/// # Safety
/// `fds` holds `n` entries.
pub unsafe fn poll(fds: *mut PollFd, n: usize, timeout: c_int) -> c_int {
    const MOST: usize = 16;
    let mut all = [SystemPollFd { sock: 0, events: 0, revents: 0 }; MOST];
    let mut count = 0;
    // SAFETY: guaranteed by the caller; `all` has room for `count`.
    unsafe {
        let fds = core::slice::from_raw_parts_mut(fds, n.min(MOST));
        for f in fds.iter_mut() {
            f.revents = 0;
            if f.fd >= 0 {
                all[count] = SystemPollFd { sock: f.fd as usize, events: f.events, revents: 0 };
                count += 1;
            }
        }
        let r = WSAPoll(all.as_mut_ptr(), count as u32, timeout);
        if r > 0 {
            for (f, s) in fds.iter_mut().filter(|f| f.fd >= 0).zip(&all) {
                f.revents = s.revents;
            }
        } else if r < 0 {
            // Not again at once: nothing here mends by itself.
            sys::pause(10_000_000);
        }
        r
    }
}

/// A socket that is its own other end: what is written to the second can be
/// read from the first, which is the same.
///
/// # Safety
/// `fds` holds two.
pub unsafe fn pipe(fds: *mut c_int) -> c_int {
    crate::net::start_winsock();
    // SAFETY: `addr` is a `sockaddr_in` of 127.0.0.1, whose port the system
    // gives.
    unsafe {
        let s = ws_socket(2, 2, 0);
        if s == !0 {
            return -1;
        }
        let mut addr = [0u8; 16];
        addr[0] = 2;
        addr[4..8].copy_from_slice(&[127, 0, 0, 1]);
        let mut len = 16;
        if ws_bind(s, addr.as_ptr(), 16) != 0
            || ws_name(s, addr.as_mut_ptr(), &mut len) != 0
            || ws_connect(s, addr.as_ptr(), 16) != 0
        {
            closesocket(s);
            return -1;
        }
        fds.write(s as c_int);
        fds.add(1).write(s as c_int);
    }
    0
}

/// `F_SETFD` (2): the programs this one starts do not get it; `F_SETFL`
/// (4): it waits for nothing.
///
/// # Safety
/// `fd` is an open socket.
pub unsafe fn fcntl(fd: c_int, what: c_int, _: c_int) -> c_int {
    let mut on = 1u32;
    // SAFETY: guaranteed by the caller; FIONBIO takes a number.
    unsafe {
        if what == 2 {
            SetHandleInformation(fd as usize as Handle, 1, 0)
        } else {
            ioctlsocket(fd as usize, 0x8004_667e_u32 as i32, &mut on)
        }
    }
}

/// # Safety
/// `buf` is writable for `n` bytes.
pub unsafe fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize {
    // SAFETY: guaranteed by the caller.
    if fd < 0 { -1 } else { unsafe { ws_recv(fd as usize, buf, n.min(1 << 30) as c_int, 0) as isize } }
}

/// # Safety
/// `buf` is readable for `n` bytes.
pub unsafe fn write(fd: c_int, buf: *const c_void, n: usize) -> isize {
    // SAFETY: guaranteed by the caller.
    if fd < 0 { -1 } else { unsafe { ws_send(fd as usize, buf, n.min(1 << 30) as c_int, 0) as isize } }
}

/// # Safety
/// `fd` is an open socket, used no more.
pub unsafe fn close(fd: c_int) -> c_int {
    // SAFETY: guaranteed by the caller.
    unsafe { closesocket(fd as usize) }
}

/// # Safety
/// None.
pub unsafe fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int {
    // SAFETY: Winsock has started; its error is all ones.
    unsafe { ws_socket(domain, kind, protocol) as c_int }
}

/// # Safety
/// `addr` is an address of `len` bytes.
pub unsafe fn bind(fd: c_int, addr: *const c_void, len: u32) -> c_int {
    // SAFETY: guaranteed by the caller.
    unsafe { ws_bind(fd as usize, addr.cast(), len) }
}

/// # Safety
/// `fd` is an open socket.
pub unsafe fn listen(fd: c_int, backlog: c_int) -> c_int {
    // SAFETY: guaranteed by the caller.
    unsafe { ws_listen(fd as usize, backlog) }
}

/// # Safety
/// `fd` is a socket that listens; the address is not asked for.
pub unsafe fn accept(fd: c_int, _: *mut c_void, _: *mut u32) -> c_int {
    // SAFETY: guaranteed by the caller.
    unsafe { ws_accept(fd as usize, core::ptr::null_mut(), core::ptr::null_mut()) as c_int }
}

/// No signal ends a call early.
pub fn interrupted() -> bool {
    false
}

/// # Safety
/// As for the system's.
pub unsafe fn pthread_create(
    t: *mut usize,
    _: *const c_void,
    f: extern "C" fn(*mut c_void) -> *mut c_void,
    arg: *mut c_void,
) -> c_int {
    // SAFETY: guaranteed by the caller. Windows has one way to call, and
    // the low half of what `f` gives is the thread's status.
    unsafe {
        let h = CreateThread(core::ptr::null(), 0, f, arg, 0, core::ptr::null_mut());
        if h.is_null() {
            return -1;
        }
        t.write(h as usize);
        0
    }
}

/// # Safety
/// `t` came from `pthread_create`.
pub unsafe fn pthread_detach(t: usize) -> c_int {
    // SAFETY: guaranteed by the caller.
    unsafe { CloseHandle(t as Handle) }
}

/// # Safety
/// None.
pub unsafe fn getpid() -> c_int {
    // SAFETY: always safe to call.
    unsafe { GetCurrentProcessId() as c_int }
}

/// # Safety
/// `name` is a C string.
pub unsafe fn unsetenv(name: *const c_char) -> c_int {
    unsafe extern "C" {
        fn _putenv_s(name: *const c_char, value: *const c_char) -> c_int;
    }
    // SAFETY: C strings; an empty value removes the variable.
    unsafe { _putenv_s(name, c"".as_ptr()) }
}

/// What runs when the program ends.
static AT_EXIT: [AtomicPtr<()>; 4] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 4];

/// # Safety
/// `f` lives as long as the program.
pub unsafe fn atexit(f: extern "C" fn()) -> c_int {
    mod c {
        unsafe extern "C" {
            pub fn atexit(f: extern "C" fn()) -> core::ffi::c_int;
        }
    }
    for to in &AT_EXIT {
        let free = core::ptr::null_mut();
        if to.compare_exchange(free, f as *mut (), Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            break;
        }
    }
    // SAFETY: guaranteed by the caller.
    unsafe { c::atexit(f) }
}

/// The runtime ends the program, and the C library does not hear of it.
pub fn leaving() {
    for f in &AT_EXIT {
        let f = f.swap(core::ptr::null_mut(), Ordering::SeqCst);
        if !f.is_null() {
            // SAFETY: only `atexit` stores here.
            unsafe { core::mem::transmute::<*mut (), extern "C" fn()>(f)() };
        }
    }
}

/// What is called when the console asks the program to end.
static ON_END: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Call `handler` with `sig` (2 for an interrupt) when the console asks the
/// program to end, unless the program listens for that itself: what listens
/// last is asked first.
pub fn handle_free(_: c_int, handler: unsafe extern "C" fn(c_int, *const u8, *const u8)) -> bool {
    if ON_END.swap(handler as *mut (), Ordering::SeqCst).is_null() {
        // SAFETY: a handler that lives as long as the program.
        unsafe { SetConsoleCtrlHandler(Some(on_console), 1) };
    }
    true
}

unsafe extern "system" fn on_console(kind: u32) -> i32 {
    let handler = ON_END.load(Ordering::SeqCst);
    if handler.is_null() {
        return 0;
    }
    // CTRL_C_EVENT and CTRL_BREAK_EVENT are 0 and 1; the others say that the
    // console closes or the system ends.
    let sig = if kind <= 1 { 2 } else { 1 };
    // SAFETY: only `handle_free` stores here. What it is given of the
    // signal is not read.
    unsafe {
        let handler = core::mem::transmute::<*mut (), unsafe extern "C" fn(c_int, *const u8, *const u8)>(handler);
        handler(sig, core::ptr::null(), core::ptr::null());
    }
    while kind > 1 {
        // The system ends the program when this returns.
        sys::pause(999_000_000);
    }
    1
}

/// End the program as the console would have.
pub fn again(_: c_int) {
    // SAFETY: always safe to call. STATUS_CONTROL_C_EXIT.
    unsafe { ExitProcess(0xC000_013A) }
}

/// A file's name, for the system, with a zero at its end.
struct Wide([u16; 512]);

impl Wide {
    fn new(name: &[u8]) -> Wide {
        let mut w = Wide([0; 512]);
        // SAFETY: `w` has room for what is said, and its last stays zero.
        unsafe { MultiByteToWideChar(UTF8, 0, name.as_ptr(), name.len() as c_int, w.0.as_mut_ptr(), 511) };
        w
    }

    /// # Safety
    /// `name` is a C string.
    unsafe fn from_c(name: *const c_char) -> Wide {
        // SAFETY: guaranteed by the caller.
        Wide::new(unsafe { core::ffi::CStr::from_ptr(name) }.to_bytes())
    }
}

/// The directory of the sockets: `%LOCALAPPDATA%\dovy\run`, which Windows
/// keeps from the other users. Found once, before anything goes wrong.
pub fn folder() -> &'static [u8] {
    static LEN: AtomicUsize = AtomicUsize::new(0);
    static mut NAME: [u8; 400] = [0; 400];
    const TAIL: &[u8] = b"\\dovy\\run";
    // SAFETY: first called before any other thread runs Dovy code, as the
    // runtime starts, and written only then.
    unsafe {
        if LEN.load(Ordering::Acquire) == 0 {
            let name = &mut *(&raw mut NAME);
            let mut wide = [0u16; 300];
            let variable = Wide::new(b"LOCALAPPDATA");
            let n = GetEnvironmentVariableW(variable.0.as_ptr(), wide.as_mut_ptr(), 300) as usize;
            let n = if n < 300 { n } else { 0 };
            let to = name.as_mut_ptr();
            let room = (name.len() - TAIL.len()) as c_int;
            let none = core::ptr::null_mut();
            let n = WideCharToMultiByte(UTF8, 0, wide.as_ptr(), n as c_int, to, room, core::ptr::null(), none);
            let n = n.max(0) as usize;
            name[n..n + TAIL.len()].copy_from_slice(TAIL);
            LEN.store(n + TAIL.len(), Ordering::Release);
        }
        core::slice::from_raw_parts((&raw const NAME).cast(), LEN.load(Ordering::Relaxed))
    }
}

/// Make the directory and the one above it.
///
/// # Safety
/// `path` is a C string.
pub unsafe fn mkdir(path: *const c_char, _: u32) -> c_int {
    // SAFETY: guaranteed by the caller; names with a zero at their end.
    unsafe {
        let name = core::ffi::CStr::from_ptr(path).to_bytes();
        let above = name.iter().rposition(|b| *b == b'\\').unwrap_or(0);
        CreateDirectoryW(Wide::new(&name[..above]).0.as_ptr(), core::ptr::null_mut());
        CreateDirectoryW(Wide::new(name).0.as_ptr(), core::ptr::null_mut());
    }
    0
}

/// The directory's own rules hold for all in it.
///
/// # Safety
/// None.
pub unsafe fn chmod(_: *const c_char, _: u32) -> c_int {
    0
}

/// # Safety
/// `path` is a C string.
pub unsafe fn unlink(path: *const c_char) -> c_int {
    // SAFETY: guaranteed by the caller.
    unsafe { if DeleteFileW(Wide::from_c(path).0.as_ptr()) != 0 { 0 } else { -1 } }
}

/// A new file at `path` to write to, or -1.
///
/// # Safety
/// `path` is a C string.
pub unsafe fn open(path: *const c_char, _: c_int, _: c_int) -> c_int {
    // SAFETY: guaranteed by the caller. GENERIC_WRITE, CREATE_ALWAYS.
    let h = unsafe {
        let name = Wide::from_c(path);
        CreateFileW(name.0.as_ptr(), 0x4000_0000, 1, core::ptr::null_mut(), 2, 0x80, core::ptr::null_mut())
    };
    if h == INVALID { -1 } else { h as usize as c_int }
}

pub fn write_file(fd: i32, bytes: &[u8]) {
    let mut wrote = 0;
    // SAFETY: `bytes` is readable, and `fd` came from `open`.
    unsafe {
        WriteFile(fd as usize as Handle, bytes.as_ptr(), bytes.len() as u32, &mut wrote, core::ptr::null_mut());
    }
}

pub fn close_file(fd: i32) {
    // SAFETY: `fd` came from `open`, and is used no more.
    unsafe { CloseHandle(fd as usize as Handle) };
}

/// The library that holds `pc`, by its file's name; empty for the program
/// itself, whose own functions have no names here.
pub fn symbol(pc: usize) -> &'static [u8] {
    static mut NAME: [u8; 512] = [0; 512];
    let mut module = core::ptr::null_mut();
    // SAFETY: the module is found by an address in it, and not kept. Only
    // the diagnostics thread asks, and has done with a name before the next.
    unsafe {
        let program = {
            let mut own = core::ptr::null_mut();
            GetModuleHandleExW(0x6, symbol as *const c_void, &mut own);
            own
        };
        if GetModuleHandleExW(0x6, pc as *const c_void, &mut module) == 0 || module == program {
            return b"";
        }
        let name = &mut *(&raw mut NAME);
        let n = (GetModuleFileNameA(module, name.as_mut_ptr(), name.len() as u32) as usize).min(name.len());
        let from = name[..n].iter().rposition(|b| *b == b'\\').map_or(0, |i| i + 1);
        &name[from..n]
    }
}

/// The word at `a`, or none when nothing is there.
pub fn word_at(a: usize) -> Option<usize> {
    let (mut word, mut n) = (0usize, 0);
    // SAFETY: the system checks the address; `word` is writable.
    unsafe {
        ReadProcessMemory(GetCurrentProcess(), a as *const c_void, (&raw mut word).cast(), 8, &mut n) != 0 && n == 8
    }
    .then_some(word)
}

/// The memory of a copy of this process, read a page at a time and kept.
struct Copy {
    process: Handle,
    /// For each place, the number of the page that is in it, and the pages.
    pages: *mut usize,
    bytes: *mut u8,
}

const PAGE: usize = 4096;
/// How many pages are kept: 4 MiB.
const PLACES: usize = 1024;
/// In place of a page's number with its lowest bit: nothing is there.
const ABSENT: usize = 1 << 63;

impl Copy {
    fn page(&mut self, page: usize) -> Option<*const u8> {
        let place = (page ^ page >> 10) % PLACES;
        // SAFETY: `place` is one of the places, each with room for a page.
        unsafe {
            let (number, to) = (self.pages.add(place), self.bytes.add(place * PAGE));
            if *number & !ABSENT != page + 1 {
                let mut n = 0;
                let at = (page * PAGE) as *const c_void;
                let ok = ReadProcessMemory(self.process, at, to.cast(), PAGE, &mut n) != 0 && n == PAGE;
                *number = page + 1 | if ok { 0 } else { ABSENT };
            }
            (*number & ABSENT == 0).then_some(to.cast_const())
        }
    }
}

impl crate::heap::Memory for Copy {
    fn read(&mut self, at: usize, to: &mut [u8]) -> bool {
        if at.checked_add(to.len()).is_none_or(|end| end >= 1 << 47) {
            return false;
        }
        let mut done = 0;
        while done < to.len() {
            let from = at + done;
            let n = (PAGE - from % PAGE).min(to.len() - done);
            let Some(page) = self.page(from / PAGE) else { return false };
            // SAFETY: `n` bytes that lie in the page, and in `to`.
            unsafe { core::ptr::copy_nonoverlapping(page.add(from % PAGE), to.as_mut_ptr().add(done), n) };
            done += n;
        }
        true
    }
}

/// Have the system copy this process, whose memory both share until one
/// writes, and read the heap from the copy, which runs nothing.
pub fn with_copy(roots: &crate::heap::Roots, out: &mut Text) {
    /// PSS_CAPTURE_VA_CLONE and PSS_QUERY_VA_CLONE_INFORMATION.
    const CLONE: u32 = 1;
    const CLONE_INFORMATION: c_int = 1;
    let (mut snapshot, mut process): (Handle, Handle) = (core::ptr::null_mut(), core::ptr::null_mut());
    // SAFETY: both handles are writable; the calls are about this process.
    let made =
        crate::watch::with_blocks(|| unsafe { PssCaptureSnapshot(GetCurrentProcess(), CLONE, 0, &mut snapshot) == 0 });
    // SAFETY: the snapshot just made, whose clone is given as a handle.
    unsafe {
        if !made || PssQuerySnapshot(snapshot, CLONE_INFORMATION, (&raw mut process).cast(), 8) != 0 {
            if made {
                PssFreeSnapshot(GetCurrentProcess(), snapshot);
            }
            out.push(b"!the system makes no copy of the program\n");
            return;
        }
        let pages = sys::alloc(PLACES * 8).cast::<usize>();
        let bytes = sys::alloc(PLACES * PAGE);
        if pages.is_null() || bytes.is_null() {
            out.push(b"!there is no memory to read the heap with\n");
        } else {
            core::ptr::write_bytes(pages, 0, PLACES);
            crate::heap::snapshot(&mut Copy { process, pages, bytes }, roots, out);
        }
        for p in [pages.cast(), bytes] {
            if !p.is_null() {
                sys::dealloc(p);
            }
        }
        TerminateProcess(process, 0);
        PssFreeSnapshot(GetCurrentProcess(), snapshot);
    }
}
