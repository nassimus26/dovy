// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Sockets for the standard library's `net` package (chapter 17.2): TCP,
//! UDP and Unix sockets, and name resolution.
//!
//! The package reaches them through the entry of the `fs` package,
//! `dovy_rt_fs`, with operations numbered from [`FIRST`]: `a` holds the
//! descriptor and numbers, separated by spaces, or an address; `b` the
//! bytes to send. Results are bytes, not text. Sockets are non-blocking:
//! an operation that would block waits for its descriptor in the fiber
//! scheduler (`fiber::wait_fd`), so the fiber parks and its carrier runs
//! others. Resolving a name blocks in the system, so it runs on an I/O
//! thread (`fiber::offload`), as files do.
//!
//! Addresses go both ways as text: `4 127.0.0.1 8080`, `6 ::1 8080`, or
//! `u /path` for a Unix socket.

use crate::fs::Job;

/// The first operation of this module.
pub const FIRST: i64 = 40;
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
/// The operations that move bytes, for the I/O counters of `fs.rs`.
pub const READ_OP: i64 = READ;
pub const WRITE_OP: i64 = WRITE;
pub const SEND_TO_OP: i64 = SEND_TO;
pub const RECEIVE_FROM_OP: i64 = RECEIVE_FROM;

/// The kinds of failure past those of `fs` (`IoErrorKind` counted from 1),
/// in the order of the package's `NetErrorKind`.
const CONNECTION_REFUSED: i64 = 20;
const CONNECTION_RESET: i64 = 21;
const ADDRESS_IN_USE: i64 = 22;
const ADDRESS_NOT_AVAILABLE: i64 = 23;
const BROKEN_PIPE: i64 = 24;
const NOT_CONNECTED: i64 = 25;
const TIMED_OUT: i64 = 26;
const HOST_UNREACHABLE: i64 = 27;
const NETWORK_UNREACHABLE: i64 = 28;
const HOST_NOT_FOUND: i64 = 29;
const INVALID_ADDRESS: i64 = 30;
/// The fiber was cancelled while it waited: the package fails with the
/// cancellation.
const CANCELLED: i64 = 31;

/// Whether `op` is resolution, the one operation that blocks in the system.
pub fn blocks(op: i64) -> bool {
    op == RESOLVE
}

/// Whether `op` gives bytes rather than text.
pub fn binary(op: i64) -> bool {
    op == READ || op == RECEIVE_FROM
}

pub fn run(job: &mut Job) {
    imp::run(job);
}

#[cfg(any(unix, windows))]
pub(crate) use imp::{go_home, read_small, send_small};

/// Start Winsock, once.
#[cfg(windows)]
pub(crate) fn start_winsock() {
    imp::os::startup();
}

#[cfg(any(unix, windows))]
mod imp {
    use super::*;
    use core::ffi::c_int;

    #[cfg(unix)]
    pub(super) mod os {
        use core::ffi::{c_char, c_int, c_void};

        /// A socket: a descriptor.
        pub type Sock = c_int;
        pub const INVALID: Sock = -1;

        unsafe extern "C" {
            pub fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
            pub fn connect(fd: c_int, addr: *const u8, len: u32) -> c_int;
            pub fn bind(fd: c_int, addr: *const u8, len: u32) -> c_int;
            pub fn listen(fd: c_int, backlog: c_int) -> c_int;
            pub fn accept(fd: c_int, addr: *mut u8, len: *mut u32) -> c_int;
            pub fn recv(fd: c_int, buf: *mut c_void, len: usize, flags: c_int) -> isize;
            pub fn send(fd: c_int, buf: *const c_void, len: usize, flags: c_int) -> isize;
            pub fn sendto(fd: c_int, buf: *const c_void, len: usize, flags: c_int, addr: *const u8, alen: u32)
            -> isize;
            pub fn recvfrom(
                fd: c_int,
                buf: *mut c_void,
                len: usize,
                flags: c_int,
                addr: *mut u8,
                alen: *mut u32,
            ) -> isize;
            pub fn close(fd: c_int) -> c_int;
            pub fn shutdown(fd: c_int, how: c_int) -> c_int;
            pub fn getsockname(fd: c_int, addr: *mut u8, len: *mut u32) -> c_int;
            pub fn getpeername(fd: c_int, addr: *mut u8, len: *mut u32) -> c_int;
            pub fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int;
            pub fn getsockopt(fd: c_int, level: c_int, name: c_int, value: *mut c_void, len: *mut u32) -> c_int;
            pub fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
            pub fn inet_pton(family: c_int, text: *const c_char, out: *mut c_void) -> c_int;
            pub fn inet_ntop(family: c_int, addr: *const c_void, out: *mut c_char, len: u32) -> *const c_char;
            pub fn getaddrinfo(
                node: *const c_char,
                service: *const c_char,
                hints: *const u8,
                res: *mut *mut AddrInfo,
            ) -> c_int;
            pub fn freeaddrinfo(res: *mut AddrInfo);
            pub fn strlen(s: *const c_char) -> usize;
            #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
            #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
            #[cfg_attr(target_os = "freebsd", link_name = "__error")]
            #[cfg_attr(target_os = "android", link_name = "__errno")]
            pub fn errno_location() -> *mut c_int;
        }

        /// `struct addrinfo`: the BSDs put the name before the address,
        /// Linux after.
        #[repr(C)]
        pub struct AddrInfo {
            pub flags: c_int,
            pub family: c_int,
            pub socktype: c_int,
            pub protocol: c_int,
            pub addrlen: u32,
            #[cfg(not(target_os = "linux"))]
            pub canonname: *mut c_char,
            pub addr: *const u8,
            #[cfg(target_os = "linux")]
            pub canonname: *mut c_char,
            pub next: *mut AddrInfo,
        }

        #[cfg(any(target_os = "linux", target_os = "android"))]
        pub mod c {
            pub const AF_INET6: i32 = 10;
            pub const SOCK_NONBLOCK: i32 = 0o4000;
            pub const SOCK_CLOEXEC: i32 = 0o2000000;
            pub const SOL_SOCKET: i32 = 1;
            pub const SO_REUSEADDR: i32 = 2;
            pub const SO_ERROR: i32 = 4;
            pub const SO_KEEPALIVE: i32 = 9;
            pub const SO_BROADCAST: i32 = 6;
            pub const IPV6_V6ONLY: i32 = 26;
            pub const IPPROTO_IPV6: i32 = 41;
            pub const EAGAIN: i32 = 11;
            pub const EINPROGRESS: i32 = 115;
            pub const MSG_NOSIGNAL: i32 = 0x4000;
            pub const ECONNREFUSED: i32 = 111;
            pub const ECONNRESET: i32 = 104;
            pub const EADDRINUSE: i32 = 98;
            pub const EADDRNOTAVAIL: i32 = 99;
            pub const ENOTCONN: i32 = 107;
            pub const ETIMEDOUT: i32 = 110;
            pub const EHOSTUNREACH: i32 = 113;
            pub const ENETUNREACH: i32 = 101;
            pub const ECONNABORTED: i32 = 103;
            pub const EINTR: i32 = 4;
            pub const EPIPE: i32 = 32;
            pub const ENOENT: i32 = 2;
            pub const EPERM: i32 = 1;
            pub const EACCES: i32 = 13;
            pub const EBADF: i32 = 9;
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        pub mod c {
            #[cfg(target_os = "freebsd")]
            pub const AF_INET6: i32 = 28;
            #[cfg(not(target_os = "freebsd"))]
            pub const AF_INET6: i32 = 30;
            pub const SOL_SOCKET: i32 = 0xffff;
            pub const SO_REUSEADDR: i32 = 4;
            pub const SO_ERROR: i32 = 0x1007;
            pub const SO_KEEPALIVE: i32 = 8;
            pub const SO_BROADCAST: i32 = 0x20;
            pub const SO_NOSIGPIPE: i32 = 0x1022;
            pub const IPV6_V6ONLY: i32 = 27;
            pub const IPPROTO_IPV6: i32 = 41;
            pub const EAGAIN: i32 = 35;
            pub const EINPROGRESS: i32 = 36;
            pub const MSG_NOSIGNAL: i32 = 0;
            pub const ECONNREFUSED: i32 = 61;
            pub const ECONNRESET: i32 = 54;
            pub const EADDRINUSE: i32 = 48;
            pub const EADDRNOTAVAIL: i32 = 49;
            pub const ENOTCONN: i32 = 57;
            pub const ETIMEDOUT: i32 = 60;
            pub const EHOSTUNREACH: i32 = 65;
            pub const ENETUNREACH: i32 = 51;
            pub const ECONNABORTED: i32 = 53;
            pub const EINTR: i32 = 4;
            pub const EPIPE: i32 = 32;
            pub const ENOENT: i32 = 2;
            pub const EPERM: i32 = 1;
            pub const EACCES: i32 = 13;
            pub const EBADF: i32 = 9;
            pub const F_SETFL: i32 = 4;
            pub const F_SETFD: i32 = 2;
            pub const O_NONBLOCK: i32 = 4;
        }

