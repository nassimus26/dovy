// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The system of a program built for `wasm32-wasi` (chapter 23.5): WASI
//! preview 1, which every host of WebAssembly programs offers. `host.rs`
//! asks it for the clock, the console and sleep; `run` here answers the
//! `fs` package's calls (`dovy_runtime`: `fs.rs`, whose numbers and
//! answers these are).
//!
//! A program sees only the directories its host opened for it. A path is
//! looked up in the one whose name it starts with, a relative one from the
//! root or from `.`, as in every program for WASI.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

#[repr(C)]
struct Slice {
    at: *const u8,
    len: usize,
}

#[link(wasm_import_module = "wasi_snapshot_preview1")]
unsafe extern "C" {
    fn fd_write(fd: i32, from: *const Slice, count: usize, done: *mut usize) -> i32;
    fn fd_read(fd: i32, to: *const Slice, count: usize, done: *mut usize) -> i32;
    fn fd_pwrite(fd: i32, from: *const Slice, count: usize, offset: u64, done: *mut usize) -> i32;
    fn fd_pread(fd: i32, to: *const Slice, count: usize, offset: u64, done: *mut usize) -> i32;
    fn fd_close(fd: i32) -> i32;
    fn fd_sync(fd: i32) -> i32;
    fn fd_datasync(fd: i32) -> i32;
    fn fd_allocate(fd: i32, offset: u64, len: u64) -> i32;
    fn fd_filestat_get(fd: i32, to: *mut Stat) -> i32;
    fn fd_filestat_set_size(fd: i32, size: u64) -> i32;
    fn fd_fdstat_get(fd: i32, to: *mut [u64; 3]) -> i32;
    fn fd_readdir(fd: i32, to: *mut u8, len: usize, from: u64, done: *mut usize) -> i32;
    fn fd_prestat_get(fd: i32, to: *mut [u32; 2]) -> i32;
    fn fd_prestat_dir_name(fd: i32, to: *mut u8, len: usize) -> i32;
    fn path_open(
        dir: i32,
        follow: i32,
        path: *const u8,
        len: usize,
        how: i32,
        rights: u64,
        inherited: u64,
        flags: i32,
        fd: *mut i32,
    ) -> i32;
    fn path_filestat_get(dir: i32, follow: i32, path: *const u8, len: usize, to: *mut Stat) -> i32;
    fn path_create_directory(dir: i32, path: *const u8, len: usize) -> i32;
    fn path_remove_directory(dir: i32, path: *const u8, len: usize) -> i32;
    fn path_unlink_file(dir: i32, path: *const u8, len: usize) -> i32;
    fn path_rename(dir: i32, path: *const u8, len: usize, to: i32, new: *const u8, new_len: usize) -> i32;
    fn path_symlink(target: *const u8, target_len: usize, dir: i32, path: *const u8, len: usize) -> i32;
    fn path_readlink(dir: i32, path: *const u8, len: usize, to: *mut u8, room: usize, done: *mut usize) -> i32;
    fn args_sizes_get(count: *mut usize, bytes: *mut usize) -> i32;
    fn args_get(at: *mut *const u8, bytes: *mut u8) -> i32;
    fn environ_sizes_get(count: *mut usize, bytes: *mut usize) -> i32;
    fn environ_get(at: *mut *const u8, bytes: *mut u8) -> i32;
    fn clock_time_get(clock: i32, precision: u64, to: *mut u64) -> i32;
    fn random_get(to: *mut u8, len: usize) -> i32;
    fn poll_oneoff(asked: *const Asked, events: *mut [u64; 4], count: usize, done: *mut usize) -> i32;
    fn proc_exit(status: i32) -> !;
}

/// A subscription to a clock (`poll_oneoff`): its kind is 0.
#[repr(C)]
struct Asked {
    user: u64,
    kind: u64,
    clock: u64,
    until: u64,
    precision: u64,
    flags: u64,
}

#[repr(C)]
#[derive(Default)]
struct Stat {
    device: u64,
    inode: u64,
    kind: u64,
    links: u64,
    size: u64,
    read: u64,
    modified: u64,
    changed: u64,
}

// ----------------------------------------------------------- what `host` asks

const MONOTONIC: i32 = 1;

/// Nanoseconds: `clock` 0 since 1970, 1 on a clock that goes forward.
pub fn clock(clock: i32) -> u64 {
    let mut t = 0;
    // SAFETY: writes `t`.
    unsafe { clock_time_get(clock, 1, &mut t) };
    t
}

