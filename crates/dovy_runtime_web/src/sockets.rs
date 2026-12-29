// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The sockets of the `net` package in a component, over `wasi:sockets`:
//! operations 40 to 53 of `dovy_rt_fs`, with the numbers and the answers of
//! the native runtime's (`dovy_runtime`: `net.rs`).

use crate::component::{Answer, Bytes, names, network, streams, tcp, tcp_new, udp, udp_new, wait};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

const RESOLVE: i64 = 40;
const CONNECT: i64 = 41;
const LISTEN: i64 = 42;
const ACCEPT: i64 = 43;
const READ: i64 = 44;
const WRITE: i64 = 45;
const CLOSE: i64 = 46;
const SHUTDOWN: i64 = 47;
const LOCAL: i64 = 48;
const PEER: i64 = 49;
const OPTION: i64 = 50;
const UDP_BIND: i64 = 51;
const SEND_TO: i64 = 52;
const RECEIVE_FROM: i64 = 53;

/// Statuses of the package: a kind times 10000.
const UNSUPPORTED: i64 = 8 * 10000;
const OTHER: i64 = 9 * 10000;
const CLOSED: i64 = 10 * 10000;
const CONNECTION_RESET: i64 = 21 * 10000;
const BROKEN_PIPE: i64 = 24 * 10000;
const HOST_NOT_FOUND: i64 = 29 * 10000;
const INVALID_ADDRESS: i64 = 30 * 10000;
const CANCELLED: i64 = 31 * 10000;

/// `error-code` of `wasi:sockets/network`.
const NOT_SUPPORTED: u8 = 2;
const WOULD_BLOCK: u8 = 8;
const CONNECTION_ABORTED: u8 = 16;

type Done<T = ()> = Result<T, i64>;

/// The status of a failure of `wasi:sockets`.
fn status(code: u8) -> i64 {
    let kind = match code {
        1 => 2,
        NOT_SUPPORTED => 8,
        3 => 30,
        5 => 26,
        11 => 23,
        12 => 22,
        13 => 27,
        14 => 20,
        15 | CONNECTION_ABORTED => 21,
        18..=20 => 29,
        _ => 9,
    };
    kind * 10000
}

/// Of a call: its failure is a byte at `at`.
fn done(r: &Answer, at: usize) -> Result<(), u8> {
    if r.byte(0) == 0 { Ok(()) } else { Err(r.byte(at)) }
}

enum What {
    Listener(i32),
    /// The socket, and its two streams.
    Stream(i32, i32, i32),
    /// The same of a socket for datagrams.
    Datagrams(i32, i32, i32),
}

struct Socket {
    what: What,
    /// The fibers in a call on it: it is given back to the host after them.
    used: u32,
    /// What they wait for.
    waits: Vec<i32>,
    closed: bool,
}

/// The open sockets, by the numbers that the package has.
static mut SOCKETS: BTreeMap<i64, Socket> = BTreeMap::new();
static mut LAST: i64 = 0;

fn sockets() -> &'static mut BTreeMap<i64, Socket> {
    // SAFETY: one thread; no caller holds it across a wait.
    unsafe { &mut *(&raw mut SOCKETS) }
}

fn add(what: What) -> i64 {
    // SAFETY: one thread.
    let handle = unsafe {
        LAST += 1;
        LAST
    };
    sockets().insert(handle, Socket { what, used: 0, waits: Vec::new(), closed: false });
    handle
}

/// Give a socket back to the host, its streams first.
fn end(what: What) {
    // SAFETY: the handles are ours, and used no more.
    unsafe {
        match what {
            What::Listener(s) => tcp::drop(s),
            What::Stream(s, i, o) => {
                streams::drop_input(i);
                streams::drop_output(o);
                tcp::drop(s);
            }
            What::Datagrams(s, i, o) => {
                udp::drop_incoming(i);
                udp::drop_outgoing(o);
                udp::drop(s);
            }
        }
    }
}

