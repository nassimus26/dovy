// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A program that is a component (chapter 23.5) calls WASI 0.2, whose
//! functions are those of interfaces. The runtime, C's library and Rust's
//! call preview 1, whose functions are written here over those: the
//! compiler (`witcomponent.dovy`) gives a program `dovy_p1_fd_write` where
//! it asks for `fd_write`, those that it calls and no other.
//!
//! Values cross as the canonical ABI lays them out: a function whose result
//! is not one number writes it where its last argument says.

use crate::wasi::run_main;
use crate::{fiber, free};
use alloc::vec::Vec;

/// Room for the result of any function called here, read by offsets.
#[repr(C, align(8))]
pub struct Answer(pub [u8; 112]);

impl Answer {
    pub fn new() -> Answer {
        Answer([0; 112])
    }

    pub fn to(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }

    pub fn byte(&self, at: usize) -> u8 {
        self.0[at]
    }

    pub fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }

    pub fn long(&self, at: usize) -> u64 {
        self.word(at) as u64 | (self.word(at + 4) as u64) << 32
    }

    /// The bytes of a list or a text at `at`, which the host left for us.
    pub fn bytes(&self, at: usize) -> Bytes {
        Bytes { at: self.word(at) as usize, len: self.word(at + 4) as usize }
    }
}

/// Bytes that the host asked room for (`cabi_realloc`), freed with it.
pub struct Bytes {
    pub at: usize,
    pub len: usize,
}

impl Bytes {
    pub fn get(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: the host wrote `len` bytes there.
        unsafe { core::slice::from_raw_parts(self.at as *const u8, self.len) }
    }
}

impl Drop for Bytes {
    fn drop(&mut self) {
        if self.len > 0 {
            free(self.at);
        }
    }
}