        pub fn errno() -> i32 {
            // SAFETY: errno is thread-local and always readable.
            unsafe { *errno_location() }
        }

        /// A new non-blocking socket, closed on exec, or `INVALID`.
        pub fn open(family: c_int, kind: c_int) -> Sock {
            // SAFETY: plain system calls.
            unsafe {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                let fd = socket(family, kind | c::SOCK_NONBLOCK | c::SOCK_CLOEXEC, 0);
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                let fd = socket(family, kind, 0);
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                if fd >= 0 {
                    setup_accepted(fd);
                }
                fd
            }
        }

        /// Make a socket `accept` gave non-blocking and closed on exec.
        pub fn setup_accepted(fd: Sock) {
            // SAFETY: plain system calls on the descriptor.
            unsafe {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                {
                    fcntl(fd, 4, 0o4000);
                    fcntl(fd, 2, 1);
                }
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                {
                    fcntl(fd, c::F_SETFL, c::O_NONBLOCK);
                    fcntl(fd, c::F_SETFD, 1);
                    let one: c_int = 1;
                    setsockopt(fd, c::SOL_SOCKET, c::SO_NOSIGPIPE, (&raw const one).cast(), 4);
                }
            }
        }

        /// The system's `inet_ntop`.
        pub unsafe fn ntop(family: c_int, addr: *const c_void, out: *mut c_char, len: u32) -> *const c_char {
            // SAFETY: the caller's.
            unsafe { inet_ntop(family, addr, out, len) }
        }

        /// UDP sockets need nothing more.
        pub fn setup_udp(_: Sock) {}

        /// A refused connection fails at once here already.
        pub fn refuse_fast(_: Sock) {}

        pub fn startup() {}
    }

    /// Winsock: the calls of the BSD sockets, with sockets that are
    /// handles, errors from `WSAGetLastError` and lengths that are `int`.
    #[cfg(windows)]
    pub(crate) mod os {
        use core::ffi::{c_char, c_int, c_void};
        use core::sync::atomic::{AtomicU8, Ordering};

        /// A socket: a handle.
        pub type Sock = usize;
        pub const INVALID: Sock = !0;

        #[link(name = "ws2_32")]
        unsafe extern "system" {
            fn WSAStartup(version: u16, data: *mut u8) -> c_int;
            fn WSAGetLastError() -> c_int;
            fn socket(af: c_int, kind: c_int, protocol: c_int) -> Sock;
            fn ioctlsocket(s: Sock, cmd: i32, arg: *mut u32) -> c_int;
            fn WSAIoctl(
                s: Sock,
                code: u32,
                input: *const c_void,
                input_len: u32,
                output: *mut c_void,
                output_len: u32,
                returned: *mut u32,
                overlapped: *mut c_void,
                routine: *const c_void,
            ) -> c_int;
            pub fn connect(s: Sock, addr: *const u8, len: u32) -> c_int;
            pub fn bind(s: Sock, addr: *const u8, len: u32) -> c_int;
            pub fn listen(s: Sock, backlog: c_int) -> c_int;
            #[link_name = "accept"]
            fn ws_accept(s: Sock, addr: *mut u8, len: *mut u32) -> Sock;
            #[link_name = "recv"]
            fn ws_recv(s: Sock, buf: *mut c_void, len: c_int, flags: c_int) -> c_int;
            #[link_name = "send"]
            fn ws_send(s: Sock, buf: *const c_void, len: c_int, flags: c_int) -> c_int;
            #[link_name = "sendto"]
            fn ws_sendto(s: Sock, buf: *const c_void, len: c_int, flags: c_int, addr: *const u8, alen: u32) -> c_int;
            #[link_name = "recvfrom"]
            fn ws_recvfrom(s: Sock, buf: *mut c_void, len: c_int, flags: c_int, addr: *mut u8, alen: *mut u32)
            -> c_int;
            fn closesocket(s: Sock) -> c_int;
            pub fn shutdown(s: Sock, how: c_int) -> c_int;
            pub fn getsockname(s: Sock, addr: *mut u8, len: *mut u32) -> c_int;
            pub fn getpeername(s: Sock, addr: *mut u8, len: *mut u32) -> c_int;
            pub fn setsockopt(s: Sock, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int;
            pub fn getsockopt(s: Sock, level: c_int, name: c_int, value: *mut c_void, len: *mut u32) -> c_int;
            pub fn inet_pton(family: c_int, text: *const c_char, out: *mut c_void) -> c_int;
            fn inet_ntop(family: c_int, addr: *const c_void, out: *mut c_char, len: usize) -> *const c_char;
            pub fn getaddrinfo(
                node: *const c_char,
                service: *const c_char,
                hints: *const u8,
                res: *mut *mut AddrInfo,
            ) -> c_int;
            pub fn freeaddrinfo(res: *mut AddrInfo);
        }

        unsafe extern "C" {
            pub fn strlen(s: *const c_char) -> usize;
        }

        /// `ADDRINFOA`: the name before the address, the length a `size_t`.
        #[repr(C)]
        pub struct AddrInfo {
            pub flags: c_int,
            pub family: c_int,
            pub socktype: c_int,
            pub protocol: c_int,
            pub addrlen: usize,
            pub canonname: *mut c_char,
            pub addr: *const u8,
            pub next: *mut AddrInfo,
        }

        /// The `WSAE` codes, under the names of their `errno` twins.
        pub mod c {
            pub const AF_INET6: i32 = 23;
            pub const SOL_SOCKET: i32 = 0xffff;
            pub const SO_REUSEADDR: i32 = 4;
            pub const SO_ERROR: i32 = 0x1007;
            pub const SO_KEEPALIVE: i32 = 8;
            pub const SO_BROADCAST: i32 = 0x20;
            pub const IPV6_V6ONLY: i32 = 27;
            pub const IPPROTO_IPV6: i32 = 41;
            /// `WSAEWOULDBLOCK`, which a non-blocking `connect` gives too.
            pub const EAGAIN: i32 = 10035;
            pub const EINPROGRESS: i32 = 10035;
            pub const MSG_NOSIGNAL: i32 = 0;
            pub const ECONNREFUSED: i32 = 10061;
            pub const ECONNRESET: i32 = 10054;
            pub const EADDRINUSE: i32 = 10048;
            pub const EADDRNOTAVAIL: i32 = 10049;
            pub const ENOTCONN: i32 = 10057;
            pub const ETIMEDOUT: i32 = 10060;
            pub const EHOSTUNREACH: i32 = 10065;
            pub const ENETUNREACH: i32 = 10051;
            pub const EINTR: i32 = 10004;
            /// Sending after a shutdown: `WSAESHUTDOWN`.
            pub const EPIPE: i32 = 10058;
            pub const ECONNABORTED: i32 = 10053;
            pub const ENOENT: i32 = 2;
            pub const EPERM: i32 = 10013;
            pub const EACCES: i32 = 10013;
            /// `WSAENOTSOCK`.
            pub const EBADF: i32 = 10038;
        }

        /// 0 before Winsock starts, 1 while one thread starts it, 2 after.
        static STARTED: AtomicU8 = AtomicU8::new(0);

        /// Start Winsock, once; a thread that comes while another starts
        /// it waits until it has, so that no socket call sees
        /// `WSANOTINITIALISED`.
        pub fn startup() {
            match STARTED.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    let mut data = [0u8; 512];
                    // SAFETY: `data` has room for `WSADATA`.
                    unsafe { WSAStartup(0x0202, data.as_mut_ptr()) };
                    STARTED.store(2, Ordering::Release);
                }
                Err(_) => {
                    while STARTED.load(Ordering::Acquire) != 2 {
                        core::hint::spin_loop();
                    }
                }
            }
        }