/// A socket in use by a call.
struct Used(i64);

impl Used {
    fn new(handle: i64) -> Done<Used> {
        let s = sockets().get_mut(&handle).filter(|s| !s.closed).ok_or(CLOSED)?;
        s.used += 1;
        Ok(Used(handle))
    }

    fn get(&self) -> &'static Socket {
        // It stays while it is used.
        sockets().get(&self.0).unwrap_or_else(|| crate::fail::fail_plain(b"a socket is gone"))
    }

    fn stream(&self) -> Done<(i32, i32, i32)> {
        match self.get().what {
            What::Stream(s, i, o) => Ok((s, i, o)),
            _ => Err(OTHER),
        }
    }

    fn datagrams(&self) -> Done<(i32, i32, i32)> {
        match self.get().what {
            What::Datagrams(s, i, o) => Ok((s, i, o)),
            _ => Err(OTHER),
        }
    }

    /// Wait for `pollable`, which is given back after.
    fn wait(&self, pollable: i32) -> Done {
        if let Some(s) = sockets().get_mut(&self.0) {
            s.waits.push(pollable);
        }
        let there = ready(pollable);
        if let Some(s) = sockets().get_mut(&self.0) {
            s.waits.retain(|&p| p != pollable);
            if s.closed {
                return Err(CLOSED);
            }
        }
        there
    }
}

impl Drop for Used {
    fn drop(&mut self) {
        let Some(s) = sockets().get_mut(&self.0) else { return };
        s.used -= 1;
        if s.used == 0 && s.closed {
            if let Some(s) = sockets().remove(&self.0) {
                end(s.what);
            }
        }
    }
}

fn ready(pollable: i32) -> Done {
    let there = wait(pollable);
    // SAFETY: ours, and used no more.
    unsafe { crate::component::poll::drop(pollable) };
    if there { Ok(()) } else { Err(CANCELLED) }
}

fn close(handle: i64) {
    let Some(s) = sockets().get_mut(&handle) else { return };
    if s.closed {
        return;
    }
    if s.used == 0 {
        if let Some(s) = sockets().remove(&handle) {
            end(s.what);
        }
        return;
    }
    // Those that wait for it find it closed.
    s.closed = true;
    for p in core::mem::take(&mut s.waits) {
        crate::fiber::ready(p);
    }
}

fn the_network() -> i32 {
    static mut NETWORK: i32 = -1;
    // SAFETY: one thread; asks the host once.
    unsafe {
        if NETWORK < 0 {
            NETWORK = network::get();
        }
        NETWORK
    }
}

fn number(word: Option<&str>) -> i64 {
    word.and_then(|w| w.parse().ok()).unwrap_or(-1)
}

/// The address `4 1.2.3.4 80` or `6 ::1 80`. There are no Unix sockets.
fn address(text: &str) -> Done<SocketAddr> {
    let mut w = text.split(' ').filter(|w| !w.is_empty());
    let kind = w.next();
    if kind == Some("u") {
        return Err(UNSUPPORTED);
    }
    let (host, port) = (w.next().unwrap_or(""), number(w.next()));
    let port = u16::try_from(port).map_err(|_| INVALID_ADDRESS)?;
    match kind {
        Some("4") => host.parse::<Ipv4Addr>().ok().map(|a| SocketAddr::new(a.into(), port)),
        Some("6") => host.parse::<Ipv6Addr>().ok().map(|a| SocketAddr::new(a.into(), port)),
        _ => None,
    }
    .ok_or(INVALID_ADDRESS)
}

fn family(a: &SocketAddr) -> i32 {
    a.is_ipv6() as i32
}