macro_rules! interface {
    ($module:ident $name:literal $($link:literal fn $f:ident($($p:ident: $t:ty),*) $(-> $r:ty)?;)*) => {
        pub mod $module {
            #[link(wasm_import_module = $name)]
            unsafe extern "C" {
                $(#[link_name = $link] pub fn $f($($p: $t),*) $(-> $r)?;)*
            }
        }
    };
}

interface! { poll "wasi:io/poll@0.2.0"
    "poll" fn poll(at: *const i32, n: usize, to: *mut u8);
    "[resource-drop]pollable" fn drop(p: i32);
}

interface! { error "wasi:io/error@0.2.0"
    "[resource-drop]error" fn drop(e: i32);
}

interface! { streams "wasi:io/streams@0.2.0"
    "[method]input-stream.read" fn read(s: i32, n: u64, to: *mut u8);
    "[method]input-stream.blocking-read" fn blocking_read(s: i32, n: u64, to: *mut u8);
    "[method]input-stream.subscribe" fn input_subscribe(s: i32) -> i32;
    "[resource-drop]input-stream" fn drop_input(s: i32);
    "[method]output-stream.check-write" fn check_write(s: i32, to: *mut u8);
    "[method]output-stream.write" fn write(s: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]output-stream.blocking-write-and-flush" fn blocking_write(s: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]output-stream.subscribe" fn output_subscribe(s: i32) -> i32;
    "[resource-drop]output-stream" fn drop_output(s: i32);
}

interface! { monotonic "wasi:clocks/monotonic-clock@0.2.0"
    "now" fn now() -> u64;
    "subscribe-duration" fn after(nanos: u64) -> i32;
}

interface! { wall "wasi:clocks/wall-clock@0.2.0"
    "now" fn now(to: *mut u8);
}

interface! { random "wasi:random/random@0.2.0"
    "get-random-bytes" fn bytes(n: u64, to: *mut u8);
}

interface! { environment "wasi:cli/environment@0.2.0"
    "get-environment" fn all(to: *mut u8);
    "get-arguments" fn arguments(to: *mut u8);
}

interface! { cli_exit "wasi:cli/exit@0.2.0"
    "exit" fn exit(status: i32);
}

interface! { stdin "wasi:cli/stdin@0.2.0"
    "get-stdin" fn get() -> i32;
}

interface! { stdout "wasi:cli/stdout@0.2.0"
    "get-stdout" fn get() -> i32;
}

interface! { stderr "wasi:cli/stderr@0.2.0"
    "get-stderr" fn get() -> i32;
}

interface! { terminal_in "wasi:cli/terminal-stdin@0.2.0"
    "get-terminal-stdin" fn get(to: *mut u8);
}

interface! { terminal_out "wasi:cli/terminal-stdout@0.2.0"
    "get-terminal-stdout" fn get(to: *mut u8);
}

interface! { terminal_err "wasi:cli/terminal-stderr@0.2.0"
    "get-terminal-stderr" fn get(to: *mut u8);
}

interface! { terminal_input "wasi:cli/terminal-input@0.2.0"
    "[resource-drop]terminal-input" fn drop(t: i32);
}

interface! { terminal_output "wasi:cli/terminal-output@0.2.0"
    "[resource-drop]terminal-output" fn drop(t: i32);
}

interface! { preopens "wasi:filesystem/preopens@0.2.0"
    "get-directories" fn all(to: *mut u8);
}

interface! { files "wasi:filesystem/types@0.2.0"
    "[method]descriptor.append-via-stream" fn append(d: i32, to: *mut u8);
    "[method]descriptor.sync-data" fn sync_data(d: i32, to: *mut u8);
    "[method]descriptor.sync" fn sync(d: i32, to: *mut u8);
    "[method]descriptor.set-size" fn set_size(d: i32, size: u64, to: *mut u8);
    "[method]descriptor.set-times" fn set_times(
        d: i32, read: i32, rs: u64, rn: i32, modified: i32, ms: u64, mn: i32, to: *mut u8);
    "[method]descriptor.read" fn read(d: i32, n: u64, offset: u64, to: *mut u8);
    "[method]descriptor.write" fn write(d: i32, at: *const u8, n: usize, offset: u64, to: *mut u8);
    "[method]descriptor.read-directory" fn read_directory(d: i32, to: *mut u8);
    "[method]descriptor.stat" fn stat(d: i32, to: *mut u8);
    "[method]descriptor.metadata-hash" fn hash(d: i32, to: *mut u8);
    "[method]descriptor.stat-at" fn stat_at(d: i32, follow: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.metadata-hash-at" fn hash_at(d: i32, follow: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.set-times-at" fn set_times_at(
        d: i32, follow: i32, at: *const u8, n: usize,
        read: i32, rs: u64, rn: i32, modified: i32, ms: u64, mn: i32, to: *mut u8);
    "[method]descriptor.create-directory-at" fn create_directory(d: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.remove-directory-at" fn remove_directory(d: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.unlink-file-at" fn unlink(d: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.link-at" fn link(
        d: i32, follow: i32, at: *const u8, n: usize, into: i32, new: *const u8, m: usize, to: *mut u8);
    "[method]descriptor.rename-at" fn rename(
        d: i32, at: *const u8, n: usize, into: i32, new: *const u8, m: usize, to: *mut u8);
    "[method]descriptor.symlink-at" fn symlink(
        d: i32, target: *const u8, m: usize, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.readlink-at" fn readlink(d: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]descriptor.open-at" fn open(
        d: i32, follow: i32, at: *const u8, n: usize, how: i32, flags: i32, to: *mut u8);
    "[resource-drop]descriptor" fn drop(d: i32);
    "[method]directory-entry-stream.read-directory-entry" fn next_entry(s: i32, to: *mut u8);
    "[resource-drop]directory-entry-stream" fn drop_entries(s: i32);
}

interface! { network "wasi:sockets/instance-network@0.2.0"
    "instance-network" fn get() -> i32;
}

interface! { names "wasi:sockets/ip-name-lookup@0.2.0"
    "resolve-addresses" fn resolve(network: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]resolve-address-stream.resolve-next-address" fn next(s: i32, to: *mut u8);
    "[method]resolve-address-stream.subscribe" fn subscribe(s: i32) -> i32;
    "[resource-drop]resolve-address-stream" fn drop(s: i32);
}

interface! { tcp_new "wasi:sockets/tcp-create-socket@0.2.0"
    "create-tcp-socket" fn new(family: i32, to: *mut u8);
}

interface! { tcp "wasi:sockets/tcp@0.2.0"
    "[method]tcp-socket.start-bind" fn start_bind(
        s: i32, network: i32, kind: i32, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, i: i32,
        j: i32, k: i32, to: *mut u8);
    "[method]tcp-socket.finish-bind" fn finish_bind(s: i32, to: *mut u8);
    "[method]tcp-socket.start-connect" fn start_connect(
        s: i32, network: i32, kind: i32, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, i: i32,
        j: i32, k: i32, to: *mut u8);
    "[method]tcp-socket.finish-connect" fn finish_connect(s: i32, to: *mut u8);
    "[method]tcp-socket.start-listen" fn start_listen(s: i32, to: *mut u8);
    "[method]tcp-socket.finish-listen" fn finish_listen(s: i32, to: *mut u8);
    "[method]tcp-socket.accept" fn accept(s: i32, to: *mut u8);
    "[method]tcp-socket.local-address" fn local(s: i32, to: *mut u8);
    "[method]tcp-socket.remote-address" fn remote(s: i32, to: *mut u8);
    "[method]tcp-socket.set-listen-backlog-size" fn backlog(s: i32, n: u64, to: *mut u8);
    "[method]tcp-socket.set-keep-alive-enabled" fn keep_alive(s: i32, on: i32, to: *mut u8);
    "[method]tcp-socket.subscribe" fn subscribe(s: i32) -> i32;
    "[method]tcp-socket.shutdown" fn shutdown(s: i32, how: i32, to: *mut u8);
    "[resource-drop]tcp-socket" fn drop(s: i32);
}

interface! { udp_new "wasi:sockets/udp-create-socket@0.2.0"
    "create-udp-socket" fn new(family: i32, to: *mut u8);
}

interface! { udp "wasi:sockets/udp@0.2.0"
    "[method]udp-socket.start-bind" fn start_bind(
        s: i32, network: i32, kind: i32, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, i: i32,
        j: i32, k: i32, to: *mut u8);
    "[method]udp-socket.finish-bind" fn finish_bind(s: i32, to: *mut u8);
    "[method]udp-socket.stream" fn stream(
        s: i32, there: i32, kind: i32, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, i: i32,
        j: i32, k: i32, to: *mut u8);
    "[method]udp-socket.local-address" fn local(s: i32, to: *mut u8);
    "[method]udp-socket.subscribe" fn subscribe(s: i32) -> i32;
    "[resource-drop]udp-socket" fn drop(s: i32);
    "[method]incoming-datagram-stream.receive" fn receive(s: i32, n: u64, to: *mut u8);
    "[method]incoming-datagram-stream.subscribe" fn incoming_subscribe(s: i32) -> i32;
    "[resource-drop]incoming-datagram-stream" fn drop_incoming(s: i32);
    "[method]outgoing-datagram-stream.check-send" fn check_send(s: i32, to: *mut u8);
    "[method]outgoing-datagram-stream.send" fn send(s: i32, at: *const u8, n: usize, to: *mut u8);
    "[method]outgoing-datagram-stream.subscribe" fn outgoing_subscribe(s: i32) -> i32;
    "[resource-drop]outgoing-datagram-stream" fn drop_outgoing(s: i32);
}

// ---------------------------------------------------------------------- start

/// What the component calls once the program has its memory and what it
/// asks for, before anything else.
#[unsafe(no_mangle)]
extern "C" fn dovy_component_start() {
    crate::wasi::init();
    fiber::main_fiber();
}

/// The same for a program with sockets.
#[unsafe(no_mangle)]
extern "C" fn dovy_component_net() {
    crate::wasi::set_net(crate::sockets::run);
}

/// `run` of `wasi:cli/run`: the program's `main`. A failure ends the
/// program before this does.
#[unsafe(export_name = "wasi:cli/run@0.2.0#run")]
extern "C" fn component_run() -> i32 {
    run_main();
    0
}

// ---------------------------------------------------------------------- waits

/// Wait for `pollable`, while the other fibers go on; false when a
/// cancellation came first.
pub fn wait(pollable: i32) -> bool {
    crate::wasi::set_poll(poll_until);
    fiber::wait_for(pollable)
}

/// Wait until something that a fiber waits for is ready, or the monotonic
/// clock shows `at`, and wake those fibers.
fn poll_until(at: Option<u64>) {
    let mut all: Vec<i32> = fiber::waited_for().iter().map(|w| w.0).collect();
    let fibers = all.len();
    // SAFETY: the host's functions, given what they ask for.
    unsafe {
        if let Some(at) = at {
            all.push(monotonic::after(at.saturating_sub(monotonic::now())));
        }
        let mut r = Answer::new();
        poll::poll(all.as_ptr(), all.len(), r.to());
        if at.is_some() {
            poll::drop(all[fibers]);
        }
        let ready = Bytes { at: r.word(0) as usize, len: r.word(4) as usize * 4 };
        for w in ready.get().chunks_exact(4) {
            let i = u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize;
            if i < fibers {
                fiber::ready(all[i]);
            }
        }
    }
}

// ---------------------------------------------------------------- preview 1

/// Preview 1's numbers of failures.
const BAD_DESCRIPTOR: i32 = 8;
const INVALID: i32 = 28;
const IO: i32 = 29;
const NOT_DIRECTORY: i32 = 54;
const NOT_SUPPORTED: i32 = 58;
const PIPE: i32 = 64;
const SPIPE: i32 = 70;

/// The number of a failure of `wasi:filesystem`, in the order of its
/// `error-code`.
const FAILURES: [u8; 37] = [
    2, 6, 7, 8, 10, 16, 19, 20, 22, 25, 26, 27, 28, 29, 31, 32, 34, 35, 37, 43, 44, 46, 48, 51, 54, 55, 56, 58, 59, 60,
    61, 63, 64, 69, 70, 74, 75,
];

fn failure(code: u8) -> i32 {
    FAILURES.get(code as usize).map_or(IO, |&n| n as i32)
}

/// What a call of `wasi:filesystem` gave, whose failure is at `at`.
fn done(r: &Answer, at: usize) -> Result<(), i32> {
    if r.byte(0) == 0 { Ok(()) } else { Err(failure(r.byte(at))) }
}

fn number(r: Result<(), i32>) -> i32 {
    r.err().unwrap_or(0)
}

enum Open {
    Input(i32),
    Output(i32),
    /// A file: its descriptor, where it is, and whether it writes at the
    /// end.
    File(i32, u64, bool),
    /// A directory: its descriptor, its name when the host opened it, and
    /// the names that are being read, with their kinds.
    Dir(i32, Option<Vec<u8>>, Vec<(u8, Vec<u8>)>),
}

/// What is open, by preview 1's descriptors.
fn table() -> &'static mut Vec<Option<Open>> {
    static mut TABLE: Vec<Option<Open>> = Vec::new();
    // SAFETY: one thread; no caller holds it across a call that uses it.
    unsafe {
        let t = &mut *(&raw mut TABLE);
        if t.is_empty() {
            t.push(Some(Open::Input(-1)));
            t.push(Some(Open::Output(-1)));
            t.push(Some(Open::Output(-1)));
        }
        t
    }
}

/// The descriptors of the directories that the host opened, once a file is
/// asked for.
fn directories() {
    static mut DONE: bool = false;
    // SAFETY: one thread.
    if unsafe { core::mem::replace(&mut *(&raw mut DONE), true) } {
        return;
    }
    let mut r = Answer::new();
    // SAFETY: writes the answer.
    unsafe { preopens::all(r.to()) };
    let all = Bytes { at: r.word(0) as usize, len: r.word(4) as usize * 12 };
    for d in all.get().chunks_exact(12) {
        let word = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        let name = Bytes { at: word(4) as usize, len: word(8) as usize };
        table().push(Some(Open::Dir(word(0) as i32, Some(name.get().to_vec()), Vec::new())));
    }
}

fn open_at(fd: i32) -> Result<&'static mut Open, i32> {
    table().get_mut(fd as usize).and_then(Option::as_mut).ok_or(BAD_DESCRIPTOR)
}

/// The host's descriptor of a file or a directory.
fn descriptor(fd: i32) -> Result<i32, i32> {
    match open_at(fd)? {
        Open::File(d, ..) | Open::Dir(d, ..) => Ok(*d),
        _ => Err(INVALID),
    }
}

/// One of the standard streams, asked for the first time it is used.
fn standard(fd: i32) -> Result<i32, i32> {
    match open_at(fd)? {
        Open::Input(s) => {
            if *s < 0 {
                // SAFETY: asks the host.
                *s = unsafe { stdin::get() };
            }
            Ok(*s)
        }
        Open::Output(s) => {
            if *s < 0 {
                // SAFETY: asks the host.
                *s = unsafe { if fd == 1 { stdout::get() } else { stderr::get() } };
            }
            Ok(*s)
        }
        _ => Err(BAD_DESCRIPTOR),
    }
}

fn add(o: Open) -> i32 {
    let t = table();
    match t.iter().skip(3).position(Option::is_none) {
        Some(i) => {
            t[i + 3] = Some(o);
            i as i32 + 3
        }
        None => {
            t.push(Some(o));
            t.len() as i32 - 1
        }
    }
}

/// A stream's failure, at `at`: closed, or what the last operation met.
fn broken(r: &Answer, at: usize) -> i32 {
    if r.byte(at) == 0 {
        // SAFETY: the error is ours, and nothing more is asked of it.
        unsafe { error::drop(r.word(at + 4) as i32) };
        return IO;
    }
    PIPE
}

/// The parts that a call reads or writes: addresses and lengths.
///
/// # Safety
/// `at` names `count` of them.
unsafe fn parts(at: *const [usize; 2], count: usize) -> impl Iterator<Item = [usize; 2]> {
    // SAFETY: the caller's.
    (0..count).map(move |i| unsafe { at.add(i).read() }).filter(|s| s[1] > 0)
}

unsafe fn read_file(d: i32, to: *const [usize; 2], count: usize, mut at: u64, total: &mut usize) -> Result<(), i32> {
    *total = 0;
    // SAFETY: the parts have room for what is asked for.
    unsafe {
        for [p, n] in parts(to, count) {
            let mut r = Answer::new();
            files::read(d, n as u64, at, r.to());
            done(&r, 4)?;
            let b = r.bytes(4);
            core::ptr::copy_nonoverlapping(b.get().as_ptr(), p as *mut u8, b.len);
            *total += b.len;
            at += b.len as u64;
            if b.len < n {
                break;
            }
        }
    }
    Ok(())
}

unsafe fn write_file(d: i32, from: *const [usize; 2], count: usize, mut at: u64, total: &mut usize) -> Result<(), i32> {
    *total = 0;
    // SAFETY: reads the parts.
    unsafe {
        for [p, n] in parts(from, count) {
            let mut r = Answer::new();
            files::write(d, p as *const u8, n, at, r.to());
            done(&r, 8)?;
            *total += r.long(8) as usize;
            at += r.long(8);
            if (r.long(8) as usize) < n {
                break;
            }
        }
    }
    Ok(())
}

/// Writes all the parts to a stream, 4096 bytes at a time, the most that
/// the call takes.
unsafe fn write_stream(s: i32, from: *const [usize; 2], count: usize, total: &mut usize) -> Result<(), i32> {
    *total = 0;
    // SAFETY: reads the parts.
    unsafe {
        for [p, n] in parts(from, count) {
            let mut at = 0;
            while at < n {
                let some = (n - at).min(4096);
                let mut r = Answer::new();
                streams::blocking_write(s, (p + at) as *const u8, some, r.to());
                if r.byte(0) != 0 {
                    return Err(broken(&r, 4));
                }
                at += some;
                *total += some;
            }
        }
    }
    Ok(())
}

/// Read what a stream has, waiting for some; nothing at its end.
unsafe fn read_stream(s: i32, to: *const [usize; 2], count: usize, total: &mut usize) -> Result<(), i32> {
    *total = 0;
    // SAFETY: one part has room for what is asked for.
    unsafe {
        let Some([p, n]) = parts(to, count).next() else { return Ok(()) };
        let mut r = Answer::new();
        streams::blocking_read(s, n as u64, r.to());
        if r.byte(0) != 0 {
            return match broken(&r, 4) {
                PIPE => Ok(()),
                e => Err(e),
            };
        }
        let b = r.bytes(4);
        core::ptr::copy_nonoverlapping(b.get().as_ptr(), p as *mut u8, b.len);
        *total = b.len;
    }
    Ok(())
}

/// Preview 1's kind of file, for a `descriptor-type`.
fn kind(of: u8) -> u8 {
    match of {
        1 => 1,
        2 => 2,
        3 => 3,
        5 => 7,
        6 => 4,
        7 => 6,
        _ => 0,
    }
}

/// `filestat` of preview 1, from a `descriptor-stat` and the hash that
/// stands for the inode.
unsafe fn give_stat(r: &Answer, hash: &Answer, to: *mut u64) {
    let time = |at: usize| if r.byte(at) == 0 { 0 } else { r.long(at + 8) * 1_000_000_000 + r.word(at + 16) as u64 };
    let inode = if hash.byte(0) == 0 { hash.long(8) } else { 0 };
    let all = [0, inode, kind(r.byte(8)) as u64, r.long(16), r.long(24), time(32), time(56), time(80)];
    // SAFETY: the caller's room for one.
    unsafe { core::ptr::copy_nonoverlapping(all.as_ptr(), to, 8) }
}

/// A new time for a file: unchanged, now, or the one given.
fn new_time(flags: i32, given: i32, now: i32, time: u64) -> (i32, u64, i32) {
    if flags & now != 0 {
        (1, 0, 0)
    } else if flags & given != 0 {
        (2, time / 1_000_000_000, (time % 1_000_000_000) as i32)
    } else {
        (0, 0, 0)
    }
}

/// The texts of a list of `size` bytes an element, `texts` in each, as
/// preview 1 gives them: joined by `=` and ended by a zero.
fn texts(r: &Answer, size: usize) -> Vec<Vec<u8>> {
    let all = Bytes { at: r.word(0) as usize, len: r.word(4) as usize * size };
    let mut out = Vec::new();
    for e in all.get().chunks_exact(size) {
        let mut one = Vec::new();
        for t in e.chunks_exact(8) {
            if !one.is_empty() {
                one.push(b'=');
            }
            let word = |i: usize| u32::from_le_bytes([t[i], t[i + 1], t[i + 2], t[i + 3]]) as usize;
            one.extend_from_slice(Bytes { at: word(0), len: word(4) }.get());
        }
        one.push(0);
        out.push(one);
    }
    out
}

fn arguments() -> Vec<Vec<u8>> {
    let mut r = Answer::new();
    // SAFETY: writes the answer.
    unsafe { environment::arguments(r.to()) };
    texts(&r, 8)
}

fn variables() -> Vec<Vec<u8>> {
    let mut r = Answer::new();
    // SAFETY: writes the answer.
    unsafe { environment::all(r.to()) };
    texts(&r, 16)
}

unsafe fn sizes(of: Vec<Vec<u8>>, count: *mut usize, bytes: *mut usize) -> i32 {
    // SAFETY: the caller's.
    unsafe {
        *count = of.len();
        *bytes = of.iter().map(Vec::len).sum();
    }
    0
}

unsafe fn give(of: Vec<Vec<u8>>, mut at: *mut *mut u8, mut bytes: *mut u8) -> i32 {
    // SAFETY: the caller has the room that `sizes` said.
    unsafe {
        for t in of {
            *at = bytes;
            at = at.add(1);
            core::ptr::copy_nonoverlapping(t.as_ptr(), bytes, t.len());
            bytes = bytes.add(t.len());
        }
    }
    0
}

/// The functions of preview 1, by their names there.
macro_rules! preview1 {
    ($($export:literal fn $f:ident($($p:ident: $t:ty),*) $(-> $r:ty)? $body:block)*) => {$(
        /// # Safety
        /// As preview 1 says: the addresses are the program's.
        #[unsafe(export_name = $export)]
        unsafe extern "C" fn $f($($p: $t),*) $(-> $r)? {
            #[allow(unused_unsafe)]
            // SAFETY: the caller's.
            unsafe { $body }
        }
    )*};
}

preview1! {
    "dovy_p1_args_sizes_get" fn args_sizes_get(count: *mut usize, bytes: *mut usize) -> i32 {
        sizes(arguments(), count, bytes)
    }
    "dovy_p1_args_get" fn args_get(at: *mut *mut u8, bytes: *mut u8) -> i32 { give(arguments(), at, bytes) }
    "dovy_p1_environ_sizes_get" fn environ_sizes_get(count: *mut usize, bytes: *mut usize) -> i32 {
        sizes(variables(), count, bytes)
    }
    "dovy_p1_environ_get" fn environ_get(at: *mut *mut u8, bytes: *mut u8) -> i32 { give(variables(), at, bytes) }
    "dovy_p1_clock_res_get" fn clock_res_get(_clock: i32, to: *mut u64) -> i32 {
        *to = 1;
        0
    }
    "dovy_p1_clock_time_get" fn clock_time_get(clock: i32, _precision: u64, to: *mut u64) -> i32 {
        *to = if clock == 0 {
            let mut r = Answer::new();
            wall::now(r.to());
            r.long(0) * 1_000_000_000 + r.word(8) as u64
        } else {
            monotonic::now()
        };
        0
    }
    "dovy_p1_random_get" fn random_get(to: *mut u8, len: usize) -> i32 {
        let mut r = Answer::new();
        random::bytes(len as u64, r.to());
        let b = r.bytes(0);
        core::ptr::copy_nonoverlapping(b.get().as_ptr(), to, b.len.min(len));
        0
    }
    "dovy_p1_proc_exit" fn proc_exit(status: i32) {
        cli_exit::exit((status != 0) as i32);
        core::arch::wasm32::unreachable()
    }
    "dovy_p1_proc_raise" fn proc_raise(_signal: i32) -> i32 { NOT_SUPPORTED }
    "dovy_p1_sched_yield" fn sched_yield() -> i32 { 0 }

    "dovy_p1_poll_oneoff" fn poll_oneoff(asked: *const [u64; 6], events: *mut [u64; 4], count: usize, n: *mut usize) -> i32 {
        // What each waits for: a clock, the input, or nothing.
        let mut all: Vec<i32> = Vec::new();
        for i in 0..count {
            let a = asked.add(i).read();
            all.push(match a[1] as u8 {
                0 => {
                    let clock = a[2] as i32;
                    let mut now = 0;
                    if a[5] & 1 != 0 {
                        clock_time_get(clock, 1, &mut now);
                    }
                    monotonic::after(a[3].saturating_sub(now))
                }
                1 if a[2] as i32 == 0 => match standard(0) {
                    Ok(s) => streams::input_subscribe(s),
                    Err(e) => return e,
                },
                _ => monotonic::after(0),
            });
        }
        let mut r = Answer::new();
        poll::poll(all.as_ptr(), count, r.to());
        for p in &all {
            poll::drop(*p);
        }
        let ready = Bytes { at: r.word(0) as usize, len: r.word(4) as usize * 4 };
        *n = 0;
        for w in ready.get().chunks_exact(4) {
            let a = asked.add(u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize).read();
            events.add(*n).write([a[0], (a[1] & 255) << 16, 1, 0]);
            *n += 1;
        }
        0
    }

    "dovy_p1_fd_write" fn fd_write(fd: i32, from: *const [usize; 2], count: usize, n: *mut usize) -> i32 {
        number(match open_at(fd) {
            Ok(Open::File(d, at, false)) => write_file(*d, from, count, *at, &mut *n).map(|()| *at += *n as u64),
            Ok(Open::File(d, _, true)) => {
                let mut r = Answer::new();
                files::append(*d, r.to());
                done(&r, 4).and_then(|()| {
                    let s = r.word(4) as i32;
                    let e = write_stream(s, from, count, &mut *n);
                    streams::drop_output(s);
                    e
                })
            }
            Ok(Open::Output(_)) => standard(fd).and_then(|s| write_stream(s, from, count, &mut *n)),
            Ok(_) => Err(BAD_DESCRIPTOR),
            Err(e) => Err(e),
        })
    }
    "dovy_p1_fd_read" fn fd_read(fd: i32, to: *const [usize; 2], count: usize, n: *mut usize) -> i32 {
        number(match open_at(fd) {
            Ok(Open::File(d, at, _)) => read_file(*d, to, count, *at, &mut *n).map(|()| *at += *n as u64),
            Ok(Open::Input(_)) => standard(fd).and_then(|s| read_stream(s, to, count, &mut *n)),
            Ok(Open::Dir(..)) => Err(31),
            Ok(_) => Err(BAD_DESCRIPTOR),
            Err(e) => Err(e),
        })
    }
    "dovy_p1_fd_pwrite" fn fd_pwrite(fd: i32, from: *const [usize; 2], count: usize, at: u64, n: *mut usize) -> i32 {
        number(descriptor(fd).and_then(|d| write_file(d, from, count, at, &mut *n)))
    }
    "dovy_p1_fd_pread" fn fd_pread(fd: i32, to: *const [usize; 2], count: usize, at: u64, n: *mut usize) -> i32 {
        number(descriptor(fd).and_then(|d| read_file(d, to, count, at, &mut *n)))
    }
    "dovy_p1_fd_seek" fn fd_seek(fd: i32, by: i64, from: i32, to: *mut u64) -> i32 {
        number(match open_at(fd) {
            Ok(Open::File(d, at, _)) => {
                let start = match from {
                    0 => Ok(0),
                    1 => Ok(*at),
                    _ => {
                        let mut r = Answer::new();
                        files::stat(*d, r.to());
                        done(&r, 8).map(|()| r.long(24))
                    }
                };
                start.and_then(|s| {
                    *at = s.checked_add_signed(by).ok_or(INVALID)?;
                    *to = *at;
                    Ok(())
                })
            }
            Ok(_) => Err(SPIPE),
            Err(e) => Err(e),
        })
    }
    "dovy_p1_fd_tell" fn fd_tell(fd: i32, to: *mut u64) -> i32 { fd_seek(fd, 0, 1, to) }
    "dovy_p1_fd_close" fn fd_close(fd: i32) -> i32 {
        match table().get_mut(fd as usize).and_then(Option::take) {
            None => return BAD_DESCRIPTOR,
            Some(Open::File(d, ..) | Open::Dir(d, ..)) => files::drop(d),
            Some(Open::Input(s)) if s >= 0 => streams::drop_input(s),
            Some(Open::Output(s)) if s >= 0 => streams::drop_output(s),
            Some(_) => {}
        }
        0
    }
    "dovy_p1_fd_renumber" fn fd_renumber(from: i32, to: i32) -> i32 {
        if open_at(from).is_err() || open_at(to).is_err() {
            return BAD_DESCRIPTOR;
        }
        fd_close(to);
        let t = table();
        t[to as usize] = t[from as usize].take();
        0
    }
    "dovy_p1_fd_sync" fn fd_sync(fd: i32) -> i32 {
        let mut r = Answer::new();
        number(descriptor(fd).and_then(|d| {
            files::sync(d, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_fd_datasync" fn fd_datasync(fd: i32) -> i32 {
        let mut r = Answer::new();
        number(descriptor(fd).and_then(|d| {
            files::sync_data(d, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_fd_advise" fn fd_advise(_fd: i32, _at: u64, _len: u64, _how: i32) -> i32 { 0 }
    "dovy_p1_fd_allocate" fn fd_allocate(_fd: i32, _at: u64, _len: u64) -> i32 { NOT_SUPPORTED }
    "dovy_p1_fd_filestat_set_size" fn fd_filestat_set_size(fd: i32, size: u64) -> i32 {
        let mut r = Answer::new();
        number(descriptor(fd).and_then(|d| {
            files::set_size(d, size, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_fd_filestat_set_times" fn fd_filestat_set_times(fd: i32, read: u64, modified: u64, flags: i32) -> i32 {
        let mut r = Answer::new();
        number(descriptor(fd).and_then(|d| {
            let ((a, b, c), (e, f, g)) = (new_time(flags, 1, 2, read), new_time(flags, 4, 8, modified));
            files::set_times(d, a, b, c, e, f, g, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_fd_filestat_get" fn fd_filestat_get(fd: i32, to: *mut u64) -> i32 {
        if matches!(open_at(fd), Ok(Open::Input(_) | Open::Output(_))) {
            core::ptr::write_bytes(to, 0, 8);
            *to.add(2) = if terminal(fd) { 2 } else { 0 };
            return 0;
        }
        number(descriptor(fd).and_then(|d| {
            let (mut r, mut h) = (Answer::new(), Answer::new());
            files::stat(d, r.to());
            done(&r, 8)?;
            files::hash(d, h.to());
            give_stat(&r, &h, to);
            Ok(())
        }))
    }
    "dovy_p1_fd_fdstat_get" fn fd_fdstat_get(fd: i32, to: *mut u64) -> i32 {
        // Every right, but for the streams those to seek and tell, by
        // which C knows a terminal.
        let all = (1u64 << 29) - 1;
        let (kind, append, rights) = match open_at(fd) {
            Ok(Open::File(_, _, append)) => (4, *append, all),
            Ok(Open::Dir(..)) => (3, false, all),
            Ok(_) => (if terminal(fd) { 2 } else { 0 }, false, all & !(1 << 2 | 1 << 5)),
            Err(e) => return e,
        };
        *to = kind | (append as u64) << 16;
        *to.add(1) = rights;
        *to.add(2) = rights;
        0
    }
    "dovy_p1_fd_fdstat_set_flags" fn fd_fdstat_set_flags(fd: i32, flags: i32) -> i32 {
        match open_at(fd) {
            Ok(Open::File(_, _, append)) => *append = flags & 1 != 0,
            Ok(_) => {}
            Err(e) => return e,
        }
        0
    }
    "dovy_p1_fd_fdstat_set_rights" fn fd_fdstat_set_rights(_fd: i32, _base: u64, _inherited: u64) -> i32 { 0 }
    "dovy_p1_fd_prestat_get" fn fd_prestat_get(fd: i32, to: *mut u32) -> i32 {
        directories();
        match open_at(fd) {
            Ok(Open::Dir(_, Some(name), _)) => {
                *to = 0;
                *to.add(1) = name.len() as u32;
                0
            }
            _ => BAD_DESCRIPTOR,
        }
    }
    "dovy_p1_fd_prestat_dir_name" fn fd_prestat_dir_name(fd: i32, to: *mut u8, len: usize) -> i32 {
        directories();
        match open_at(fd) {
            Ok(Open::Dir(_, Some(name), _)) => {
                core::ptr::copy_nonoverlapping(name.as_ptr(), to, name.len().min(len));
                0
            }
            _ => BAD_DESCRIPTOR,
        }
    }
    "dovy_p1_fd_readdir" fn fd_readdir(fd: i32, to: *mut u8, len: usize, from: u64, n: *mut usize) -> i32 {
        *n = 0;
        let (d, names) = match open_at(fd) {
            Ok(Open::Dir(d, _, names)) => (*d, names),
            Ok(_) => return NOT_DIRECTORY,
            Err(e) => return e,
        };
        if from == 0 {
            match list(d) {
                Ok(all) => *names = all,
                Err(e) => return e,
            }
        }
        // Entries one after another; the last may be cut, which says that
        // there are more.
        for (i, (kind, name)) in names.iter().enumerate().skip(from as usize) {
            let head = [i as u64 + 1, 0, name.len() as u64 | (*kind as u64) << 32];
            let head = core::slice::from_raw_parts(head.as_ptr().cast::<u8>(), 24);
            for part in [head, name] {
                let some = part.len().min(len - *n);
                core::ptr::copy_nonoverlapping(part.as_ptr(), to.add(*n), some);
                *n += some;
            }
            if *n == len {
                break;
            }
        }
        0
    }

    "dovy_p1_path_open" fn path_open(
        dir: i32, follow: i32, path: *const u8, len: usize, how: i32, rights: u64, _inherited: u64, flags: i32,
        fd: *mut i32
    ) -> i32 {
        number(descriptor(dir).and_then(|d| {
            let mut mode = (rights >> 1 & 1) as i32 | (rights >> 6 & 1) as i32 * 2;
            mode |= (flags >> 4 & 1) * 4 | (flags >> 1 & 1) * 8 | (flags >> 3 & 1) * 16;
            if how & 2 != 0 {
                mode = 1 | 32;
            }
            let mut r = Answer::new();
            files::open(d, follow & 1, path, len, how, mode, r.to());
            if r.byte(0) != 0 && how & 2 != 0 {
                // A directory that may only be read.
                files::open(d, follow & 1, path, len, how, 1, r.to());
            }
            done(&r, 4)?;
            let made = r.word(4) as i32;
            let mut s = Answer::new();
            files::stat(made, s.to());
            let is_dir = s.byte(0) == 0 && s.byte(8) == 3;
            *fd = add(if is_dir { Open::Dir(made, None, Vec::new()) } else { Open::File(made, 0, flags & 1 != 0) });
            Ok(())
        }))
    }
    "dovy_p1_path_filestat_get" fn path_filestat_get(dir: i32, follow: i32, path: *const u8, len: usize, to: *mut u64) -> i32 {
        number(descriptor(dir).and_then(|d| {
            let (mut r, mut h) = (Answer::new(), Answer::new());
            files::stat_at(d, follow & 1, path, len, r.to());
            done(&r, 8)?;
            files::hash_at(d, follow & 1, path, len, h.to());
            give_stat(&r, &h, to);
            Ok(())
        }))
    }
    "dovy_p1_path_filestat_set_times" fn path_filestat_set_times(
        dir: i32, follow: i32, path: *const u8, len: usize, read: u64, modified: u64, flags: i32
    ) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            let ((a, b, c), (e, f, g)) = (new_time(flags, 1, 2, read), new_time(flags, 4, 8, modified));
            files::set_times_at(d, follow & 1, path, len, a, b, c, e, f, g, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_create_directory" fn path_create_directory(dir: i32, path: *const u8, len: usize) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::create_directory(d, path, len, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_remove_directory" fn path_remove_directory(dir: i32, path: *const u8, len: usize) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::remove_directory(d, path, len, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_unlink_file" fn path_unlink_file(dir: i32, path: *const u8, len: usize) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::unlink(d, path, len, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_link" fn path_link(
        dir: i32, follow: i32, path: *const u8, len: usize, into: i32, new: *const u8, new_len: usize
    ) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::link(d, follow & 1, path, len, descriptor(into)?, new, new_len, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_rename" fn path_rename(
        dir: i32, path: *const u8, len: usize, into: i32, new: *const u8, new_len: usize
    ) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::rename(d, path, len, descriptor(into)?, new, new_len, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_symlink" fn path_symlink(target: *const u8, target_len: usize, dir: i32, path: *const u8, len: usize) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::symlink(d, target, target_len, path, len, r.to());
            done(&r, 1)
        }))
    }
    "dovy_p1_path_readlink" fn path_readlink(
        dir: i32, path: *const u8, len: usize, to: *mut u8, room: usize, n: *mut usize
    ) -> i32 {
        let mut r = Answer::new();
        number(descriptor(dir).and_then(|d| {
            files::readlink(d, path, len, r.to());
            done(&r, 4)?;
            let b = r.bytes(4);
            *n = b.len.min(room);
            core::ptr::copy_nonoverlapping(b.get().as_ptr(), to, *n);
            Ok(())
        }))
    }

    "dovy_p1_sock_accept" fn sock_accept(_fd: i32, _flags: i32, _to: *mut i32) -> i32 { NOT_SUPPORTED }
    "dovy_p1_sock_recv" fn sock_recv(_fd: i32, _to: i32, _n: i32, _how: i32, _len: i32, _flags: i32) -> i32 { NOT_SUPPORTED }
    "dovy_p1_sock_send" fn sock_send(_fd: i32, _from: i32, _n: i32, _how: i32, _len: i32) -> i32 { NOT_SUPPORTED }
    "dovy_p1_sock_shutdown" fn sock_shutdown(_fd: i32, _how: i32) -> i32 { NOT_SUPPORTED }
}

/// Whether a standard stream is a terminal.
fn terminal(fd: i32) -> bool {
    let mut r = Answer::new();
    // SAFETY: writes the answer; what it gives is dropped.
    unsafe {
        match fd {
            0 => terminal_in::get(r.to()),
            1 => terminal_out::get(r.to()),
            _ => terminal_err::get(r.to()),
        }
        if r.byte(0) == 0 {
            return false;
        }
        let t = r.word(4) as i32;
        if fd == 0 { terminal_input::drop(t) } else { terminal_output::drop(t) }
    }
    true
}

/// The names in a directory, with their kinds.
fn list(d: i32) -> Result<Vec<(u8, Vec<u8>)>, i32> {
    let mut out = Vec::new();
    let mut r = Answer::new();
    // SAFETY: the host's functions, given what they ask for.
    unsafe {
        files::read_directory(d, r.to());
        done(&r, 4)?;
        let s = r.word(4) as i32;
        let failed = loop {
            let mut e = Answer::new();
            files::next_entry(s, e.to());
            if let Err(n) = done(&e, 4) {
                break Err(n);
            }
            if e.byte(4) == 0 {
                break Ok(());
            }
            out.push((kind(e.byte(8)), e.bytes(12).get().to_vec()));
        };
        files::drop_entries(s);
        failed?;
    }
    Ok(out)
}