pub fn write(fd: i32, mut text: &[u8]) {
    while !text.is_empty() {
        match write_some(fd, text, None) {
            Ok(n) => text = &text[n..],
            // There is nobody to tell.
            Err(_) => return,
        }
    }
}

pub fn exit(status: i32) -> ! {
    dovy_wasi_end();
    // SAFETY: ends the program.
    unsafe { proc_exit(status) }
}

pub fn random(to: &mut [u8]) {
    // SAFETY: writes within `to`.
    if unsafe { random_get(to.as_mut_ptr(), to.len()) } != 0 {
        // Keys are made of them: never go on with none.
        crate::fail::fail_plain(b"the system gives no random bytes");
    }
}

/// Stop the whole program until the monotonic clock shows `at`.
pub fn sleep_until(at: u64) {
    let now = clock(MONOTONIC);
    if at <= now {
        return;
    }
    // A length, which every host knows: Node's never wakes from a time.
    let asked = Asked { user: 0, kind: 0, clock: MONOTONIC as u64, until: at - now, precision: 1000, flags: 0 };
    let (mut events, mut done) = ([0; 4], 0);
    // SAFETY: one subscription and room for its event.
    if unsafe { poll_oneoff(&asked, &mut events, 1, &mut done) } != 0 {
        // A host without it: look at the clock until then.
        while clock(MONOTONIC) < at {}
    }
}

/// The host's arguments, or its environment, as texts.
fn strings(
    sizes: unsafe extern "C" fn(*mut usize, *mut usize) -> i32,
    get: unsafe extern "C" fn(*mut *const u8, *mut u8) -> i32,
) -> Vec<Vec<u8>> {
    let (mut count, mut len) = (0, 0);
    // SAFETY: `get` fills what `sizes` says.
    unsafe {
        if sizes(&mut count, &mut len) != 0 || count == 0 {
            return Vec::new();
        }
        let (mut at, mut bytes) = (alloc::vec![core::ptr::null(); count], alloc::vec![0u8; len]);
        if get(at.as_mut_ptr(), bytes.as_mut_ptr()) != 0 {
            return Vec::new();
        }
        at.iter().map(|&p| core::ffi::CStr::from_ptr(p.cast()).to_bytes().to_vec()).collect()
    }
}

pub fn args() -> Vec<Vec<u8>> {
    strings(args_sizes_get, args_get)
}

pub fn env(name: &[u8]) -> Option<Vec<u8>> {
    strings(environ_sizes_get, environ_get)
        .into_iter()
        .find_map(|v| Some(v.strip_prefix(name)?.strip_prefix(b"=")?.to_vec()))
}

/// The next line of the standard input, without its end.
pub fn line() -> Option<Vec<u8>> {
    let (mut out, mut b) = (Vec::new(), [0u8]);
    // A byte at a time: what follows the line is for the next reader, who
    // may be `fs.stdin()`.
    while matches!(read_some(0, b.as_mut_ptr(), 1, None), Ok(1)) {
        if b[0] == b'\n' {
            return Some(out);
        }
        out.push(b[0]);
    }
    if out.is_empty() { None } else { Some(out) }
}

// ------------------------------------------------------------------- failures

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

/// WASI's numbers of failures.
const EXIST: i32 = 20;
const INTERRUPTED: i32 = 27;

type Answer<T = ()> = Result<T, i64>;

/// The status of WASI's failure `e`, with the number Linux gives it.
fn failed(e: i32) -> i64 {
    let (kind, number) = match e {
        2 => (PERMISSION_DENIED, 13),
        63 => (PERMISSION_DENIED, 1),
        // Outside what the host opened, or not allowed there.
        76 => (PERMISSION_DENIED, 1),
        69 => (OTHER, 30),
        44 => (NOT_FOUND, 2),
        EXIST => (ALREADY_EXISTS, 17),
        54 => (NOT_A_DIRECTORY, 20),
        31 => (IS_A_DIRECTORY, 21),
        55 => (DIRECTORY_NOT_EMPTY, 39),
        52 | 58 => (UNSUPPORTED, 95),
        8 => (OTHER, 9),
        22 => (OTHER, 27),
        28 => (OTHER, 22),
        29 => (OTHER, 5),
        32 => (OTHER, 40),
        33 => (OTHER, 24),
        37 => (OTHER, 36),
        51 => (OTHER, 28),
        64 => (OTHER, 32),
        75 => (OTHER, 18),
        e => (OTHER, e),
    };
    kind * 10000 + number as i64
}