/// An address as the numbers of a call: which kind, and eleven.
fn flat(a: &SocketAddr) -> (i32, [i32; 11]) {
    let mut n = [0; 11];
    n[0] = a.port() as i32;
    match a {
        SocketAddr::V4(v) => n[1..5].copy_from_slice(&v.ip().octets().map(|b| b as i32)),
        SocketAddr::V6(v) => {
            n[1] = v.flowinfo() as i32;
            n[2..10].copy_from_slice(&v.ip().segments().map(|s| s as i32));
            n[10] = v.scope_id() as i32;
        }
    }
    (family(a), n)
}

/// `ip-socket-address` in memory, 32 bytes.
fn write_address(a: &SocketAddr, to: &mut [u8]) {
    to[0] = a.is_ipv6() as u8;
    to[4..6].copy_from_slice(&a.port().to_le_bytes());
    match a {
        SocketAddr::V4(v) => to[6..10].copy_from_slice(&v.ip().octets()),
        SocketAddr::V6(v) => {
            to[8..12].copy_from_slice(&v.flowinfo().to_le_bytes());
            for (i, s) in v.ip().segments().iter().enumerate() {
                to[12 + 2 * i..14 + 2 * i].copy_from_slice(&s.to_le_bytes());
            }
            to[28..32].copy_from_slice(&v.scope_id().to_le_bytes());
        }
    }
}

fn half(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn read_address(b: &[u8]) -> SocketAddr {
    if b[0] == 0 {
        return SocketAddr::new(Ipv4Addr::new(b[6], b[7], b[8], b[9]).into(), half(b, 4));
    }
    SocketAddr::new(segments(b, 12).into(), half(b, 4))
}

fn segments(b: &[u8], at: usize) -> Ipv6Addr {
    let mut s = [0; 8];
    for (i, s) in s.iter_mut().enumerate() {
        *s = half(b, at + 2 * i);
    }
    Ipv6Addr::from(s)
}

fn say(out: &mut Vec<u8>, text: core::fmt::Arguments<'_>) {
    let mut s = String::new();
    let _ = s.write_fmt(text);
    out.extend_from_slice(s.as_bytes());
}

fn say_address(out: &mut Vec<u8>, a: &SocketAddr) {
    say(out, format_args!("{} {} {}", if a.is_ipv6() { 6 } else { 4 }, a.ip(), a.port()));
}

type Bind = unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, *mut u8);
type Ask = unsafe extern "C" fn(i32, *mut u8);

/// Begin with an address what the socket does later: `start`, a wait on
/// what `on` gives, and `finish`, again until it is done.
fn with_address(
    s: i32,
    first: i32,
    a: &SocketAddr,
    start: Bind,
    finish: Option<Ask>,
    on: unsafe extern "C" fn(i32) -> i32,
) -> Done<Answer> {
    let (kind, n) = flat(a);
    let mut r = Answer::new();
    // SAFETY: the host's function, given an address's numbers.
    unsafe { start(s, first, kind, n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], n[8], n[9], n[10], r.to()) };
    let Some(finish) = finish else { return done(&r, 4).map(|()| r).map_err(status) };
    done(&r, 1).map_err(status)?;
    finished(s, finish, 1, on)
}

fn finished(s: i32, finish: Ask, at: usize, on: unsafe extern "C" fn(i32) -> i32) -> Done<Answer> {
    loop {
        let mut r = Answer::new();
        // SAFETY: the host's functions, on a socket that lives.
        unsafe { finish(s, r.to()) };
        match done(&r, at) {
            Ok(()) => return Ok(r),
            // SAFETY: as above.
            Err(WOULD_BLOCK) => ready(unsafe { on(s) })?,
            Err(e) => return Err(status(e)),
        }
    }
}