        pub fn errno() -> i32 {
            // SAFETY: no preconditions.
            unsafe { WSAGetLastError() }
        }

        /// A new non-blocking socket, not inherited, or `INVALID`.
        pub fn open(family: c_int, kind: c_int) -> Sock {
            startup();
            // SAFETY: plain calls.
            unsafe {
                let s = socket(family, kind, 0);
                if s != INVALID {
                    setup_accepted(s);
                }
                s
            }
        }

        /// Sockets `accept` gives inherit non-blocking from their listener;
        /// set it anyway.
        pub fn setup_accepted(s: Sock) {
            let mut one: u32 = 1;
            // SAFETY: `FIONBIO` takes a `u_long`.
            unsafe { ioctlsocket(s, 0x8004667e_u32 as i32, &raw mut one) };
        }

        /// A connection this machine refuses fails at once, as on other
        /// systems: Windows sends its SYN again twice after a reset, which
        /// makes every refused connection take 2 s (a cluster's node that
        /// probes a lost peer on the same machine waited that long each
        /// time). For loopback addresses only: elsewhere the repeated SYN
        /// is what carries a connection over a lossy network.
        pub fn refuse_fast(s: Sock) {
            // TCP_INITIAL_RTO_PARAMETERS: the RTT unspecified (0xFFFF), and
            // TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS (0xFE).
            let params: [u8; 4] = [0xFF, 0xFF, 0xFE, 0];
            let mut returned = 0u32;
            // SAFETY: `SIO_TCP_INITIAL_RTO` takes the structure: 4 bytes
            // with its padding.
            unsafe {
                WSAIoctl(
                    s,
                    0x98000011,
                    params.as_ptr().cast(),
                    4,
                    core::ptr::null_mut(),
                    0,
                    &raw mut returned,
                    core::ptr::null_mut(),
                    core::ptr::null(),
                )
            };
        }

        /// A UDP socket does not fail its next receive because an earlier
        /// send drew an ICMP port unreachable (`SIO_UDP_CONNRESET` off).
        pub fn setup_udp(s: Sock) {
            let off: i32 = 0;
            let mut returned = 0u32;
            // SAFETY: the ioctl takes a `BOOL`.
            unsafe {
                WSAIoctl(
                    s,
                    0x9800000C,
                    (&raw const off).cast(),
                    4,
                    core::ptr::null_mut(),
                    0,
                    &raw mut returned,
                    core::ptr::null_mut(),
                    core::ptr::null(),
                )
            };
        }

        pub unsafe fn accept(s: Sock, addr: *mut u8, len: *mut u32) -> Sock {
            // SAFETY: the caller's.
            unsafe { ws_accept(s, addr, len) }
        }

        pub unsafe fn recv(s: Sock, buf: *mut c_void, len: usize, flags: c_int) -> isize {
            // SAFETY: the caller's.
            unsafe { ws_recv(s, buf, len.min(i32::MAX as usize) as c_int, flags) as isize }
        }

        /// The most one `send` hands over. Windows takes all it is given while
        /// its own buffer has room, however much that is: an answer of 32 MB
        /// would count as written to a client that reads none of it.
        const MOST_SENT: usize = 256 * 1024;

        pub unsafe fn send(s: Sock, buf: *const c_void, len: usize, flags: c_int) -> isize {
            // SAFETY: the caller's.
            unsafe { ws_send(s, buf, len.min(MOST_SENT) as c_int, flags) as isize }
        }

        pub unsafe fn sendto(
            s: Sock,
            buf: *const c_void,
            len: usize,
            flags: c_int,
            addr: *const u8,
            alen: u32,
        ) -> isize {
            // SAFETY: the caller's.
            unsafe { ws_sendto(s, buf, len.min(i32::MAX as usize) as c_int, flags, addr, alen) as isize }
        }

        pub unsafe fn recvfrom(
            s: Sock,
            buf: *mut c_void,
            len: usize,
            flags: c_int,
            addr: *mut u8,
            alen: *mut u32,
        ) -> isize {
            // SAFETY: the caller's.
            unsafe { ws_recvfrom(s, buf, len.min(i32::MAX as usize) as c_int, flags, addr, alen) as isize }
        }

        pub unsafe fn close(s: Sock) -> c_int {
            // SAFETY: the caller's.
            unsafe { closesocket(s) }
        }

        pub unsafe fn ntop(family: c_int, addr: *const c_void, out: *mut c_char, len: u32) -> *const c_char {
            // SAFETY: the caller's.
            unsafe { inet_ntop(family, addr, out, len as usize) }
        }
    }

    use os::*;

    const AF_UNIX: c_int = 1;
    const AF_INET: c_int = 2;
    const SOCK_STREAM: c_int = 1;
    const SOCK_DGRAM: c_int = 2;
    const IPPROTO_TCP: c_int = 6;
    /// `TCP_NODELAY` is 1 everywhere.
    const TCP_NODELAY: c_int = 1;

    /// The status of the failure `e` is.
    fn status(e: i32) -> i64 {
        let kind = match e {
            e if e == c::ENOENT => 1,
            e if e == c::EPERM || e == c::EACCES => 2,
            e if e == c::ECONNREFUSED => CONNECTION_REFUSED,
            e if e == c::ECONNRESET => CONNECTION_RESET,
            e if e == c::EADDRINUSE => ADDRESS_IN_USE,
            e if e == c::EADDRNOTAVAIL => ADDRESS_NOT_AVAILABLE,
            e if e == c::EPIPE => BROKEN_PIPE,
            e if e == c::ENOTCONN => NOT_CONNECTED,
            e if e == c::ETIMEDOUT => TIMED_OUT,
            e if e == c::EHOSTUNREACH => HOST_UNREACHABLE,
            e if e == c::ENETUNREACH => NETWORK_UNREACHABLE,
            e if e == c::EBADF => 10,
            _ => 9,
        };
        // The system's code is kept below 10000: Winsock's run past it
        // (`WSAECONNREFUSED` is 10061), and would change the kind.
        kind * 10000 + i64::from(e) % 10000
    }

    fn failed() -> i64 {
        status(errno())
    }

    /// A socket address: room for any, and its length.
    struct Addr {
        bytes: [u8; 128],
        len: u32,
    }

    impl Addr {
        fn empty() -> Addr {
            Addr { bytes: [0; 128], len: 128 }
        }

        /// Whether it is an address of this machine's loopback: 127.0.0.0/8
        /// or `::1`.
        fn is_loopback(&self) -> bool {
            let f = self.family();
            if f == AF_INET {
                self.bytes[4] == 127
            } else if f == c::AF_INET6 {
                self.bytes[8..23].iter().all(|&b| b == 0) && self.bytes[23] == 1
            } else {
                false
            }
        }