fn check(e: i32) -> Answer {
    if e == 0 { Ok(()) } else { Err(failed(e)) }
}

// ---------------------------------------------------------------------- files

fn read_some(fd: i32, to: *mut u8, len: usize, at: Option<u64>) -> Answer<usize> {
    let (s, mut n) = (Slice { at: to, len }, 0);
    loop {
        // SAFETY: the callers give room for `len` bytes.
        let e = unsafe {
            match at {
                None => fd_read(fd, &s, 1, &mut n),
                Some(at) => fd_pread(fd, &s, 1, at, &mut n),
            }
        };
        if e != INTERRUPTED {
            return check(e).map(|()| n);
        }
    }
}

fn write_some(fd: i32, from: &[u8], at: Option<u64>) -> Answer<usize> {
    let (s, mut n) = (Slice { at: from.as_ptr(), len: from.len() }, 0);
    loop {
        // SAFETY: reads `from`.
        let e = unsafe {
            match at {
                None => fd_write(fd, &s, 1, &mut n),
                Some(at) => fd_pwrite(fd, &s, 1, at, &mut n),
            }
        };
        if e != INTERRUPTED {
            return check(e).map(|()| n);
        }
    }
}

fn write_all(fd: i32, from: &[u8], at: Option<u64>) -> Answer {
    let mut done = 0;
    while done < from.len() {
        done += write_some(fd, &from[done..], at.map(|a| a + done as u64))?;
    }
    Ok(())
}

/// Read up to `max` bytes into `out`, and for a text the rest of a letter
/// cut at the end. The standard input gives what has arrived when `few`.
fn read_all(fd: i32, max: usize, mut at: Option<u64>, text: bool, few: bool, out: &mut Vec<u8>) -> Answer {
    let mut want = max;
    while out.len() < want {
        let room = (want - out.len()).min(1 << 16);
        out.reserve(room);
        // SAFETY: the vector has room for `room` more bytes, and `n` of
        // them are written.
        let n = unsafe {
            let n = read_some(fd, out.as_mut_ptr().add(out.len()), room, at)?;
            out.set_len(out.len() + n);
            n
        };
        if n == 0 {
            break;
        }
        at = at.map(|a| a + n as u64);
        if !text && few {
            break;
        }
        if text && (few || out.len() == want) {
            let more = missing_tail(out);
            if more == 0 {
                break;
            }
            want = out.len() + more;
        }
    }
    Ok(())
}

/// How many more bytes the letter cut at the end of `bytes` needs.
fn missing_tail(bytes: &[u8]) -> usize {
    match core::str::from_utf8(bytes) {
        Err(e) if e.error_len().is_none() => {
            let cut = &bytes[e.valid_up_to()..];
            let width = if cut[0] >= 0xF0 {
                4
            } else if cut[0] >= 0xE0 {
                3
            } else {
                2
            };
            width - cut.len()
        }
        _ => 0,
    }
}

/// The directories the host opened: their descriptors and names, without
/// what [`plain`] takes away.
fn opened() -> &'static [(i32, Vec<u8>)] {
    static mut OPENED: Option<Vec<(i32, Vec<u8>)>> = None;
    // SAFETY: one thread; written once.
    unsafe {
        let all = &mut *(&raw mut OPENED);
        all.get_or_insert_with(|| {
            let mut out = Vec::new();
            for fd in 3.. {
                let mut stat = [0u32; 2];
                if fd_prestat_get(fd, &mut stat) != 0 {
                    break;
                }
                let mut name = alloc::vec![0u8; stat[1] as usize];
                if stat[0] == 0 && fd_prestat_dir_name(fd, name.as_mut_ptr(), name.len()) == 0 {
                    while name.last().is_some_and(|b| matches!(b, 0 | b'/')) {
                        name.pop();
                    }
                    out.push((fd, plain(&name).to_vec()));
                }
            }
            out
        })
    }
}

/// `path` without what says that it starts at the root, or here.
fn plain(mut path: &[u8]) -> &[u8] {
    loop {
        path = match path {
            [b'/', rest @ ..] | [b'.', b'/', rest @ ..] => rest,
            b"." => b"",
            _ => return path,
        };
    }
}