/// Answers operation `op` into `out`, or gives its status.
pub fn run(op: i64, a: &[u8], b: &[u8], out: &mut Vec<u8>) -> Done {
    let a = core::str::from_utf8(a).map_err(|_| INVALID_ADDRESS)?;
    let mut w = a.split(' ').filter(|w| !w.is_empty());
    match op {
        RESOLVE => resolve(a, out),
        CONNECT => {
            let to = address(a)?;
            let s = new(tcp_new::new, &to)?;
            let made = connect(s, &to).inspect_err(|_| {
                // SAFETY: ours, and used no more.
                unsafe { tcp::drop(s) }
            })?;
            say(out, format_args!("{}", add(made)));
            Ok(())
        }
        LISTEN => {
            let (at, backlog) = a.rsplit_once(' ').ok_or(INVALID_ADDRESS)?;
            let at = address(at)?;
            let s = new(tcp_new::new, &at)?;
            let listening = || {
                with_address(s, the_network(), &at, tcp::start_bind, Some(tcp::finish_bind), tcp::subscribe)?;
                let mut r = Answer::new();
                // SAFETY: the host's functions, on a socket that lives.
                unsafe {
                    tcp::backlog(s, number(Some(backlog)).clamp(1, 65535) as u64, r.to());
                    tcp::start_listen(s, r.to());
                }
                done(&r, 1).map_err(status)?;
                finished(s, tcp::finish_listen, 1, tcp::subscribe)
            };
            listening().inspect_err(|_| {
                // SAFETY: ours, and used no more.
                unsafe { tcp::drop(s) }
            })?;
            say(out, format_args!("{}", add(What::Listener(s))));
            Ok(())
        }
        UDP_BIND => {
            let at = address(a)?;
            let s = new(udp_new::new, &at)?;
            let bound = || -> Done<What> {
                with_address(s, the_network(), &at, udp::start_bind, Some(udp::finish_bind), udp::subscribe)?;
                let mut r = Answer::new();
                // SAFETY: as above; no address, to have datagrams of all.
                unsafe { udp::stream(s, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, r.to()) };
                done(&r, 4).map_err(status)?;
                Ok(What::Datagrams(s, r.word(4) as i32, r.word(8) as i32))
            };
            let made = bound().inspect_err(|_| {
                // SAFETY: ours, and used no more.
                unsafe { udp::drop(s) }
            })?;
            say(out, format_args!("{}", add(made)));
            Ok(())
        }
        CLOSE => {
            close(number(w.next()));
            Ok(())
        }
        ACCEPT..=OPTION | SEND_TO | RECEIVE_FROM => {
            let s = Used::new(number(w.next()))?;
            on_socket(op, &s, w, a, b, out)
        }
        _ => Err(UNSUPPORTED),
    }
}

fn new(make: unsafe extern "C" fn(i32, *mut u8), a: &SocketAddr) -> Done<i32> {
    let mut r = Answer::new();
    // SAFETY: writes the answer.
    unsafe { make(family(a), r.to()) };
    done(&r, 4).map_err(status)?;
    Ok(r.word(4) as i32)
}

fn connect(s: i32, to: &SocketAddr) -> Done<What> {
    let (kind, n) = flat(to);
    let mut r = Answer::new();
    // SAFETY: the host's function, given an address's numbers.
    unsafe {
        tcp::start_connect(
            s,
            the_network(),
            kind,
            n[0],
            n[1],
            n[2],
            n[3],
            n[4],
            n[5],
            n[6],
            n[7],
            n[8],
            n[9],
            n[10],
            r.to(),
        )
    };
    done(&r, 1).map_err(status)?;
    let r = finished(s, tcp::finish_connect, 4, tcp::subscribe)?;
    Ok(What::Stream(s, r.word(4) as i32, r.word(8) as i32))
}

/// A stream's failure, at `at`: whether the other side closed it.
fn ended(r: &Answer, at: usize) -> bool {
    if r.byte(at) == 0 {
        // SAFETY: the error is ours, and nothing more is asked of it.
        unsafe { crate::component::error::drop(r.word(at + 4) as i32) };
        return false;
    }
    true
}