        fn family(&self) -> c_int {
            #[cfg(not(any(any(target_os = "linux", target_os = "android"), windows)))]
            {
                c_int::from(self.bytes[1])
            }
            #[cfg(any(any(target_os = "linux", target_os = "android"), windows))]
            {
                c_int::from(u16::from_ne_bytes([self.bytes[0], self.bytes[1]]))
            }
        }

        fn set_family(&mut self, family: c_int, len: u32) {
            self.len = len;
            #[cfg(not(any(any(target_os = "linux", target_os = "android"), windows)))]
            {
                self.bytes[0] = len as u8;
                self.bytes[1] = family as u8;
            }
            #[cfg(any(any(target_os = "linux", target_os = "android"), windows))]
            {
                self.bytes[..2].copy_from_slice(&(family as u16).to_ne_bytes());
            }
        }
    }

    /// The words of `text`, separated by single spaces.
    fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
        text.split(|b| *b == b' ').filter(|w| !w.is_empty())
    }

    fn number(word: Option<&[u8]>) -> i64 {
        let Some(w) = word else { return -1 };
        let mut v: i64 = 0;
        if w.len() <= 18 {
            // As most are: it cannot overflow.
            for b in w {
                let digit = b.wrapping_sub(b'0');
                if digit > 9 {
                    return -1;
                }
                v = v * 10 + i64::from(digit);
            }
            return v;
        }
        for b in w {
            if !b.is_ascii_digit() {
                return -1;
            }
            v = v.saturating_mul(10).saturating_add(i64::from(b - b'0'));
        }
        v
    }

    /// The address `4 1.2.3.4 80`, `6 ::1 80` or `u /path`, as a socket
    /// address.
    fn parse_addr(text: &[u8]) -> Option<Addr> {
        let mut w = words(text);
        let kind = w.next()?;
        let mut a = Addr::empty();
        if kind == b"u" {
            // The path is the rest, spaces included.
            let path = text.get(2..)?;
            if path.len() >= 100 || path.contains(&0) {
                return None;
            }
            let start = 2;
            a.bytes[start..start + path.len()].copy_from_slice(path);
            a.set_family(AF_UNIX, (start + path.len() + 1) as u32);
            return Some(a);
        }
        let host = w.next()?;
        let port = number(w.next());
        if !(0..=65535).contains(&port) || host.len() >= 64 {
            return None;
        }
        let mut c_host = [0u8; 64];
        c_host[..host.len()].copy_from_slice(host);
        let port = (port as u16).to_be_bytes();
        // SAFETY: `c_host` is NUL-terminated; the outputs have room.
        unsafe {
            if kind == b"4" {
                a.set_family(AF_INET, 16);
                a.bytes[2..4].copy_from_slice(&port);
                if inet_pton(AF_INET, c_host.as_ptr().cast(), a.bytes.as_mut_ptr().add(4).cast()) != 1 {
                    return None;
                }
            } else if kind == b"6" {
                a.set_family(c::AF_INET6, 28);
                a.bytes[2..4].copy_from_slice(&port);
                if inet_pton(c::AF_INET6, c_host.as_ptr().cast(), a.bytes.as_mut_ptr().add(8).cast()) != 1 {
                    return None;
                }
            } else {
                return None;
            }
        }
        Some(a)
    }

    /// The text of a socket address, as `parse_addr` reads it.
    fn push_addr(job: &mut Job, a: &Addr) {
        let family = a.family();
        let mut text = [0u8; 64];
        // SAFETY: the address holds the family's structure; `text` has room.
        unsafe {
            if family == AF_INET {
                ntop(AF_INET, a.bytes.as_ptr().add(4).cast(), text.as_mut_ptr().cast(), 64);
                job.push(b"4 ");
            } else if family == c::AF_INET6 {
                ntop(c::AF_INET6, a.bytes.as_ptr().add(8).cast(), text.as_mut_ptr().cast(), 64);
                job.push(b"6 ");
            } else {
                job.push(b"u ");
                // The system says how long the address is, which may be more
                // than it had room for.
                let path = &a.bytes[2..(a.len as usize).clamp(2, a.bytes.len())];
                let end = path.iter().position(|b| *b == 0).unwrap_or(path.len());
                job.push(&path[..end]);
                return;
            }
            let n = strlen(text.as_ptr().cast());
            job.push(&text[..n]);
        }
        job.push(b" ");
        job.push_int(i64::from(u16::from_be_bytes([a.bytes[2], a.bytes[3]])));
    }

    /// A new non-blocking socket of `family` and `kind`, watched by the
    /// poller, and its handle; -1 with `job.status` set when that fails.
    fn new_socket(job: &mut Job, family: c_int, kind: c_int) -> (Sock, i64) {
        let fd = open(family, kind);
        if fd == INVALID {
            job.status = failed();
            return (INVALID, -1);
        }
        let handle = crate::fiber::watch_fd(fd as usize);
        if handle < 0 {
            // SAFETY: the new socket, closed once.
            unsafe { close(fd) };
            job.status = UNSUPPORTED_STATUS;
            return (INVALID, -1);
        }
        (fd, handle)
    }

    const UNSUPPORTED_STATUS: i64 = 8 * 10000;
    /// `IoErrorKind.Closed` of `fs`, `NetErrorKind.Closed` here.
    const CLOSED_STATUS: i64 = 10 * 10000;

    /// Wait until the socket is ready; false, with `job.status` set, when
    /// the fiber was cancelled or the socket closed meanwhile.
    fn wait(job: &mut Job, waits: &mut crate::fiber::Waits, write: bool) -> bool {
        match crate::fiber::wait_fd(waits, write) {
            crate::fiber::FdReady::Ready => true,
            crate::fiber::FdReady::Cancelled => {
                job.status = CANCELLED * 10000;
                false
            }
            crate::fiber::FdReady::Closed => {
                job.status = CLOSED_STATUS;
                false
            }
        }
    }

    /// Whether the socket, asked to connect, has not yet.
    fn connecting(fd: Sock) -> bool {
        let mut addr = Addr::empty();
        // SAFETY: `addr` has room for any address.
        unsafe { getpeername(fd, addr.bytes.as_mut_ptr(), &raw mut addr.len) != 0 && errno() == c::ENOTCONN }
    }

    /// Whether `accept` failed for the connection it was to give, not for
    /// the listener. Linux gives the network's errors of that connection.
    fn lost_connection(e: i32) -> bool {
        const EPROTO: i32 = 71;
        const ENETDOWN: i32 = 100;
        e == c::ECONNABORTED
            || (cfg!(any(target_os = "linux", target_os = "android"))
                && (e == EPROTO || e == ENETDOWN || e == c::ENETUNREACH || e == c::EHOSTUNREACH))
    }

    /// Close the socket `handle`; nothing if it was closed already.
    fn close_handle(handle: i64) {
        let fd = (handle & 0xFFFF_FFFF) as Sock;
        if crate::fiber::forget_fd(handle) {
            crate::fiber::unused_fd(handle);
            // SAFETY: the package's descriptor, closed once.
            unsafe { close(fd) };
        }
    }

    /// The socket the next word names, or `None` with `job.status` set
    /// when it is closed.
    fn socket_of<'a>(job: &mut Job, w: &mut impl Iterator<Item = &'a [u8]>) -> Option<(Sock, crate::fiber::Waits)> {
        let handle = number(w.next());
        match crate::fiber::fd_of(handle) {
            Some((fd, waits)) => Some((fd as Sock, waits)),
            None => {
                job.status = CLOSED_STATUS;
                None
            }
        }
    }

    /// The connection whose handle `a` holds is served from now on.
    pub fn go_home(a: &[u8]) {
        crate::fiber::go_home(number(words(a).next()));
    }

    /// `READ` with room for no more than `SMALL` bytes, as a server reads
    /// requests: into memory of the carrier, then a string as long as what
    /// came. Its status and that string, or `None` when more is asked for.
    pub fn read_small(a: &[u8]) -> Option<(i64, crate::Str)> {
        const EMPTY: crate::Str = crate::Str { ptr: core::ptr::null(), len: 0 };
        let at = a.iter().position(|b| *b == b' ')?;
        let (handle, max) = (number(Some(&a[..at])), number(Some(&a[at + 1..])));
        if !(1..=crate::fiber::SMALL as i64).contains(&max) {
            return None;
        }
        let Some((fd, mut waits)) = crate::fiber::fd_of(handle) else { return Some((CLOSED_STATUS, EMPTY)) };
        // Nothing came since the last read took all there was.
        let mut waiting = waits.dry;
        loop {
            if waiting {
                match crate::fiber::wait_fd(&mut waits, false) {
                    crate::fiber::FdReady::Ready => {}
                    crate::fiber::FdReady::Cancelled => return Some((CANCELLED * 10000, EMPTY)),
                    crate::fiber::FdReady::Closed => return Some((CLOSED_STATUS, EMPTY)),
                }
            }
            let room = crate::fiber::scratch();
            // SAFETY: `room` has space for `max` bytes, and this fiber keeps
            // its carrier until they are copied.
            let n = unsafe { recv(fd as Sock, room.cast(), max as usize, 0) };
            if n >= 0 {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                if n > 0 && (n as i64) < max {
                    crate::fiber::read_all(&waits);
                }
                // SAFETY: as above; `n` bytes were written.
                let bytes = unsafe { core::slice::from_raw_parts(room, n as usize) };
                return Some((0, crate::new_str(bytes.len(), |dst| dst.copy_from_slice(bytes))));
            }
            let e = errno();
            waiting = e == c::EAGAIN;
            if !waiting && e != c::EINTR {
                return Some((status(e), EMPTY));
            }
        }
    }

    /// Send `b` to the socket named by `a` in one step: the status, and how
    /// much of `b` left. When it is not all of it the rest takes the usual
    /// way, which waits.
    pub fn send_small(a: &[u8], b: &[u8]) -> (i64, usize) {
        let Some((fd, waits)) = crate::fiber::fd_of(number(Some(a))) else { return (CLOSED_STATUS, 0) };
        // SAFETY: `b` holds that many bytes.
        let n = unsafe { send(fd as Sock, b.as_ptr().cast(), b.len(), c::MSG_NOSIGNAL) };
        let e = if n < 0 { errno() } else { 0 };
        drop(waits);
        if n < 0 && e != c::EAGAIN && e != c::EINTR {
            return (status(e), 0);
        }
        (0, n.max(0) as usize)
    }

    pub fn run(job: &mut Job) {
        // SAFETY: `a` is NUL-terminated.
        let a = unsafe { core::slice::from_raw_parts(job.a, strlen(job.a.cast())) };
        let mut w = words(a);
        match job.op {
            RESOLVE => resolve(job, a),
            CONNECT => {
                let Some(addr) = parse_addr(a) else {
                    job.status = INVALID_ADDRESS * 10000;
                    return;
                };
                let (fd, handle) = new_socket(job, addr.family(), SOCK_STREAM);
                if fd == INVALID {
                    return;
                }
                if addr.is_loopback() {
                    refuse_fast(fd);
                }
                // SAFETY: `addr` holds `len` bytes of a socket address.
                let r = unsafe { connect(fd, addr.bytes.as_ptr(), addr.len) };
                if r != 0 {
                    let e = errno();
                    if e != c::EINPROGRESS && e != c::EINTR {
                        job.status = status(e);
                        close_handle(handle);
                        return;
                    }
                    let mut waits = crate::fiber::Waits::new(handle);
                    let mut err: c_int = 0;
                    let waited = loop {
                        if !wait(job, &mut waits, true) {
                            break false;
                        }
                        let mut len: u32 = 4;
                        // SAFETY: `err` has room for the option.
                        unsafe { getsockopt(fd, c::SOL_SOCKET, c::SO_ERROR, (&raw mut err).cast(), &raw mut len) };
                        // Linux says a socket is ready as it is watched,
                        // before it connects, and anywhere the poller may
                        // still tell of the socket that had this number
                        // before: that is no answer yet.
                        if err != 0 || !connecting(fd) {
                            break true;
                        }
                    };
                    drop(waits);
                    if !waited {
                        close_handle(handle);
                        return;
                    }
                    if err != 0 {
                        job.status = status(err);
                        close_handle(handle);
                        return;
                    }
                }
                if addr.family() != AF_UNIX {
                    let one: c_int = 1;
                    // SAFETY: `one` is an int option.
                    unsafe { setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, (&raw const one).cast(), 4) };
                }
                job.push_int(handle);
            }
            LISTEN | UDP_BIND => {
                // `a`: the address, then the backlog for `LISTEN`.
                let (addr_text, backlog) = if job.op == LISTEN {
                    let cut = a.iter().rposition(|b| *b == b' ').unwrap_or(0);
                    (&a[..cut], number(a.get(cut + 1..)))
                } else {
                    (a, 0)
                };
                let Some(addr) = parse_addr(addr_text) else {
                    job.status = INVALID_ADDRESS * 10000;
                    return;
                };
                let kind = if job.op == LISTEN { SOCK_STREAM } else { SOCK_DGRAM };
                let (fd, handle) = new_socket(job, addr.family(), kind);
                if fd == INVALID {
                    return;
                }
                let one: c_int = 1;
                // SAFETY: options of int size; `addr` holds its length.
                unsafe {
                    // A listener takes back its port while the last one's
                    // connections still end. Not for datagrams: there the
                    // option lets several sockets have one port, even one
                    // the system picked, and only one receives. On Windows
                    // it lets another socket take the port; ports there are
                    // free again without it.
                    if kind == SOCK_STREAM && addr.family() != AF_UNIX && cfg!(unix) {
                        setsockopt(fd, c::SOL_SOCKET, c::SO_REUSEADDR, (&raw const one).cast(), 4);
                    }
                    if addr.family() == c::AF_INET6 {
                        // `::` takes IPv4 too.
                        let zero: c_int = 0;
                        setsockopt(fd, c::IPPROTO_IPV6, c::IPV6_V6ONLY, (&raw const zero).cast(), 4);
                    }
                    if kind == SOCK_DGRAM {
                        setsockopt(fd, c::SOL_SOCKET, c::SO_BROADCAST, (&raw const one).cast(), 4);
                        setup_udp(fd);
                    }
                    if bind(fd, addr.bytes.as_ptr(), addr.len) != 0
                        || (kind == SOCK_STREAM && listen(fd, backlog.clamp(1, 65535) as c_int) != 0)
                    {
                        job.status = failed();
                        close_handle(handle);
                        return;
                    }
                }
                job.push_int(handle);
            }
            ACCEPT => {
                let Some((fd, mut waits)) = socket_of(job, &mut w) else { return };
                loop {
                    let mut addr = Addr::empty();
                    // SAFETY: `addr` has room for any address.
                    let new = unsafe { accept(fd, addr.bytes.as_mut_ptr(), &raw mut addr.len) };
                    if new != INVALID {
                        setup_accepted(new);
                        if addr.family() != AF_UNIX {
                            let one: c_int = 1;
                            // SAFETY: an int option.
                            unsafe { setsockopt(new, IPPROTO_TCP, TCP_NODELAY, (&raw const one).cast(), 4) };
                        }
                        let new_handle = crate::fiber::watch_fd(new as usize);
                        if new_handle < 0 {
                            // SAFETY: the new descriptor, closed once.
                            unsafe { close(new) };
                            job.status = UNSUPPORTED_STATUS;
                            return;
                        }
                        job.push_int(new_handle);
                        job.push(b" ");
                        push_addr(job, &addr);
                        return;
                    }
                    let e = errno();
                    if e == c::EINTR || lost_connection(e) {
                        // Interrupted, or the connection lost before it
                        // was taken: take the next.
                        continue;
                    }
                    if e != c::EAGAIN {
                        job.status = status(e);
                        return;
                    }
                    if !wait(job, &mut waits, false) {
                        return;
                    }
                }
            }
            READ | RECEIVE_FROM => {
                let Some((fd, mut waits)) = socket_of(job, &mut w) else { return };
                let max = number(w.next()).clamp(1, 16 << 20) as usize;
                // Nothing came since the last read took all there was.
                if waits.dry && !wait(job, &mut waits, false) {
                    return;
                }
                job.reserve(max + 64);
                loop {
                    let mut addr = Addr::empty();
                    // SAFETY: the buffer has room for `max` bytes past the
                    // address text, which `RECEIVE_FROM` writes first.
                    let n = unsafe {
                        if job.op == READ {
                            recv(fd, job.out.cast(), max, 0)
                        } else {
                            recvfrom(fd, job.out.cast(), max, 0, addr.bytes.as_mut_ptr(), &raw mut addr.len)
                        }
                    };
                    if n >= 0 {
                        if job.op == READ {
                            job.len = n as usize;
                            #[cfg(any(target_os = "linux", target_os = "android"))]
                            if n > 0 && job.len < max {
                                crate::fiber::read_all(&waits);
                            }
                        } else {
                            // The sender, a line, then the bytes.
                            let bytes = n as usize;
                            let mut head = Job::scratch();
                            push_addr(&mut head, &addr);
                            head.push(b"\n");
                            let hl = head.len;
                            job.reserve(hl + bytes);
                            // SAFETY: the buffer holds `bytes` bytes; move
                            // them past the head, then write the head.
                            unsafe {
                                core::ptr::copy(job.out, job.out.add(hl), bytes);
                                core::ptr::copy_nonoverlapping(head.out, job.out, hl);
                            }
                            job.len = hl + bytes;
                            head.free();
                        }
                        return;
                    }
                    let e = errno();
                    if e == c::EINTR {
                        continue;
                    }
                    if e != c::EAGAIN {
                        job.status = status(e);
                        return;
                    }
                    if !wait(job, &mut waits, false) {
                        return;
                    }
                }
            }
            WRITE | SEND_TO => {
                // Before the descriptor is in use: a close waits for that.
                if job.together {
                    crate::fiber::let_ready_go_first();
                }
                let Some((fd, mut waits)) = socket_of(job, &mut w) else { return };
                let to = if job.op == SEND_TO {
                    let rest = a.iter().position(|b| *b == b' ').map_or(&a[a.len()..], |i| &a[i + 1..]);
                    let Some(addr) = parse_addr(rest) else {
                        job.status = INVALID_ADDRESS * 10000;
                        return;
                    };
                    Some(addr)
                } else {
                    None
                };
                let mut at = 0;
                while at < job.b_len || (at == 0 && job.b_len == 0 && to.is_some()) {
                    // SAFETY: `b` holds `b_len` bytes.
                    let n = unsafe {
                        match &to {
                            None => send(fd, job.b.add(at).cast(), job.b_len - at, c::MSG_NOSIGNAL),
                            Some(addr) => {
                                sendto(fd, job.b.cast(), job.b_len, c::MSG_NOSIGNAL, addr.bytes.as_ptr(), addr.len)
                            }
                        }
                    };
                    if n >= 0 {
                        if to.is_some() {
                            at = job.b_len.max(1);
                            break;
                        }
                        at += n as usize;
                        continue;
                    }
                    let e = errno();
                    if e == c::EINTR {
                        continue;
                    }
                    if e != c::EAGAIN {
                        job.status = status(e);
                        return;
                    }
                    if !wait(job, &mut waits, true) {
                        return;
                    }
                }
                job.push_int(at.min(job.b_len) as i64);
            }
            CLOSE => close_handle(number(w.next())),
            SHUTDOWN => {
                let Some((fd, _)) = socket_of(job, &mut w) else { return };
                let how = number(w.next()) as c_int;
                // SAFETY: a plain system call.
                if unsafe { shutdown(fd, how) } != 0 && errno() != c::ENOTCONN {
                    job.status = failed();
                }
            }
            LOCAL | PEER => {
                let Some((fd, _)) = socket_of(job, &mut w) else { return };
                let mut addr = Addr::empty();
                // SAFETY: `addr` has room for any address.
                let r = unsafe {
                    if job.op == LOCAL {
                        getsockname(fd, addr.bytes.as_mut_ptr(), &raw mut addr.len)
                    } else {
                        getpeername(fd, addr.bytes.as_mut_ptr(), &raw mut addr.len)
                    }
                };
                if r != 0 {
                    job.status = failed();
                    return;
                }
                push_addr(job, &addr);
            }
            OPTION => {
                // `socket option value`: 1 no delay, 2 keep-alive.
                let Some((fd, _)) = socket_of(job, &mut w) else { return };
                let which = number(w.next());
                let value = number(w.next()) as c_int;
                let (level, name) = match which {
                    1 => (IPPROTO_TCP, TCP_NODELAY),
                    _ => (c::SOL_SOCKET, c::SO_KEEPALIVE),
                };
                // SAFETY: an int option.
                if unsafe { setsockopt(fd, level, name, (&raw const value).cast(), 4) } != 0 {
                    job.status = failed();
                }
            }
            _ => job.status = UNSUPPORTED_STATUS,
        }
    }

    /// `a`: a host name. The addresses it has, one a line, IPv4 first.
    fn resolve(job: &mut Job, host: &[u8]) {
        startup();
        if host.is_empty() || host.len() > 253 {
            job.status = HOST_NOT_FOUND * 10000;
            return;
        }
        let mut res: *mut AddrInfo = core::ptr::null_mut();
        // `hints`: any family, stream sockets.
        let mut hints = [0u8; 64];
        hints[8..12].copy_from_slice(&SOCK_STREAM.to_ne_bytes());
        // SAFETY: `a` is NUL-terminated; `res` is freed below.
        let r = unsafe { getaddrinfo(job.a.cast(), core::ptr::null(), hints.as_ptr(), &raw mut res) };
        if r != 0 || res.is_null() {
            job.status = HOST_NOT_FOUND * 10000 + i64::from(r.unsigned_abs() % 10000);
            return;
        }
        let mut seen: [[u8; 64]; 16] = [[0; 64]; 16];
        let mut count = 0;
        for want in [AF_INET, c::AF_INET6] {
            let mut p = res;
            while !p.is_null() {
                // SAFETY: the list getaddrinfo made.
                let info = unsafe { &*p };
                p = info.next;
                if info.family != want || info.addr.is_null() {
                    continue;
                }
                let mut a = Addr::empty();
                let len = (info.addrlen as usize).min(128);
                // SAFETY: `addr` holds `addrlen` bytes.
                unsafe { core::ptr::copy_nonoverlapping(info.addr, a.bytes.as_mut_ptr(), len) };
                a.len = len as u32;
                let mut line = Job::scratch();
                push_addr(&mut line, &a);
                // SAFETY: `line` holds `len` bytes.
                let text = unsafe { core::slice::from_raw_parts(line.out, line.len) };
                // Without the port, once each.
                let cut = text.iter().rposition(|b| *b == b' ').unwrap_or(text.len());
                let text = &text[..cut];
                let mut key = [0u8; 64];
                let n = text.len().min(63);
                key[..n].copy_from_slice(&text[..n]);
                if count < 16 && !seen[..count].contains(&key) {
                    seen[count] = key;
                    count += 1;
                    job.push(text);
                    job.push(b"\n");
                }
                line.free();
            }
        }
        // SAFETY: from getaddrinfo, freed once.
        unsafe { freeaddrinfo(res) };
    }
}