/// The opened directory `path` is in, and the path from there.
fn place(path: &[u8]) -> Answer<(i32, &[u8])> {
    if path.is_empty() {
        return Err(NOT_FOUND * 10000 + 2);
    }
    let path = plain(path);
    let mut best: Option<(usize, i32, &[u8])> = None;
    for (fd, name) in opened() {
        let Some(rest) = path.strip_prefix(&name[..]) else { continue };
        let whole = name.is_empty() || rest.is_empty() || rest[0] == b'/';
        if whole && best.is_none_or(|b| name.len() >= b.0) {
            best = Some((name.len(), *fd, rest));
        }
    }
    // The host opened nothing that holds it.
    let (_, fd, rest) = best.ok_or(PERMISSION_DENIED * 10000 + 1)?;
    let rest = plain(rest);
    Ok((fd, if rest.is_empty() { b"." } else { rest }))
}

const CREATE: i32 = 1;
const DIRECTORY: i32 = 2;
const NEW: i32 = 4;
const TRUNCATE: i32 = 8;
const AT_END: i32 = 1;

/// What a descriptor may be used for: read (with seek, tell, the size and
/// a directory's names), and write (with sync, allocate and set size).
const MAY_READ: u64 = 1 << 1 | 1 << 2 | 1 << 5 | 1 << 21;
const MAY_LIST: u64 = 1 << 14 | 1 << 21;
const MAY_WRITE: u64 = 1 << 6 | 1 << 2 | 1 << 5 | 1 | 1 << 4 | 1 << 8 | 1 << 21 | 1 << 22;

fn open(path: &[u8], how: i32, rights: u64, flags: i32) -> Answer<i32> {
    let (dir, path) = place(path)?;
    let mut fd = -1;
    // SAFETY: reads `path`, writes `fd`.
    check(unsafe { path_open(dir, 1, path.as_ptr(), path.len(), how, rights, 0, flags, &mut fd) })?;
    Ok(fd)
}

fn close(fd: i32) -> Answer {
    // SAFETY: closes a descriptor.
    check(unsafe { fd_close(fd) })
}

/// Do `f` with an open file, and close it.
fn with(fd: Answer<i32>, f: impl FnOnce(i32) -> Answer) -> Answer {
    let fd = fd?;
    let r = f(fd);
    let closed = close(fd);
    r.and(closed)
}

fn stat(path: &[u8], follow: bool) -> Answer<Stat> {
    let (dir, path) = place(path)?;
    let mut s = Stat::default();
    // SAFETY: reads `path`, writes `s`.
    check(unsafe { path_filestat_get(dir, follow as i32, path.as_ptr(), path.len(), &mut s) })?;
    Ok(s)
}

fn stat_open(fd: i32) -> Answer<Stat> {
    let mut s = Stat::default();
    // SAFETY: writes `s`.
    check(unsafe { fd_filestat_get(fd, &mut s) })?;
    Ok(s)
}

impl Stat {
    fn letter(&self) -> char {
        match self.kind as u8 {
            3 => 'd',
            4 => 'f',
            7 => 'l',
            _ => 'o',
        }
    }
}

/// `op` on the place of one path.
fn at_path(path: &[u8], op: unsafe extern "C" fn(i32, *const u8, usize) -> i32) -> Answer {
    let (dir, path) = place(path)?;
    // SAFETY: reads `path`.
    check(unsafe { op(dir, path.as_ptr(), path.len()) })
}

fn names(fd: i32, out: &mut Vec<u8>) -> Answer {
    let mut buf = alloc::vec![0u8; 4096];
    let mut cookie = 0u64;
    loop {
        let mut used = 0;
        // SAFETY: writes within `buf`.
        check(unsafe { fd_readdir(fd, buf.as_mut_ptr(), buf.len(), cookie, &mut used) })?;
        // Each entry: the next one's cookie, the inode, the length of the
        // name, the kind, then the name.
        let (mut at, mut any) = (0, false);
        while at + 24 <= used {
            let word = |i: usize| u64::from_le_bytes(buf[at + i..at + i + 8].try_into().unwrap());
            let (next, len) = (word(0), word(16) as u32 as usize);
            let Some(name) = buf[..used].get(at + 24..at + 24 + len) else { break };
            if name != b"." && name != b".." {
                out.extend_from_slice(name);
                out.push(0);
            }
            (cookie, any) = (next, true);
            at += 24 + len;
        }
        if used < buf.len() {
            return Ok(());
        }
        if !any {
            // A name longer than the whole buffer.
            let twice = buf.len() * 2;
            buf.resize(twice, 0);
        }
    }
}