fn on_socket<'a>(
    op: i64,
    s: &Used,
    mut w: impl Iterator<Item = &'a str>,
    a: &str,
    b: &[u8],
    out: &mut Vec<u8>,
) -> Done {
    let mut r = Answer::new();
    match op {
        ACCEPT => {
            let What::Listener(l) = s.get().what else { return Err(OTHER) };
            loop {
                // SAFETY: the host's functions, on a socket that lives.
                unsafe { tcp::accept(l, r.to()) };
                match done(&r, 4) {
                    Ok(()) => break,
                    // SAFETY: as above.
                    Err(WOULD_BLOCK) => s.wait(unsafe { tcp::subscribe(l) })?,
                    // The connection was lost before it was taken.
                    Err(CONNECTION_ABORTED | 15) => {}
                    Err(e) => return Err(status(e)),
                }
            }
            let new = r.word(4) as i32;
            let mut from = Answer::new();
            // SAFETY: as above.
            unsafe { tcp::remote(new, from.to()) };
            let handle = add(What::Stream(new, r.word(8) as i32, r.word(12) as i32));
            say(out, format_args!("{handle} "));
            match done(&from, 4) {
                Ok(()) => say_address(out, &read_address(&from.0[4..])),
                Err(_) => say(out, format_args!("4 0.0.0.0 0")),
            }
            Ok(())
        }
        READ => {
            let (_, i, _) = s.stream()?;
            let max = number(w.next()).clamp(1, 16 << 20) as u64;
            loop {
                // SAFETY: as above.
                unsafe { streams::read(i, max, r.to()) };
                if r.byte(0) != 0 {
                    return if ended(&r, 4) { Ok(()) } else { Err(CONNECTION_RESET) };
                }
                let some = r.bytes(4);
                if some.len > 0 {
                    out.extend_from_slice(some.get());
                    return Ok(());
                }
                // SAFETY: as above.
                s.wait(unsafe { streams::input_subscribe(i) })?;
            }
        }
        WRITE => {
            let (_, _, o) = s.stream()?;
            let mut at = 0;
            while at < b.len() {
                // SAFETY: as above; writes no more than the host has room for.
                unsafe {
                    streams::check_write(o, r.to());
                    if r.byte(0) != 0 {
                        return Err(if ended(&r, 8) { BROKEN_PIPE } else { CONNECTION_RESET });
                    }
                    let some = (b.len() - at).min(r.long(8) as usize);
                    if some == 0 {
                        s.wait(streams::output_subscribe(o))?;
                        continue;
                    }
                    streams::write(o, b.as_ptr().add(at), some, r.to());
                    if r.byte(0) != 0 {
                        return Err(if ended(&r, 4) { BROKEN_PIPE } else { CONNECTION_RESET });
                    }
                    at += some;
                }
            }
            say(out, format_args!("{at}"));
            Ok(())
        }
        SHUTDOWN => {
            let (t, _, _) = s.stream()?;
            // SAFETY: as above.
            unsafe { tcp::shutdown(t, number(w.next()).clamp(0, 2) as i32, r.to()) };
            // A connection that is over already has nothing to shut.
            match done(&r, 1) {
                Ok(()) | Err(9) => Ok(()),
                Err(e) => Err(status(e)),
            }
        }
        LOCAL | PEER => {
            // SAFETY: as above.
            unsafe {
                match s.get().what {
                    What::Stream(t, ..) if op == PEER => tcp::remote(t, r.to()),
                    What::Stream(t, ..) | What::Listener(t) if op == LOCAL => tcp::local(t, r.to()),
                    What::Datagrams(u, ..) if op == LOCAL => udp::local(u, r.to()),
                    _ => return Err(25 * 10000),
                }
            }
            done(&r, 4).map_err(status)?;
            say_address(out, &read_address(&r.0[4..]));
            Ok(())
        }
        OPTION => {
            // 1 no delay, which these sockets decide themselves; 2
            // keep-alive.
            let (t, _, _) = s.stream()?;
            if number(w.next()) != 2 {
                return Ok(());
            }
            // SAFETY: as above.
            unsafe { tcp::keep_alive(t, (number(w.next()) != 0) as i32, r.to()) };
            done(&r, 1).map_err(status)
        }
        SEND_TO => {
            let (_, _, o) = s.datagrams()?;
            let to = address(a.split_once(' ').map_or("", |t| t.1))?;
            loop {
                // SAFETY: as above.
                unsafe { udp::check_send(o, r.to()) };
                done(&r, 8).map_err(status)?;
                if r.long(8) > 0 {
                    break;
                }
                // SAFETY: as above.
                s.wait(unsafe { udp::outgoing_subscribe(o) })?;
            }
            let mut one = Datagram([0; 44]);
            one.0[0..4].copy_from_slice(&(b.as_ptr() as u32).to_le_bytes());
            one.0[4..8].copy_from_slice(&(b.len() as u32).to_le_bytes());
            one.0[8] = 1;
            write_address(&to, &mut one.0[12..44]);
            // SAFETY: a list of one `outgoing-datagram`.
            unsafe { udp::send(o, one.0.as_ptr(), 1, r.to()) };
            done(&r, 8).map_err(status)?;
            say(out, format_args!("{}", b.len()));
            Ok(())
        }
        _ => {
            let (_, i, _) = s.datagrams()?;
            let max = number(w.next()).clamp(1, 16 << 20) as usize;
            loop {
                // SAFETY: as above.
                unsafe { udp::receive(i, 1, r.to()) };
                done(&r, 4).map_err(status)?;
                if r.word(8) > 0 {
                    break;
                }
                // SAFETY: as above.
                s.wait(unsafe { udp::incoming_subscribe(i) })?;
            }
            let all = Bytes { at: r.word(4) as usize, len: 40 * r.word(8) as usize };
            let d = all.get();
            let word = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]) as usize;
            let data = Bytes { at: word(0), len: word(4) };
            // The sender, a line, then the bytes.
            say_address(out, &read_address(&d[8..40]));
            out.push(b'\n');
            out.extend_from_slice(&data.get()[..data.len.min(max)]);
            Ok(())
        }
    }
}