/// The system's readiness interface: kqueue on macOS and the BSDs, epoll
/// on Linux and Android. Readiness is edge-triggered.
/// The last system call of this thread was cut short by a signal.
#[cfg(target_os = "linux")]
fn was_interrupted() -> bool {
    imp::os::errno() == 4
}

pub mod poll {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    mod imp {
        use core::ffi::c_int;

        #[repr(C)]
        struct Kevent {
            ident: usize,
            filter: i16,
            flags: u16,
            fflags: u32,
            data: isize,
            udata: *mut u8,
            #[cfg(target_os = "freebsd")]
            ext: [u64; 4],
        }

        unsafe extern "C" {
            fn kqueue() -> c_int;
            fn kevent(
                kq: c_int,
                changes: *const Kevent,
                n: c_int,
                events: *mut Kevent,
                m: c_int,
                t: *const u8,
            ) -> c_int;
        }

        const EVFILT_READ: i16 = -1;
        const EVFILT_WRITE: i16 = -2;
        const EV_ADD: u16 = 0x1;
        const EV_CLEAR: u16 = 0x20;
        const EV_EOF: u16 = 0x8000;
        const EV_ERROR: u16 = 0x4000;

        fn event(fd: usize, filter: i16) -> Kevent {
            Kevent {
                ident: fd,
                filter,
                flags: EV_ADD | EV_CLEAR,
                fflags: 0,
                data: 0,
                udata: core::ptr::null_mut(),
                #[cfg(target_os = "freebsd")]
                ext: [0; 4],
            }
        }