/// The numbers in `text`, separated by spaces; missing ones are -1.
fn numbers<const N: usize>(text: &[u8]) -> [i64; N] {
    let mut out = [-1; N];
    let words = text.split(|&b| b == b' ').filter(|w| !w.is_empty());
    for (to, w) in out.iter_mut().zip(words) {
        *to = core::str::from_utf8(w).ok().and_then(|w| w.parse().ok()).unwrap_or(-1);
    }
    out
}

/// The answer of operation `op` of the `fs` package, or its status.
/// `text`: what is read must be one.
pub fn run(op: i64, a: &[u8], b: &[u8], text: bool) -> Result<Vec<u8>, i64> {
    let mut out = Vec::new();
    answer(op, a, b, text, &mut out)?;
    if text && op < 40 && core::str::from_utf8(&out).is_err() {
        return Err(INVALID_DATA * 10000);
    }
    Ok(out)
}

fn answer(op: i64, a: &[u8], b: &[u8], text: bool, out: &mut Vec<u8>) -> Answer {
    let mut say = |s: core::fmt::Arguments<'_>| {
        let mut t = String::new();
        let _ = t.write_fmt(s);
        out.extend_from_slice(t.as_bytes());
        Ok(())
    };
    if a.contains(&0) {
        return Err(INVALID_DATA * 10000);
    }
    match op {
        // READ
        0 => with(open(a, 0, MAY_READ, 0), |fd| {
            read_all(fd, usize::MAX, None, false, false, out).map_err(|e| match stat_open(fd) {
                // Hosts disagree on the error of reading a directory.
                Ok(s) if s.letter() == 'd' => IS_A_DIRECTORY * 10000 + 21,
                _ => e,
            })
        }),
        // WRITE, APPEND
        1 => with(open(a, CREATE | TRUNCATE, MAY_WRITE, 0), |fd| write_all(fd, b, None)),
        2 => with(open(a, CREATE, MAY_WRITE, AT_END), |fd| write_all(fd, b, None)),
        // EXISTS
        3 => stat(a, true).map(|_| ()),
        // REMOVE
        4 => at_path(a, path_unlink_file),
        // CREATE_DIR: with `p`, each directory on the way first.
        5 => {
            if b.first() == Some(&b'p') {
                for i in (1..a.len()).filter(|&i| a[i] == b'/') {
                    let _ = at_path(&a[..i], path_create_directory);
                }
            }
            at_path(a, path_create_directory)
        }
        // LIST
        6 => with(open(a, DIRECTORY, MAY_LIST, 0), |fd| names(fd, out)),
        // RENAME
        7 => {
            let ((from, a), (to, b)) = (place(a)?, place(b)?);
            // SAFETY: reads the two paths.
            check(unsafe { path_rename(from, a.as_ptr(), a.len(), to, b.as_ptr(), b.len()) })
        }
        // INFO
        8 => match stat(a, true)? {
            s if s.letter() == 'd' => say(format_args!("d")),
            s => say(format_args!("f{}", s.size)),
        },
        // REMOVE_DIR
        9 => at_path(a, path_remove_directory),
        // OPEN
        10 => {
            let (how, rights, flags) = match b.first() {
                Some(b'r') => (0, MAY_READ, 0),
                Some(b'w') => (CREATE | TRUNCATE, MAY_WRITE, 0),
                Some(b'a') => (CREATE, MAY_WRITE, AT_END),
                Some(b'x') => (CREATE | NEW, MAY_WRITE, 0),
                _ => (CREATE, MAY_READ | MAY_WRITE, 0),
            };
            let fd = open(a, how, rights, flags)?;
            say(format_args!("{fd}"))
        }
        // SYNC_DIR: WASI has no such call; `rename` is all it promises.
        18 => stat(a, true).map(|_| ()),
        // READ_LINK
        20 => {
            let (dir, path) = place(a)?;
            let mut n = 0;
            out.resize(4096, 0);
            // SAFETY: reads `path`, writes within `out`.
            check(unsafe { path_readlink(dir, path.as_ptr(), path.len(), out.as_mut_ptr(), out.len(), &mut n) })?;
            out.truncate(n);
            Ok(())
        }
        // ENV
        21 => {
            out.extend(env(a).ok_or(NOT_FOUND * 10000)?);
            Ok(())
        }
        // STAT: WASI has no permissions; what the program could do is said.
        23 => {
            let s = stat(a, b.first() != Some(&b'l'))?;
            let (kind, mode) = (s.letter(), if s.letter() == 'd' { 0o700 } else { 0o600 });
            say(format_args!("{kind} {} {} {} {} {mode}", s.device, s.inode, s.size, s.modified))
        }
        // TERMINAL: a character device; WASI does not tell its size.
        27 => {
            let [fd] = numbers::<1>(a);
            let mut s = [0u64; 3];
            // SAFETY: writes `s`.
            if unsafe { fd_fdstat_get(fd as i32, &mut s) } != 0 || s[0] as u8 != 2 {
                return Err(NOT_FOUND * 10000);
            }
            say(format_args!("0 0"))
        }
        // CURRENT_DIR
        31 => say(format_args!("/")),
        // SYMLINK: after a first byte that only Windows needs.
        32 => {
            let target = b.get(1..).ok_or(INVALID_DATA * 10000)?;
            let (dir, path) = place(a)?;
            // SAFETY: reads both texts.
            check(unsafe { path_symlink(target.as_ptr(), target.len(), dir, path.as_ptr(), path.len()) })
        }
        11..=17 | 19 | 22 => on_open(op, a, b, text, out),
        // SAFETY: one thread.
        40..=53 => match unsafe { (&raw const NET).read_volatile() } {
            Some(net) => net(op, a, b, out),
            None => Err(UNSUPPORTED * 10000),
        },
        _ => Err(UNSUPPORTED * 10000),
    }
}