/// An `outgoing-datagram`.
#[repr(C, align(4))]
struct Datagram([u8; 44]);

/// The addresses a name has, one a line, IPv4 first.
fn resolve(host: &str, out: &mut Vec<u8>) -> Done {
    if host.is_empty() || host.len() > 253 {
        return Err(HOST_NOT_FOUND);
    }
    let mut r = Answer::new();
    // SAFETY: the host's functions, given what they ask for.
    unsafe { names::resolve(the_network(), host.as_ptr(), host.len(), r.to()) };
    done(&r, 4).map_err(status)?;
    let s = r.word(4) as i32;
    let mut late = Vec::new();
    let failed = loop {
        let mut r = Answer::new();
        // SAFETY: as above.
        unsafe { names::next(s, r.to()) };
        match done(&r, 2) {
            // SAFETY: as above.
            Err(WOULD_BLOCK) => match ready(unsafe { names::subscribe(s) }) {
                Ok(()) => continue,
                Err(e) => break Err(e),
            },
            Err(e) => break Err(status(e)),
            Ok(()) if r.byte(2) == 0 => break Ok(()),
            Ok(()) if r.byte(4) == 0 => {
                say(out, format_args!("4 {}\n", Ipv4Addr::new(r.byte(6), r.byte(7), r.byte(8), r.byte(9))))
            }
            Ok(()) => say(&mut late, format_args!("6 {}\n", segments(&r.0, 6))),
        }
    };
    // SAFETY: ours, and used no more.
    unsafe { names::drop(s) };
    out.extend_from_slice(&late);
    failed?;
    if out.is_empty() { Err(HOST_NOT_FOUND) } else { Ok(()) }
}