        pub fn create() -> i64 {
            // SAFETY: a plain system call.
            i64::from(unsafe { kqueue() })
        }

        pub fn add(handle: i64, fd: usize) -> bool {
            let changes = [event(fd, EVFILT_READ), event(fd, EVFILT_WRITE)];
            // SAFETY: two valid changes, no events asked for.
            unsafe { kevent(handle as c_int, changes.as_ptr(), 2, core::ptr::null_mut(), 0, core::ptr::null()) == 0 }
        }

        pub fn wait(handle: i64, out: &mut [(usize, bool, bool)]) -> usize {
            let mut events: [Kevent; 64] = core::array::from_fn(|_| event(0, 0));
            let m = out.len().min(64) as c_int;
            // SAFETY: room for `m` events; no timeout.
            let n = unsafe { kevent(handle as c_int, core::ptr::null(), 0, events.as_mut_ptr(), m, core::ptr::null()) };
            let n = n.max(0) as usize;
            for i in 0..n {
                let e = &events[i];
                let both = e.flags & (EV_EOF | EV_ERROR) != 0;
                out[i] = (e.ident, e.filter == EVFILT_READ || both, e.filter == EVFILT_WRITE || both);
            }
            n
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    mod imp {
        use core::ffi::c_int;

        #[cfg(target_os = "linux")]
        use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};

        #[cfg_attr(target_arch = "x86_64", repr(C, packed))]
        #[cfg_attr(not(target_arch = "x86_64"), repr(C))]
        #[derive(Clone, Copy)]
        struct EpollEvent {
            events: u32,
            data: u64,
        }

        unsafe extern "C" {
            fn epoll_create1(flags: c_int) -> c_int;
            fn epoll_ctl(epfd: c_int, op: c_int, fd: c_int, event: *mut EpollEvent) -> c_int;
            fn epoll_wait(epfd: c_int, events: *mut EpollEvent, max: c_int, timeout: c_int) -> c_int;
        }

        const EPOLLIN: u32 = 0x1;
        const EPOLLOUT: u32 = 0x4;
        const EPOLLERR: u32 = 0x8;
        const EPOLLHUP: u32 = 0x10;
        const EPOLLRDHUP: u32 = 0x2000;
        const EPOLLET: u32 = 1 << 31;

        pub fn create() -> i64 {
            // SAFETY: a plain system call; `EPOLL_CLOEXEC`.
            i64::from(unsafe { epoll_create1(0o2000000) })
        }

        pub fn add(handle: i64, fd: usize) -> bool {
            let mut e = EpollEvent { events: EPOLLIN | EPOLLOUT | EPOLLRDHUP | EPOLLET, data: fd as u64 };
            // SAFETY: a valid event.
            unsafe { epoll_ctl(handle as c_int, 1, fd as c_int, &raw mut e) == 0 }
        }

        /// Marks a part in the poller's events (`fiber::FD_PART`), where a
        /// socket has its descriptor.
        const A_PART: usize = 1 << (usize::BITS - 3);

        /// Watch the part `handle`, the `at`-th, in `top`: until all that is
        /// ready in it was taken, not once for each time something comes.
        pub fn add_part(top: i64, handle: i64, at: usize) -> bool {
            let mut e = EpollEvent { events: EPOLLIN, data: (A_PART | at) as u64 };
            // SAFETY: a valid event.
            unsafe { epoll_ctl(top as c_int, 1, handle as c_int, &raw mut e) == 0 }
        }

        /// Which part an event of the poller names, if it names one.
        pub fn part_of(what: usize) -> Option<usize> {
            (what & A_PART != 0).then_some(what & 0xFFFF)
        }

        pub fn wait(handle: i64, out: &mut [(usize, bool, bool)]) -> usize {
            wait_timeout(handle, out, -1)
        }

        /// What is ready now, without waiting: a carrier with nothing to
        /// run looks here before it sleeps, as Go's scheduler does. Each
        /// edge goes to one caller of `epoll_wait`, this one or the poller.
        pub fn wait_now(handle: i64, out: &mut [(usize, bool, bool)]) -> usize {
            wait_timeout(handle, out, 0)
        }

        fn wait_timeout(handle: i64, out: &mut [(usize, bool, bool)], timeout: c_int) -> usize {
            let mut events = [EpollEvent { events: 0, data: 0 }; 64];
            let m = out.len().min(64) as c_int;
            // SAFETY: room for `m` events.
            let n = unsafe { epoll_wait(handle as c_int, events.as_mut_ptr(), m, timeout) };
            told(&events[..n.max(0) as usize], out)
        }

        /// The events in the poller's form, without the word for the carrier
        /// that watches.
        fn told(events: &[EpollEvent], out: &mut [(usize, bool, bool)]) -> usize {
            let mut n = 0;
            for e in events {
                let (bits, fd) = (e.events, e.data);
                if fd == A_POKE {
                    continue;
                }
                let both = bits & (EPOLLERR | EPOLLHUP) != 0;
                let ended = if both || bits & EPOLLRDHUP != 0 { crate::fiber::ENDED } else { 0 };
                out[n] =
                    (fd as usize | ended, bits & (EPOLLIN | EPOLLRDHUP) != 0 || both, bits & EPOLLOUT != 0 || both);
                n += 1;
            }
            n
        }

        /// Names [`POKE`] in the poller's events: no descriptor's number.
        const A_POKE: u64 = u64::MAX;

        /// The descriptor that wakes the carrier waiting in [`watch`], or -1:
        /// readable from a [`poke`] until that carrier has seen it.
        #[cfg(target_os = "linux")]
        static POKE: AtomicI32 = AtomicI32::new(-1);

        /// `epoll_pwait2`, which counts in nanoseconds, is there: Linux 5.11.
        #[cfg(target_os = "linux")]
        static TIMED: AtomicBool = AtomicBool::new(true);

        #[cfg(target_os = "linux")]
        unsafe extern "C" {
            fn eventfd(start: u32, flags: c_int) -> c_int;
            fn read(fd: c_int, to: *mut u8, n: usize) -> isize;
            fn write(fd: c_int, from: *const u8, n: usize) -> isize;
            fn syscall(number: core::ffi::c_long, ...) -> core::ffi::c_long;
        }

        #[cfg(target_os = "linux")]
        pub fn add_poke(handle: i64) {
            // SAFETY: plain system calls; `EFD_CLOEXEC | EFD_NONBLOCK`.
            unsafe {
                let fd = eventfd(0, 0o2000000 | 0o4000);
                let mut e = EpollEvent { events: EPOLLIN, data: A_POKE };
                if fd >= 0 && epoll_ctl(handle as c_int, 1, fd, &raw mut e) == 0 {
                    POKE.store(fd, Ordering::Release);
                }
            }
        }

        /// Whether a carrier may wait in [`watch`], `timed` with an end.
        #[cfg(target_os = "linux")]
        pub fn can_watch(timed: bool) -> bool {
            POKE.load(Ordering::Acquire) >= 0 && (!timed || TIMED.load(Ordering::Relaxed))
        }

        /// Wake the carrier that waits in [`watch`], or the next that will.
        #[cfg(target_os = "linux")]
        pub fn poke() {
            let one = 1u64;
            // SAFETY: eight bytes; a full counter is as good as one.
            unsafe { write(POKE.load(Ordering::Acquire), (&raw const one).cast(), 8) };
        }

        /// As [`wait`], until a [`poke`] or `nanos` at the latest.
        #[cfg(target_os = "linux")]
        pub fn watch(handle: i64, out: &mut [(usize, bool, bool)], nanos: Option<u64>) -> usize {
            let mut events = [EpollEvent { events: 0, data: 0 }; 64];
            let m = out.len().min(64) as c_int;
            // SAFETY: room for `m` events; a `timespec` of 64-bit fields.
            let n = unsafe {
                if let Some(nanos) = nanos {
                    let time = [(nanos / 1_000_000_000) as i64, (nanos % 1_000_000_000) as i64];
                    let none = core::ptr::null::<u8>();
                    let n = syscall(441, handle as c_int, events.as_mut_ptr(), m, time.as_ptr(), none, 0usize);
                    if n < 0 && !crate::net::was_interrupted() {
                        // An older system: from now on the carrier waits at
                        // its condition when it has a time to keep.
                        TIMED.store(false, Ordering::Relaxed);
                    }
                    n as c_int
                } else {
                    epoll_wait(handle as c_int, events.as_mut_ptr(), m, -1)
                }
            };
            let events = &events[..n.max(0) as usize];
            if events.iter().any(|e| e.data == A_POKE) {
                let mut count = 0u64;
                // SAFETY: eight bytes; not blocking.
                unsafe { read(POKE.load(Ordering::Acquire), (&raw mut count).cast(), 8) };
            }
            told(events, out)
        }
    }