/// The operations on an open file.
fn on_open(op: i64, a: &[u8], b: &[u8], text: bool, out: &mut Vec<u8>) -> Answer {
    let [fd, x] = numbers::<2>(a);
    let Ok(fd) = i32::try_from(fd) else { return Err(OTHER * 10000 + 9) };
    match op {
        // CLOSE
        11 => close(fd),
        // READ_FD: `b` is the most to read; READ_AT: the offset and that.
        12 | 14 => {
            let [p, q] = numbers::<2>(b);
            let (at, max) = if op == 12 { (None, p) } else { (Some(p.max(0) as u64), q) };
            let few = if text { op == 12 } else { fd == 0 };
            read_all(fd, max.clamp(0, 16 << 20) as usize, at, text, few, out)
        }
        // WRITE_FD, WRITE_AT
        13 => write_all(fd, b, None),
        15 => write_all(fd, b, Some(x.max(0) as u64)),
        // SYNC, SYNC_DATA
        // SAFETY: a descriptor.
        16 => check(unsafe { fd_sync(fd) }),
        17 => check(unsafe { fd_datasync(fd) }),
        // SIZE
        19 => {
            let mut t = String::new();
            let _ = write!(t, "{}", stat_open(fd)?.size);
            out.extend_from_slice(t.as_bytes());
            Ok(())
        }
        // ALLOCATE: a host that cannot reserve still grows the file.
        _ => {
            let [length] = numbers::<1>(b);
            if x < 0 || length < 0 {
                return Err(OTHER * 10000 + 22);
            }
            // SAFETY: a descriptor.
            unsafe {
                if length == 0 || fd_allocate(fd, x as u64, length as u64) == 0 {
                    return Ok(());
                }
                let end = (x + length) as u64;
                if stat_open(fd)?.size >= end { Ok(()) } else { check(fd_filestat_set_size(fd, end)) }
            }
        }
    }
}

// ---------------------------------------------------------------------- start

unsafe extern "C" {
    /// The module's (`dovy_codegen_llvm`), which calls `dovy_rt_main`.
    fn main(argc: i32, argv: i32) -> i32;
}

unsafe extern "C" {
    /// What the program's C code, if it has some, asks to run before
    /// anything else: the linker writes it.
    fn __wasm_call_ctors();
}

/// Writes what C still holds of its output; none without C's library.
static mut C_END: Option<extern "C" fn()> = None;

/// Run `f` as the program ends (`wasi_c.c`).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_wasi_at_end(f: extern "C" fn()) {
    // SAFETY: one thread.
    unsafe { C_END = Some(f) }
}

/// Run what C left to run as the program ends. `turns.rs` of the compiler
/// knows by its name that nothing waits in it.
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn dovy_wasi_end() {
    // SAFETY: one thread; once, for C may end the program itself.
    if let Some(f) = unsafe { (*(&raw mut C_END)).take() } {
        f()
    }
}