    /// Windows has no edge-triggered readiness for sockets: the poller asks
    /// `WSAPoll` about the sockets fibers wait on, each round, and a fiber
    /// that starts waiting wakes it through a loopback UDP socket
    /// connected to itself, which every round watches too.
    #[cfg(windows)]
    mod imp {
        use core::ffi::{c_int, c_void};

        #[repr(C)]
        struct PollFd {
            sock: usize,
            events: i16,
            revents: i16,
        }

        #[link(name = "ws2_32")]
        unsafe extern "system" {
            fn WSAPoll(fds: *mut PollFd, n: u32, timeout: c_int) -> c_int;
            fn socket(af: c_int, kind: c_int, protocol: c_int) -> usize;
            fn bind(s: usize, addr: *const u8, len: u32) -> c_int;
            fn connect(s: usize, addr: *const u8, len: u32) -> c_int;
            fn getsockname(s: usize, addr: *mut u8, len: *mut u32) -> c_int;
            fn send(s: usize, buf: *const c_void, len: c_int, flags: c_int) -> c_int;
            fn recv(s: usize, buf: *mut c_void, len: c_int, flags: c_int) -> c_int;
            fn ioctlsocket(s: usize, cmd: i32, arg: *mut u32) -> c_int;
        }

        const POLLRDNORM: i16 = 0x100;
        const POLLWRNORM: i16 = 0x10;
        const POLLERR: i16 = 0x1;
        const POLLHUP: i16 = 0x2;
        const POLLNVAL: i16 = 0x4;

        /// The waking socket, as the poller's handle.
        pub fn create() -> i64 {
            crate::net::imp::os::startup();
            // SAFETY: plain calls; `addr` is a `sockaddr_in` for
            // 127.0.0.1, port 0 until bound.
            unsafe {
                let s = socket(2, 2, 0);
                if s == !0 {
                    return -1;
                }
                let mut addr = [0u8; 16];
                addr[0] = 2;
                addr[4..8].copy_from_slice(&[127, 0, 0, 1]);
                let mut len = 16u32;
                if bind(s, addr.as_ptr(), 16) != 0
                    || getsockname(s, addr.as_mut_ptr(), &raw mut len) != 0
                    || connect(s, addr.as_ptr(), 16) != 0
                {
                    return -1;
                }
                let mut one = 1u32;
                ioctlsocket(s, 0x8004667e_u32 as i32, &raw mut one);
                s as i64
            }
        }

        pub fn add(_: i64, _: usize) -> bool {
            true
        }

        /// Make the poller ask again: a fiber started waiting.
        pub fn wake(handle: i64) {
            // SAFETY: one byte to the waking socket.
            unsafe { send(handle as usize, b"w".as_ptr().cast(), 1, 0) };
        }

        /// Wait until one of `wants` (socket, read, write) is ready, or a
        /// wake: what is ready, in `out`.
        pub fn wait_for(handle: i64, wants: &[(usize, bool, bool)], out: &mut [(usize, bool, bool)]) -> usize {
            let n = wants.len() + 1;
            let fds = crate::raw_alloc(n * core::mem::size_of::<PollFd>()).cast::<PollFd>();
            // SAFETY: `fds` has room for `n` entries.
            unsafe {
                fds.write(PollFd { sock: handle as usize, events: POLLRDNORM, revents: 0 });
                for (i, &(sock, read, write)) in wants.iter().enumerate() {
                    let mut events = 0;
                    if read {
                        events |= POLLRDNORM;
                    }
                    if write {
                        events |= POLLWRNORM;
                    }
                    fds.add(i + 1).write(PollFd { sock, events, revents: 0 });
                }
                let r = WSAPoll(fds, n as u32, -1);
                let mut count = 0;
                if r > 0 {
                    if (*fds).revents != 0 {
                        let mut buf = [0u8; 64];
                        while recv(handle as usize, buf.as_mut_ptr().cast(), 64, 0) > 0 {}
                    }
                    for i in 1..n {
                        let e = &*fds.add(i);
                        if e.revents == 0 || count == out.len() {
                            continue;
                        }
                        let both = e.revents & (POLLERR | POLLHUP | POLLNVAL) != 0;
                        out[count] = (e.sock, e.revents & POLLRDNORM != 0 || both, e.revents & POLLWRNORM != 0 || both);
                        count += 1;
                    }
                }
                crate::raw_free(fds.cast());
                count
            }
        }
    }

    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "linux",
        target_os = "android",
        windows
    )))]
    mod imp {
        pub fn create() -> i64 {
            -1
        }

        pub fn add(_: i64, _: usize) -> bool {
            false
        }

        pub fn wait(_: i64, _: &mut [(usize, bool, bool)]) -> usize {
            0
        }
    }

    #[cfg(not(windows))]
    pub use imp::wait;
    pub use imp::{add, create};
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub use imp::{add_part, part_of, wait_now};
    #[cfg(target_os = "linux")]
    pub use imp::{add_poke, can_watch, poke, watch};
    #[cfg(windows)]
    pub use imp::{wait_for, wake};
}