/// What the host calls to run the program.
#[unsafe(no_mangle)]
pub extern "C" fn _start() {
    init();
    run_main();
}

/// Once, before any other code.
pub fn init() {
    // SAFETY: C's own start, which the linker made.
    unsafe { __wasm_call_ctors() };
    crate::dovy_web_init();
}

/// Run `main`, to its end.
pub fn run_main() {
    if dovy_wasi_turns() == 0 {
        return program();
    }
    let f = crate::fiber::main_fiber();
    dovy_wasi_resume(f);
    // The program is over when `main` is, whatever its tasks do.
    while crate::fiber::is_left(f) {
        // SAFETY: one thread.
        if turn() || wait_host(unsafe { ALARM }) {
            continue;
        }
        // SAFETY: one thread.
        match unsafe { ALARM } {
            Some(at) => sleep_until(at),
            None => crate::fail::fail_plain(crate::fiber::DEADLOCK),
        }
    }
}

/// The whole of the program, from its `main` to its end.
fn program() {
    // SAFETY: compiled code's own start, once.
    let status = unsafe { main(0, 0) };
    crate::fiber::release_scope();
    if env(b"DOVY_CHECK_LEAKS").is_some() {
        let live = crate::fiber::dovy_web_end();
        if live != 0 {
            let mut t = String::new();
            let _ = writeln!(t, "leak check: {live} block(s) not freed");
            write(2, t.as_bytes());
            exit(crate::FAILURE_STATUS);
        }
    }
    if status != 0 {
        exit(status);
    }
    dovy_wasi_end();
}

// ------------------------------------------------------------------- turns

// A program that starts tasks is rewritten once it is linked (`turns.rs` of
// the compiler): its functions can be left where they wait, and entered
// again there. These five are written then; as they are here, no function
// can. What they do here only keeps the compiler from making one of two, or
// from knowing what they give.

/// Whether fibers can leave the stack.
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn dovy_wasi_turns() -> i32 {
    core::hint::black_box(0)
}

/// Leave the stack, down to [`dovy_wasi_resume`]; comes back when that runs
/// the fiber again.
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn dovy_wasi_leave() {
    core::hint::black_box(0);
}

/// Set whether a fiber leaves (1), comes back (2) or neither (0): what it
/// was.
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn dovy_wasi_state(new: i32) -> i32 {
    core::hint::black_box(new)
}

/// Set where the functions left keep their locals: where it was.
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn dovy_wasi_frames(new: usize) -> usize {
    core::hint::black_box(new + 1)
}

/// Set the stack pointer: what it was.
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn dovy_wasi_stack(new: usize) -> usize {
    core::hint::black_box(new + 2)
}

/// A function found no room for its frame: the program ends, on the part of
/// the memory that `main` has for its stack.
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn dovy_wasi_overflow() {
    dovy_wasi_frames(0);
    dovy_wasi_stack(1 << 20);
    crate::fiber::overflow();
}

/// The room on the stack for what runs between the turns of fibers.
const LOOP: usize = 64 << 10;

/// Run the fiber `f`, from its start or from where it left, until it is
/// done or leaves. The functions it leaves keep their locals at the low end
/// of its stack, which grows from the high one.
#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn dovy_wasi_resume(f: *mut crate::fiber::Fiber) {
    let entry = crate::fiber::entry_of(f);
    // SAFETY: `f` lives until it is done; nothing else runs on its stack.
    unsafe {
        // A fiber that could not leave may be below this one.
        let below;
        let own = match crate::fiber::back_at(f) {
            Some((stack, frames)) => {
                dovy_wasi_state(2);
                below = dovy_wasi_frames(frames);
                dovy_wasi_stack(stack)
            }
            None => {
                let (stack, frames) = crate::fiber::fresh_at(f);
                below = dovy_wasi_frames(frames);
                if stack == 0 {
                    // `main` has the stack there is, but for the room above
                    // it that the loop needs while `main` is left.
                    let own = dovy_wasi_stack(0);
                    dovy_wasi_stack(own - LOOP);
                    own
                } else {
                    dovy_wasi_stack(stack)
                }
            }
        };
        match entry {
            Some(run) => run(f),
            None => program(),
        }
        let left = dovy_wasi_state(0) == 1;
        let stack = dovy_wasi_stack(own);
        let frames = dovy_wasi_frames(below);
        if left {
            crate::fiber::left_at(f, stack, frames);
        }
    }
}

/// The fibers that may go on, and the tasks to start (`true`), in turn.
static mut TURNS: VecDeque<(*mut crate::fiber::Fiber, bool)> = VecDeque::new();
/// When `dovy_web_tick` is to be called.
static mut ALARM: Option<u64> = None;

fn turns() -> &'static mut VecDeque<(*mut crate::fiber::Fiber, bool)> {
    // SAFETY: one thread, never held across a call.
    unsafe { &mut *(&raw mut TURNS) }
}

pub fn can_park() -> bool {
    dovy_wasi_turns() != 0 && crate::fiber::may_leave()
}

pub fn park() {
    dovy_wasi_leave();
}

pub fn wake(f: usize) {
    if dovy_wasi_turns() != 0 {
        turns().push_back((f as *mut _, false));
    }
}

pub fn start(f: usize) {
    if dovy_wasi_turns() != 0 {
        turns().push_back((f as *mut _, true));
    }
}

/// `f` went on without its turn.
pub fn forget(f: usize) {
    turns().retain(|t| t.0 as usize != f);
}

pub fn alarm(at: Option<u64>) {
    // SAFETY: one thread.
    unsafe { ALARM = at };
}

/// How a component waits for what its host says is ready, until a time;
/// none before something waits so. A program that is no component must not
/// ask its host for what that calls, hence by their addresses.
/// Read as volatile: a compiler that sees that only one function is ever put
/// here calls it directly, which links it into every program.
static mut POLL: Option<fn(Option<u64>)> = None;
/// The sockets of the `net` package, in a component that has them.
static mut NET: Option<Net> = None;
type Net = fn(i64, &[u8], &[u8], &mut Vec<u8>) -> Answer;
/// When the host was last asked, and how long until it is again while
/// fibers have turns to take.
static mut ASKED: u64 = 0;
const ASK: u64 = 200_000;

pub fn set_poll(f: fn(Option<u64>)) {
    // SAFETY: one thread.
    unsafe { POLL = Some(f) };
}

pub fn set_net(f: Net) {
    // SAFETY: one thread.
    unsafe { NET = Some(f) };
}

/// Wait for the host, until `at`; false when no fiber waits for it.
pub fn wait_host(at: Option<u64>) -> bool {
    // SAFETY: one thread.
    match unsafe { (&raw const POLL).read_volatile() } {
        Some(poll) if !crate::fiber::waited_for().is_empty() => {
            poll(at);
            true
        }
        _ => false,
    }
}

/// Run the next fiber whose turn it is; whether there was one.
pub fn turn() -> bool {
    // SAFETY: one thread; a fiber in `TURNS` lives.
    unsafe {
        if (&raw const POLL).read_volatile().is_some() && !turns().is_empty() {
            let now = clock(MONOTONIC);
            if now >= ASKED + ASK {
                ASKED = now;
                wait_host(Some(now));
            }
        }
        if ALARM.is_some_and(|at| clock(MONOTONIC) >= at) {
            ALARM = None;
            crate::fiber::dovy_web_tick();
        }
        let Some((f, new)) = turns().pop_front() else { return false };
        // A task may have run where it was waited for, and a fiber that could
        // not leave the stack goes on there.
        if if new { crate::fiber::dovy_web_begin(f) != 0 } else { crate::fiber::is_left(f) } {
            dovy_wasi_resume(f);
        }
        true
    }
}

// ------------------------------------------------------------ C's memory

// This target takes these from its C library, which is not linked; the
// page's target brings its own. The memory instructions do the copies.

#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe { core::ptr::copy(from, to, n) };
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe { core::ptr::copy(from, to, n) };
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut u8, byte: i32, n: usize) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe { core::ptr::write_bytes(to, byte as u8, n) };
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    // SAFETY: the caller's; the words may stand anywhere.
    unsafe {
        while i + 8 <= n && a.add(i).cast::<u64>().read_unaligned() == b.add(i).cast::<u64>().read_unaligned() {
            i += 8;
        }
        while i < n {
            // Volatile, or the compiler sees `memcmp` here and calls it.
            let (x, y) = (a.add(i).read_volatile(), b.add(i).read_volatile());
            if x != y {
                return x as i32 - y as i32;
            }
            i += 1;
        }
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn strlen(s: *const u8) -> usize {
    let mut n = 0;
    // SAFETY: the caller's; volatile for the same reason.
    while unsafe { s.add(n).read_volatile() } != 0 {
        n += 1;
    }
    n
}
