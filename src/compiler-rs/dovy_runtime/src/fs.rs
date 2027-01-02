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
//!
//! Open files (`fs.File`) are descriptors that the package keeps as an
//! `Int` and passes back in decimal: `OPEN` returns one, the operations on
//! it take it in `a`, and numbers they need (a count, an offset) follow
//! it, separated by spaces. Text read from a file never ends inside a
//! UTF-8 sequence: a read that would completes the sequence first.

use core::sync::atomic::{AtomicBool, Ordering};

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
/// Open files: `a` is the descriptor in decimal, except for `OPEN` and
/// `SYNC_DIR`, which take a path.
const OPEN: i64 = 10;
const CLOSE: i64 = 11;
const READ_FD: i64 = 12;
const WRITE_FD: i64 = 13;
const READ_AT: i64 = 14;
const WRITE_AT: i64 = 15;
const SYNC: i64 = 16;
const SYNC_DATA: i64 = 17;
const SYNC_DIR: i64 = 18;
const SIZE: i64 = 19;
/// Where a symbolic link points, and an environment variable (empty and
/// not found when unset): what `TimeZone.system()` reads.
const READ_LINK: i64 = 20;
const ENV: i64 = 21;
/// Reserve space: `a` is the descriptor and the offset, `b` the length.
const ALLOCATE: i64 = 22;
/// `a` a path, `b` "l" not to follow a final link: "kind device inode
/// size", the kind `d`, `f`, `l` or `o` (for `fs.walk`).
const STAT: i64 = 23;
/// The allocator's use (`memory.stats()`), computed on the fiber.
const MEMORY: i64 = 24;
/// `runtime.stats()`: every counter of the runtime as `name value` lines
/// (chapter 20.10).
const RUNTIME_STATS: i64 = 80;
/// What the program has cost so far, for `perf.measure` (19.14): the
/// counts of `counters::costs`, each written in 20 digits so that reading
/// them costs the same allocations every time; with `a` = "collect", after
/// a run of the cycle collector.
const COSTS: i64 = 81;
/// What the flight recorder kept of the program itself since `a`, in
/// nanoseconds after its start, as `dovy profile dump` reads it
/// (`otel`'s profiles, 20.9); empty when it is off.
const RECORDED: i64 = 82;
/// Ask the program's own diagnostics thread what a tool asks it, in `a`:
/// `cpu start 999`, `memory read` and the others (20.9), for a program that
/// records itself (`perf.profile`, `runtime.profile`). The result is what
/// the tool would read; it starts with `!` when it cannot be done.
const ASK_OWN: i64 = 83;
/// The processor's own counters, for `perf.measure` (19.14): what
/// `hardware::text` writes, with the name of the system's function in `a`.
const HARDWARE: i64 = 84;
/// A span of `trace` named `a` ended after `b` nanoseconds, for the
/// recordings of the program ([`crate::spans`]).
const SPAN: i64 = 85;
/// Ask for huge pages under a list's elements (`Bytes.allocate(size,
/// hugePages = true)`): `a` is the list block's address and the byte
/// count, in decimal; the result is "1" when the system took the advice.
const HUGE_PAGES: i64 = 25;
/// The path of the running executable (`os.executablePath()`).
const EXE_PATH: i64 = 26;
/// Whether descriptor `a` is a terminal, and its size as `columns rows`
/// (`0 0` when the system does not tell it) (`term.size()`).
const TERMINAL: i64 = 27;
/// The target the program was built for, `ARCH-VENDOR-OS[-ENV]` as Rust
/// and LLVM spell it (`os.target`).
const TARGET: i64 = 29;
/// The number of processors the system has online (`os.cpuCount`).
const CPU_COUNT: i64 = 30;
/// The process's working directory (`os.currentDir()`).
const CURRENT_DIR: i64 = 31;
/// What the system asked of the program: "0" nothing, "1" to stop
/// (Ctrl-C), "2" to end (`SIGTERM`, the console closing). The first call
/// makes the program listen (`os.shutdownAsked`). With `signal KIND` in
/// `a`, the arrivals of another signal (`os.signals`). Among the network's
/// numbers, and answered before them.
const SHUTDOWN_ASKED: i64 = 54;
/// The advisory lock of the open file `a` (`File.tryLock`, `File.unlock`):
/// `b` is `x` to take it alone, `s` to share it, `u` to give it back.
/// Nothing waits: the result is "1", or "0" when another open file holds
/// the lock.
const LOCK: i64 = 55;
/// 63 bits from the system's secure random source, in decimal:
/// the seed of a generator made without one (`math.Random()`). Programs
/// that do not import `crypto` get it without AWS-LC.
const ENTROPY: i64 = 56;
/// How many seeds are drawn at once: what the system gives in one call.
const SEEDS: usize = 32;
/// Seeds drawn and not given out yet, the last `.1` of the list.
static mut DRAWN: ([u64; SEEDS], usize) = ([0; SEEDS], 0);
/// Set while a thread changes `DRAWN`.
static DRAWING: AtomicBool = AtomicBool::new(false);

/// 64 bits of the system's secure source, for `ENTROPY`: each given out
/// once. A server that makes a generator for each request asks the system
/// once for many of them.
fn seed() -> u64 {
    let mut bytes = [0u8; SEEDS * 8];
    if !DRAWING.swap(true, Ordering::Acquire) {
        // SAFETY: only the thread that set `DRAWING` is here.
        let word = unsafe {
            let (seeds, left) = &mut *(&raw mut DRAWN);
            if *left == 0 && sys::random_bytes(&mut bytes) {
                for (seed, eight) in seeds.iter_mut().zip(bytes.as_chunks::<8>().0) {
                    *seed = u64::from_le_bytes(*eight);
                }
                *left = SEEDS;
            }
            left.checked_sub(1).map(|at| {
                *left = at;
                core::mem::take(&mut seeds[at])
            })
        };
        DRAWING.store(false, Ordering::Release);
        if let Some(word) = word {
            return word;
        }
    } else if sys::random_bytes(&mut bytes[..8]) {
        // Another thread draws: its own call is as good.
        return u64::from_le_bytes(bytes.as_chunks::<8>().0[0]);
    }
    // No secure source: the clock and where this call's frame sits.
    let here = 0u8;
    sys::now() ^ (&raw const here as u64).rotate_left(29)
}

/// A symbolic link at `a` to the path in `b` after its first byte, which is
/// `d` when the link leads to a directory (Windows needs to be told).
const SYMLINK: i64 = 32;
/// The permission bits of `a` set to the number in `b`. Windows has only
/// the owner's write bit: without it the file is read-only.
const SET_MODE: i64 = 33;

/// Flags added to an operation, in thousands: bytes rather than text, and
/// direct I/O, whose transfers go through a buffer aligned to
/// [`DIRECT_ALIGN`] (the package checks the offsets and counts); and, for
/// `READ` and `ENV`, a result that is a secret (a `@Hidden` setting), of
/// which a recording holds the digest only (33.4); and, for what is written
/// or sent, that `b` names bytes of the program instead of holding them
/// ([`lent`]), so that they are not copied.
const BINARY: i64 = 1;
const DIRECT: i64 = 2;
const SECRET: i64 = 4;
const LENT: i64 = 8;
/// On what is sent: it may leave with what the other ready fibers send
/// ([`fiber::let_ready_go_first`]).
const TOGETHER: i64 = 16;
/// On what is sent: only what the system takes without waiting; the result
/// is how many bytes are left, or empty when none are.
const NOW: i64 = 32;
/// On `net::READ_OP`: read nothing, but run on the carrier that looks at the
/// socket ([`fiber::go_home`]).
const HOME: i64 = 64;
const DIRECT_ALIGN: usize = 4096;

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
pub(crate) struct Job {
    pub(crate) op: i64,
    /// NUL-terminated copies, from `sys::alloc`.
    pub(crate) a: *mut u8,
    pub(crate) b: *mut u8,
    /// `b`'s bytes without the NUL.
    pub(crate) b_len: usize,
    /// The text result in a growing `sys::alloc` buffer.
    pub(crate) out: *mut u8,
    pub(crate) len: usize,
    cap: usize,
    pub(crate) status: i64,
    /// Bytes, not text: no UTF-8 sequence is completed or checked.
    pub(crate) binary: bool,
    direct: bool,
    /// `b` is the program's own bytes: no NUL after them, and not to free.
    lent: bool,
    /// Whether what is sent may leave with what other fibers send.
    pub(crate) together: bool,
    /// The block of the string `out` is in, or null when `out` is a buffer
    /// ([`Job::string_room`]).
    string: *mut u8,
    /// Read only what needs no waiting (`imp::read_inline`): cleared once
    /// all that was asked for is read.
    #[cfg_attr(windows, allow(dead_code))]
    kept_only: bool,
}

impl Job {
    /// An empty job, for building text.
    pub(crate) fn scratch() -> Job {
        Job {
            op: -1,
            a: core::ptr::null_mut(),
            b: core::ptr::null_mut(),
            b_len: 0,
            out: core::ptr::null_mut(),
            len: 0,
            cap: 0,
            status: 0,
            binary: true,
            direct: false,
            lent: false,
            together: false,
            string: core::ptr::null_mut(),
            kept_only: false,
        }
    }

    /// Free the result of a scratch job.
    pub(crate) fn free(self) {
        if !self.out.is_null() {
            // SAFETY: from `sys::alloc`, no longer used.
            unsafe { sys::dealloc(self.out) };
        }
    }

    pub(crate) fn push_int(&mut self, v: i64) {
        let mut digits = [0u8; 20];
        let mut i = digits.len();
        let mut v = v.max(0) as u64;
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

    /// Room for `n` bytes in all.
    pub(crate) fn reserve(&mut self, n: usize) {
        if n > self.cap {
            if !self.string.is_null() {
                // More than was asked for: into a buffer like any other.
                let (from, block) = (self.out, core::mem::replace(&mut self.string, core::ptr::null_mut()));
                self.cap = n;
                self.out = sys::alloc(n);
                // SAFETY: both hold `len` bytes, and the string's block is
                // this job's alone.
                unsafe {
                    core::ptr::copy_nonoverlapping(from, self.out, self.len);
                    crate::dovy_rt_free_dead(block);
                }
                return;
            }
            self.cap = (self.cap * 2).max(n).max(64);
            // SAFETY: `out` is null or from `sys::alloc`.
            self.out =
                unsafe { if self.out.is_null() { sys::alloc(self.cap) } else { sys::realloc(self.out, self.cap) } };
        }
    }

    /// Room in a new string for what a large read is to give, so that it is
    /// the result as it is, with no copy. Not for the usual reads of up to
    /// 64 KiB from a socket, which mostly find much less.
    fn string_room(&mut self) {
        let most = match self.op {
            crate::net::READ_OP => {
                let [_, max] = numbers::<2>(self.a);
                max
            }
            READ_FD => {
                let [max] = numbers::<1>(self.b);
                max
            }
            READ_AT => {
                let [_, count] = numbers::<2>(self.b);
                count
            }
            _ => return,
        };
        if self.direct || most > 16 << 20 || most < if self.op == READ_AT { 1024 } else { (64 << 10) + 1 } {
            return;
        }
        let cap = most as usize + 64;
        let block = crate::string_block(cap);
        self.string = block;
        // SAFETY: the block has room for its header and `cap` bytes.
        self.out = unsafe { block.add(16) };
        self.cap = cap;
    }

    /// The result as a string: the one it was read into where most of its
    /// room is used. Frees what the job holds.
    ///
    /// # Safety
    /// Nothing uses `out` any more.
    unsafe fn into_string(self, keep: bool) -> Str {
        // SAFETY: guaranteed by the caller; `out` holds `len` bytes.
        unsafe {
            if keep && !self.string.is_null() && self.len >= 16 && self.len >= self.cap / 2 {
                return Str { ptr: self.out, len: self.len };
            }
            let s = if keep && !self.out.is_null() {
                let bytes = core::slice::from_raw_parts(self.out, self.len);
                crate::new_str(bytes.len(), |dst| dst.copy_from_slice(bytes))
            } else {
                Str { ptr: core::ptr::null(), len: 0 }
            };
            if !self.string.is_null() {
                crate::dovy_rt_free_dead(self.string);
            } else if !self.out.is_null() {
                sys::dealloc(self.out);
            }
            s
        }
    }

    pub(crate) fn push(&mut self, more: &[u8]) {
        self.reserve(self.len + more.len());
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.out.add(self.len), more.len()) };
        self.len += more.len();
    }
}

/// Whether `job` may wait for something outside the program, for as long
/// as it takes: a name server, or the other end of a pipe or a terminal. A
/// file answers by itself.
fn waits_outside(job: &Job) -> bool {
    match job.op {
        READ_FD | WRITE_FD => {
            #[cfg(unix)]
            {
                let [fd] = numbers::<1>(job.a);
                !imp::seeks(fd)
            }
            #[cfg(not(unix))]
            true
        }
        op => op >= crate::net::FIRST,
    }
}

/// The decimal numbers in `bytes`, separated by spaces; missing ones are -1.
fn numbers<const N: usize>(bytes: *const u8) -> [i64; N] {
    let mut out = [-1i64; N];
    let mut i = 0;
    let mut at = 0;
    // SAFETY: `bytes` is NUL-terminated.
    unsafe {
        while i < N {
            while bytes.add(at).read() == b' ' {
                at += 1;
            }
            let mut c = bytes.add(at).read();
            if !c.is_ascii_digit() {
                break;
            }
            let mut v: i64 = 0;
            while c.is_ascii_digit() {
                v = v.saturating_mul(10).saturating_add(i64::from(c - b'0'));
                at += 1;
                c = bytes.add(at).read();
            }
            out[i] = v;
            i += 1;
        }
    }
    out
}

/// How many more bytes the UTF-8 sequence cut at the end of `bytes` needs.
fn missing_tail(bytes: &[u8]) -> usize {
    let n = bytes.len();
    for back in 1..=n.min(3) {
        let b = bytes[n - back];
        if b & 0xC0 == 0x80 {
            continue;
        }
        let width: usize = if b < 0x80 {
            1
        } else if b >= 0xF0 {
            4
        } else if b >= 0xE0 {
            3
        } else if b >= 0xC0 {
            2
        } else {
            1
        };
        return width.saturating_sub(back);
    }
    0
}

/// What a sequence cut at the end of a text read may add to it.
const TAIL: usize = 3;

/// How many bytes in all a text read that has the bytes `got`, of `most`
/// asked for, goes on to: those of the sequence cut at its end too, within
/// the `TAIL` bytes there is room for. Bytes that are no text can each
/// look like the start of a sequence, and would ask for more without end.
fn text_end(got: &[u8], most: usize) -> usize {
    (got.len() + missing_tail(got)).min(most + TAIL)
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

/// The bytes that `text` names, as `block from until`: those from `from` to
/// `until` of the list at the address `block`.
///
/// # Safety
/// The list is alive, and stays so as long as the bytes are used.
unsafe fn lent<'a>(text: &[u8]) -> &'a [u8] {
    let mut words = [0usize; 3];
    for (w, part) in words.iter_mut().zip(text.split(|b| *b == b' ')) {
        *w = part.iter().fold(0, |v, b| v * 10 + usize::from(b.wrapping_sub(b'0')));
    }
    let [block, from, until] = words;
    if block == 0 || from >= until {
        return &[];
    }
    // SAFETY: guaranteed by the caller; the package checked the bounds.
    unsafe { core::slice::from_raw_parts((block as *const u8).add(crate::LIST_HEAD + from), until - from) }
}

/// The runtime's own file at `path`, on the calling thread: read whole
/// (`result` gets its bytes), written or added to with `data`, or given
/// the permission bits in `data`. The status, 0 when it worked.
pub(crate) fn own_file(op: i64, path: &[u8], data: &[u8], result: &mut dyn FnMut(&[u8])) -> i64 {
    let mut job = Job {
        op,
        a: c_copy(path),
        b: c_copy(data),
        b_len: data.len(),
        out: core::ptr::null_mut(),
        len: 0,
        cap: 0,
        status: 0,
        binary: true,
        direct: false,
        lent: false,
        together: false,
        string: core::ptr::null_mut(),
        kept_only: false,
    };
    imp::run(&mut job);
    // SAFETY: `out` holds `len` bytes when not null; all three are from
    // `sys::alloc` and no longer used.
    unsafe {
        if job.status == 0 && !job.out.is_null() {
            result(core::slice::from_raw_parts(job.out, job.len));
        }
        if !job.out.is_null() {
            sys::dealloc(job.out);
        }
        sys::dealloc(job.a);
        sys::dealloc(job.b);
    }
    job.status
}

pub(crate) const OWN_READ: i64 = READ;
pub(crate) const OWN_WRITE: i64 = WRITE;
pub(crate) const OWN_APPEND: i64 = APPEND;
pub(crate) const OWN_MODE: i64 = SET_MODE;

/// What a recorded run (33.4) does with an operation.
enum Recorded {
    /// Its result comes from outside the program: recorded as an input of
    /// this kind, and read back in a replay, which does not do the
    /// operation. `false` when its arguments are addresses.
    Input(u8, bool),
    /// Computed from its arguments alone: run both times.
    Computed,
}

fn recorded(op: i64, flags: i64) -> Recorded {
    use crate::record::{FILE, NETWORK, PROCESS, SIGNAL, SYSTEM};
    match op {
        READ | ENV if flags & SECRET != 0 => Recorded::Input(crate::record::SECRET, true),
        ENV | ENTROPY | CPU_COUNT | RUNTIME_STATS | COSTS | MEMORY | EXE_PATH | CURRENT_DIR | TERMINAL | RECORDED
        | ASK_OWN | HARDWARE => Recorded::Input(SYSTEM, true),
        HUGE_PAGES => Recorded::Input(SYSTEM, false),
        TARGET | SPAN => Recorded::Computed,
        _ if crate::crypto::owns(op) => {
            if crate::crypto::draws(op) {
                Recorded::Input(SYSTEM, true)
            } else {
                Recorded::Computed
            }
        }
        SHUTDOWN_ASKED => Recorded::Input(SIGNAL, true),
        _ if crate::process::owns(op) => Recorded::Input(PROCESS, true),
        _ if op >= crate::net::FIRST && op < SHUTDOWN_ASKED => Recorded::Input(NETWORK, true),
        _ => Recorded::Input(FILE, true),
    }
}

/// The target this runtime was built for, as `rustc` names it.
pub(crate) fn target_triple() -> &'static str {
    if cfg!(all(target_arch = "x86_64", target_os = "linux", target_env = "musl")) {
        "x86_64-unknown-linux-musl"
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux", target_env = "musl")) {
        "aarch64-unknown-linux-musl"
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux")) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "aarch64", target_os = "android")) {
        "aarch64-linux-android"
    } else if cfg!(all(target_arch = "x86_64", target_os = "android")) {
        "x86_64-linux-android"
    } else if cfg!(all(target_arch = "x86_64", target_os = "macos")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows", target_env = "gnu")) {
        "x86_64-pc-windows-gnu"
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_arch = "aarch64", target_os = "windows")) {
        "aarch64-pc-windows-msvc"
    } else if cfg!(all(target_arch = "x86_64", target_os = "freebsd")) {
        "x86_64-unknown-freebsd"
    } else if cfg!(all(target_arch = "aarch64", target_os = "freebsd")) {
        "aarch64-unknown-freebsd"
    } else if cfg!(target_arch = "wasm32") {
        "wasm32-wasip1"
    } else {
        "unknown-unknown-unknown"
    }
}

/// Write what the runtime measured, a line for each name: `name value...`
/// (chapter 20.10).
pub(crate) fn stats_text(push: &mut dyn FnMut(&[u8])) {
    push(b"build.version ");
    push(env!("CARGO_PKG_VERSION").as_bytes());
    push(b"\nbuild.target ");
    push(target_triple().as_bytes());
    let built = crate::trace::built();
    push(b"\nbuild.profile ");
    push(if built & 1 != 0 { b"release" } else { b"dev" });
    // A mixed build names its backends in order: `cranelift+llvm`.
    let mut before: &[u8] = b"\nbuild.backend ";
    for (bit, name) in [(1, &b"cranelift"[..]), (3, b"native"), (2, b"llvm")] {
        if built & 1 << bit != 0 {
            push(before);
            push(name);
            before = b"+";
        }
    }
    push(b"\n");
    let mut first = true;
    crate::counters::snapshot(&mut |label: &[u8], v: i64| {
        if label != b" " {
            if !first {
                push(b"\n");
            }
            push(label);
        }
        first = false;
        push(if v < 0 { b" -" } else { b" " });
        let mut digits = [0u8; 20];
        let mut i = digits.len();
        let mut v = v.unsigned_abs();
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        push(&digits[i..]);
    });
}

/// Run `op` on paths `a` and `b` and write its text result to `out`.
///
/// # Safety
/// `out` is writable; `a` and `b` point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_fs(out: *mut Str, op: i64, a: *const Str, b: *const Str) {
    // SAFETY: guaranteed by the caller.
    let (a, b) = unsafe { ((*a).bytes(), (*b).bytes()) };
    // As the program asked for it, flags included: what a recording's
    // digest holds.
    let asked = op;
    // `BINARY` added to an operation reads bytes, not text.
    let (op, flags) = (op % 1000, op / 1000);
    if flags & HOME != 0 {
        // Where a fiber runs is no result: nothing for a recording.
        if !crate::record::on() {
            crate::net::go_home(a);
        }
        // SAFETY: `out` is writable.
        unsafe { out.write(Str { ptr: core::ptr::null(), len: 0 }) };
        fiber::set_fs_status(0);
        return;
    }
    // SAFETY: the package names bytes of a list it holds until this returns.
    let b = if flags & LENT != 0 { unsafe { lent(b) } } else { b };
    let mut noted = None;
    if crate::record::on() {
        match recorded(op, flags) {
            Recorded::Input(kind, with_arguments) => {
                if let Some((status, bytes)) = crate::record::system_replayed(kind, asked, a, b, with_arguments) {
                    let s = if status == 0 {
                        crate::new_str(bytes.len(), |dst| dst.copy_from_slice(bytes))
                    } else {
                        Str { ptr: core::ptr::null(), len: 0 }
                    };
                    // What the program writes to its own output through an
                    // open file is shown again, as a printed line is.
                    if op == WRITE_FD && status == 0 {
                        match a {
                            b"1" => sys::write_stdout(b),
                            b"2" => sys::write_stderr(b),
                            _ => {}
                        }
                    }
                    // SAFETY: `out` is writable.
                    unsafe { out.write(s) };
                    fiber::set_fs_status(status);
                    return;
                }
                noted = Some((kind, with_arguments));
            }
            Recorded::Computed => {}
        }
    }
    if crate::crypto::on_records(op) {
        // Computed, from the bytes where they are.
        let (text, status) = crate::crypto::record(op, a, b);
        // SAFETY: `out` is writable.
        unsafe { out.write(text) };
        fiber::set_fs_status(status);
        return;
    }
    // The two steps of every small request to a server, without the memory
    // that other operations keep their arguments and results in.
    let (mut b, mut flags) = (b, flags);
    if op == crate::net::READ_OP && noted.is_none() && !crate::record::on() {
        if let Some((status, text)) = crate::net::read_small(a) {
            count_io(op, text.len, 0);
            // SAFETY: `out` is writable.
            unsafe { out.write(text) };
            fiber::set_fs_status(status);
            return;
        }
    } else if op == crate::net::WRITE_OP && !b.is_empty() && noted.is_none() && !crate::record::on() {
        if flags & TOGETHER != 0 {
            fiber::let_ready_go_first();
            flags -= TOGETHER;
        }
        let (status, sent) = crate::net::send_small(a, b);
        if status != 0 || sent == b.len() {
            count_io(op, 0, sent);
            // SAFETY: `out` is writable.
            unsafe { out.write(Str { ptr: core::ptr::null(), len: 0 }) };
            fiber::set_fs_status(status);
            return;
        }
        count_io(op, 0, sent);
        b = &b[sent..];
        if flags & NOW != 0 {
            // SAFETY: `out` is writable.
            unsafe { out.write(crate::number_text(b.len() as u64)) };
            fiber::set_fs_status(0);
            return;
        }
    }
    // What runs here at once reads `b` where it is.
    let lent = flags & LENT != 0 || crate::crypto::owns(op);
    let mut job = Job {
        op,
        a: c_copy(a),
        b: if lent { b.as_ptr().cast_mut() } else { c_copy(b) },
        b_len: b.len(),
        out: core::ptr::null_mut(),
        len: 0,
        cap: 0,
        status: 0,
        binary: flags & BINARY != 0 || crate::net::binary(op) || crate::crypto::owns(op),
        direct: flags & DIRECT != 0,
        lent,
        together: flags & TOGETHER != 0,
        string: core::ptr::null_mut(),
        kept_only: false,
    };
    if job.status == 0 {
        job.string_room();
    }
    if a.contains(&0) || (matches!(op, RENAME) && b.contains(&0)) {
        job.status = INVALID_DATA * 10000;
    } else if op == RUNTIME_STATS {
        stats_text(&mut |bytes| job.push(bytes));
    } else if op == COSTS {
        let counts = crate::counters::costs(a == b"collect");
        for (i, v) in counts.iter().enumerate() {
            if i > 0 {
                job.push(b" ");
            }
            let mut digits = [b'0'; 20];
            let mut v = *v;
            for d in digits.iter_mut().rev() {
                *d = b'0' + (v % 10) as u8;
                v /= 10;
            }
            job.push(&digits);
        }
    } else if op == SPAN {
        let nanos = b.iter().fold(0u64, |n, b| n.wrapping_mul(10).wrapping_add(u64::from(b.wrapping_sub(b'0'))));
        crate::spans::ended(a, nanos);
    } else if op == HARDWARE {
        let mut text = crate::diag::Text::new();
        crate::hardware::text(a, &mut text);
        job.push(text.bytes());
    } else if op == RECORDED {
        let after = a.iter().fold(0u64, |n, b| n.wrapping_mul(10).wrapping_add(u64::from(b.wrapping_sub(b'0'))));
        let mut text = crate::diag::Text::new();
        if crate::flight::since(after, &mut text) {
            job.push(text.bytes());
        }
    } else if op == MEMORY {
        let (taken, stack) = fiber::memory_of_current();
        job.push(b"fiber ");
        job.push_int(taken as i64);
        job.push(b" ");
        job.push_int(stack as i64);
        let mut first = false;
        crate::pool::stats(&mut |label: &[u8], v: i64| {
            if label != b" " && !first {
                job.push(b"\n");
            }
            first = false;
            job.push(label);
            job.push_int(v);
        });
    } else if op == TARGET {
        job.push(target_triple().as_bytes());
    } else if op == CPU_COUNT {
        job.push_int(sys::cpu_count() as i64);
    } else if op == SHUTDOWN_ASKED {
        // `wait`: the fiber parks until the program is asked, it is
        // cancelled, or an hour has passed; the caller asks again.
        if a.starts_with(b"signal ") {
            // `signal KIND`: how many times that signal arrived, which
            // makes the program listen for it (`os.signals`). `signal
            // KIND SEEN` first parks the fiber until that is no longer
            // `SEEN`, in the same way.
            // SAFETY: `a` is the NUL-terminated text `job.a` starts.
            let [kind, seen] = numbers::<2>(unsafe { job.a.add(7) });
            if seen >= 0 && sys::signal_count(kind) == seen {
                fiber::sleep_until_asked(3_600_000_000_000, || sys::signal_count(kind) != seen);
            }
            job.push_int(sys::signal_count(kind));
        } else {
            if a == b"wait" && sys::shutdown_asked() == 0 {
                fiber::sleep_until_asked(3_600_000_000_000, || sys::shutdown_asked() != 0);
            }
            job.push_int(sys::shutdown_asked());
        }
    } else if op == LOCK {
        // One call that never waits: on this fiber.
        imp::lock(&mut job);
    } else if op == ENTROPY {
        let word = seed();
        job.push_int((word >> 1) as i64);
    } else if op == HUGE_PAGES {
        let advised = huge_pages(a);
        job.push(if advised { b"1" } else { b"0" });
    } else if crate::crypto::owns(op) {
        // Computation, without waiting: on this fiber.
        crate::crypto::run(&mut job);
    } else if op != ASK_OWN && op >= crate::net::FIRST && !crate::net::blocks(op) {
        // Sockets wait in the scheduler, on this fiber.
        crate::net::run(&mut job);
    } else if matches!(op, WRITE_FD | WRITE_AT)
        && !job.direct
        && job.b_len <= INLINE_WRITE_BYTES
        && write_inline(&mut job)
    {
        // A small write into the page cache: run on this fiber.
    } else if matches!(op, READ_FD | READ_AT) && !job.direct && read_inline(&mut job) {
        // All of it was in the page cache.
    } else if matches!(op, SYNC | SYNC_DATA) {
        fiber::offload_sync(run, (&raw mut job).cast());
    } else {
        let outside = waits_outside(&job);
        fiber::offload(run, (&raw mut job).cast(), outside);
    }
    if job.status == 0 {
        count_io(op, job.len, job.b_len);
    }
    // SAFETY: `out` holds `len` bytes when not null.
    let bytes: &[u8] = if job.out.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(job.out, job.len) } };
    // Bytes from a socket stay bytes: the package reads them with `__byte`.
    if job.status == 0 && !job.binary && core::str::from_utf8(bytes).is_err() {
        job.status = INVALID_DATA * 10000;
    }
    if let Some((kind, with_arguments)) = noted {
        let result = if job.status == 0 { bytes } else { &[] };
        crate::record::system_recorded(kind, asked, a, b, with_arguments, job.status, result);
    }
    let status = job.status;
    // SAFETY: from `sys::alloc`, but for lent bytes, and no longer used.
    unsafe {
        sys::dealloc(job.a);
        if !job.lent {
            sys::dealloc(job.b);
        }
        out.write(job.into_string(status == 0));
    }
    fiber::set_fs_status(status);
}

/// Count the bytes an operation read or wrote (chapter 20.10).
fn count_io(op: i64, read: usize, written: usize) {
    use crate::counters::{C, add};
    match op {
        READ | READ_FD | READ_AT | crate::net::READ_OP | crate::net::RECEIVE_FROM_OP => add(C::BytesRead, read as u64),
        WRITE | APPEND | WRITE_FD | WRITE_AT | crate::net::WRITE_OP | crate::net::SEND_TO_OP => {
            add(C::BytesWritten, written as u64)
        }
        _ => {}
    }
}

/// Advise transparent huge pages for the whole 2 MiB pages inside the
/// elements of the list block at the address in `text`: Linux only, where
/// `madvise(MADV_HUGEPAGE)` asks the kernel to back them with huge pages
/// as they are first touched. Elsewhere, and for buffers smaller than a
/// huge page, nothing is done.
fn huge_pages(text: &[u8]) -> bool {
    let mut words = text.split(|b| *b == b' ').map(|w| {
        w.iter()
            .try_fold(0usize, |v, b| b.is_ascii_digit().then(|| v.wrapping_mul(10).wrapping_add(usize::from(b - b'0'))))
    });
    let (Some(Some(block)), Some(Some(len))) = (words.next(), words.next()) else { return false };
    if block == 0 {
        return false;
    }
    let start = block + crate::LIST_HEAD;
    const HUGE: usize = 2 << 20;
    let (from, to) = (start.next_multiple_of(HUGE), (start + len) / HUGE * HUGE);
    if to <= from {
        return false;
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        unsafe extern "C" {
            fn madvise(addr: *mut u8, len: usize, advice: i32) -> i32;
        }
        // SAFETY: the range lies inside the list's elements, which the
        // caller holds; advice changes no contents.
        unsafe { madvise(from as *mut u8, to - from, 14) == 0 }
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        false
    }
}

/// The largest buffered file write run on the calling carrier rather than
/// on an I/O thread (see `write_inline`).
const INLINE_WRITE_BYTES: usize = 1 << 20;

#[cfg(unix)]
fn write_inline(job: &mut Job) -> bool {
    imp::write_inline(job)
}

#[cfg(not(unix))]
fn write_inline(_: &mut Job) -> bool {
    false
}

/// The largest read tried on the calling carrier first (see `read_inline`).
const INLINE_READ_BYTES: i64 = 1 << 20;

fn read_inline(job: &mut Job) -> bool {
    let [p, q] = numbers::<2>(job.b);
    if (if job.op == READ_FD { p } else { q }) > INLINE_READ_BYTES {
        return false;
    }
    #[cfg(unix)]
    return imp::read_inline(job);
    #[cfg(not(unix))]
    false
}

/// The status of the fiber's last `dovy_rt_fs`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fs_status() -> i64 {
    fiber::fs_status()
}

fn run(arg: *mut u8) {
    // SAFETY: `arg` is the parked fiber's job.
    let job = unsafe { &mut *arg.cast::<Job>() };
    if job.op == ASK_OWN {
        // SAFETY: `a` is the NUL-terminated text of the operation.
        let asked = unsafe { core::ffi::CStr::from_ptr(job.a.cast()) };
        let mut text = crate::diag::Text::new();
        crate::diag::own(asked.to_bytes(), &mut text);
        job.push(text.bytes());
    } else if job.op >= crate::net::FIRST {
        crate::net::run(job);
    } else if crate::process::owns(job.op) {
        crate::process::run(job);
    } else if matches!(job.op, SYNC | SYNC_DATA) {
        let since = sys::now();
        imp::run(job);
        fiber::sync_took(sys::now().saturating_sub(since));
    } else {
        imp::run(job);
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use core::ffi::{c_char, c_int, c_void};

    unsafe extern "C" {
        // Variadic in C: on Apple's arm64 the mode goes on the stack, so
        // declaring it as a plain parameter gives files a mode of garbage.
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;
        fn pread(fd: c_int, buf: *mut c_void, count: usize, offset: i64) -> isize;
        fn pwrite(fd: c_int, buf: *const c_void, count: usize, offset: i64) -> isize;
        fn fsync(fd: c_int) -> c_int;
        fn flock(fd: c_int, how: c_int) -> c_int;
        fn ftruncate(fd: c_int, length: i64) -> c_int;
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
        fn posix_fallocate(fd: c_int, offset: i64, length: i64) -> c_int;
        #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "android"))]
        fn fdatasync(fd: c_int) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn access(path: *const c_char, mode: c_int) -> c_int;
        fn unlink(path: *const c_char) -> c_int;
        fn mkdir(path: *const c_char, mode: u32) -> c_int;
        fn rmdir(path: *const c_char) -> c_int;
        fn readlink(path: *const c_char, buf: *mut c_char, size: usize) -> isize;
        fn symlink(target: *const c_char, path: *const c_char) -> c_int;
        fn chmod(path: *const c_char, mode: u32) -> c_int;
        fn getcwd(buf: *mut c_char, size: usize) -> *mut c_char;
        fn getenv(name: *const c_char) -> *const c_char;
        fn isatty(fd: c_int) -> c_int;
        fn ioctl(fd: c_int, request: core::ffi::c_ulong, ...) -> c_int;
        fn strlen(s: *const c_char) -> usize;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn _NSGetExecutablePath(buf: *mut c_char, size: *mut u32) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "realpath$DARWIN_EXTSN")]
        fn realpath(path: *const c_char, resolved: *mut c_char) -> *mut c_char;
        fn rename(from: *const c_char, to: *const c_char) -> c_int;
        // On Intel Macs the plain names keep 32-bit inodes, whose
        // `dirent` puts the name at 8, not at `flags::NAME`.
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "opendir$INODE64")]
        fn opendir(path: *const c_char) -> *mut c_void;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "readdir$INODE64")]
        fn readdir(dir: *mut c_void) -> *const u8;
        fn closedir(dir: *mut c_void) -> c_int;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "stat$INODE64")]
        fn stat(path: *const c_char, buf: *mut u8) -> c_int;
        fn fstat(fd: c_int, buf: *mut u8) -> c_int;
        #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), link_name = "lstat$INODE64")]
        fn lstat(path: *const c_char, buf: *mut u8) -> c_int;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(target_os = "freebsd", link_name = "__error")]
        #[cfg_attr(target_os = "android", link_name = "__errno")]
        fn errno_location() -> *mut c_int;
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    mod flags {
        pub const CREAT: i32 = 0o100;
        pub const TRUNC: i32 = 0o1000;
        pub const APPEND: i32 = 0o2000;
        pub const EXCL: i32 = 0o200;
        pub const CLOEXEC: i32 = 0o2000000;
        pub const ENOTEMPTY: i32 = 39;
        pub const EWOULDBLOCK: i32 = 11;
        #[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
        pub const DIRECT: i32 = 0o200000;
        #[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
        pub const DIRECT: i32 = 0o40000;
        /// Where a `dirent`'s name starts.
        pub const NAME: usize = 19;
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    mod flags {
        pub const CREAT: i32 = 0x200;
        pub const TRUNC: i32 = 0x400;
        pub const APPEND: i32 = 0x8;
        pub const EXCL: i32 = 0x800;
        #[cfg(target_os = "freebsd")]
        pub const CLOEXEC: i32 = 0x100000;
        #[cfg(not(target_os = "freebsd"))]
        pub const CLOEXEC: i32 = 0x1000000;
        pub const ENOTEMPTY: i32 = 66;
        pub const EWOULDBLOCK: i32 = 35;
        /// `O_DIRECT` on FreeBSD; macOS uses `F_NOCACHE` after opening.
        #[cfg(target_os = "freebsd")]
        pub const DIRECT: i32 = 0x10000;
        #[cfg(not(target_os = "freebsd"))]
        pub const DIRECT: i32 = 0;
        #[cfg(target_os = "freebsd")]
        pub const NAME: usize = 24;
        #[cfg(not(target_os = "freebsd"))]
        pub const NAME: usize = 21;
    }
    const EINTR: i32 = 4;

    /// Where `struct stat` keeps the device, the inode, the mode, the
    /// size and the time of the last change, and their widths: (device,
    /// device bytes, inode, mode, mode bytes, size, modified as seconds
    /// then nanoseconds), or `None` where the layout is not known here.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize, usize)> = Some((0, 4, 8, 4, 2, 96, 48));
    #[cfg(all(any(target_os = "linux", target_os = "android"), target_arch = "x86_64"))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize, usize)> = Some((0, 8, 8, 24, 4, 48, 88));
    #[cfg(all(any(target_os = "linux", target_os = "android"), target_arch = "aarch64"))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize, usize)> = Some((0, 8, 8, 16, 4, 48, 88));
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        all(any(target_os = "linux", target_os = "android"), any(target_arch = "x86_64", target_arch = "aarch64"))
    )))]
    const STAT_LAYOUT: Option<(usize, usize, usize, usize, usize, usize, usize)> = None;

    /// A little-endian unsigned number of `n` bytes at `at`.
    fn field(buf: &[u8], at: usize, n: usize) -> u64 {
        let mut v = 0u64;
        for i in (0..n).rev() {
            v = (v << 8) | u64::from(buf[at + i]);
        }
        v
    }

    /// A buffer of `n` bytes aligned for direct I/O: the block to free and
    /// the aligned start.
    fn aligned(n: usize) -> (*mut u8, *mut u8) {
        let raw = sys::alloc(n + DIRECT_ALIGN);
        (raw, ((raw as usize + DIRECT_ALIGN - 1) & !(DIRECT_ALIGN - 1)) as *mut u8)
    }

    /// The error of a file larger than the system can have.
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "freebsd")))]
    const EFBIG: c_int = 27;

    /// Reserve the bytes `offset..offset + length` of the file, growing it
    /// to their end; false with `errno` set if the system cannot.
    unsafe fn allocate(fd: c_int, offset: i64, length: i64) -> bool {
        if offset < 0 || length <= 0 {
            return length == 0 && offset >= 0;
        }
        // SAFETY: `fd` is open.
        unsafe {
            #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
            {
                let e = posix_fallocate(fd, offset, length);
                if e != 0 {
                    *errno_location() = e;
                    return false;
                }
                true
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                // `F_PREALLOCATE` reserves past the end without growing the
                // file; `ftruncate` then grows it.
                let Some(end) = offset.checked_add(length) else {
                    *errno_location() = EFBIG;
                    return false;
                };
                let size = lseek(fd, 0, 2);
                if size < 0 {
                    return false;
                }
                if end > size {
                    // fstore_t: flags, position mode, offset, length, bytes
                    // allocated. F_ALLOCATEALL, F_PEOFPOSMODE.
                    #[repr(C)]
                    struct FStore {
                        flags: u32,
                        posmode: i32,
                        offset: i64,
                        length: i64,
                        allocated: i64,
                    }
                    let mut store = FStore { flags: 4 | 2, posmode: 3, offset: 0, length: end - size, allocated: 0 };
                    if fcntl(fd, 42, &raw mut store) != 0 {
                        // Not contiguous, then.
                        store.flags = 4;
                        if fcntl(fd, 42, &raw mut store) != 0 {
                            return false;
                        }
                    }
                    return ftruncate(fd, end) == 0;
                }
                true
            }
            #[cfg(not(any(
                target_os = "linux",
                target_os = "android",
                target_os = "freebsd",
                target_os = "macos",
                target_os = "ios"
            )))]
            {
                let Some(end) = offset.checked_add(length) else {
                    *errno_location() = EFBIG;
                    return false;
                };
                let size = lseek(fd, 0, 2);
                size >= 0 && (end <= size || ftruncate(fd, end) == 0)
            }
        }
    }

    /// Wait until the file's data, and its metadata unless `data_only`, are
    /// on stable storage. macOS's `fsync` stops at the drive's cache, so
    /// there it asks for `F_FULLFSYNC`, and falls back to `fsync` on file
    /// systems that refuse it.
    unsafe fn sync_fd(fd: c_int, data_only: bool) -> bool {
        // SAFETY: `fd` is open.
        unsafe {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                let _ = data_only;
                fcntl(fd, 51) == 0 || fsync(fd) == 0
            }
            #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "android"))]
            {
                if data_only { fdatasync(fd) == 0 } else { fsync(fd) == 0 }
            }
            #[cfg(not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "linux",
                target_os = "freebsd",
                target_os = "android"
            )))]
            {
                let _ = data_only;
                fsync(fd) == 0
            }
        }
    }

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
                    let fd = open(a, flags::CLOEXEC);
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
                    let fd = open(a, 1 | flags::CREAT | mode | flags::CLOEXEC, 0o666 as core::ffi::c_uint);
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
                    // With `p`, each directory on the way first; only the
                    // last one's failure counts.
                    if *b == b'p' as c_char {
                        let mut i = 1;
                        while *a.add(i) != 0 {
                            if *a.add(i) == b'/' as c_char {
                                job.a.add(i).write(0);
                                mkdir(a, 0o777);
                                job.a.add(i).write(b'/');
                            }
                            i += 1;
                        }
                    }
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
                SYMLINK => {
                    if job.b_len == 0 || symlink(b.add(1), a) != 0 {
                        job.status = if job.b_len == 0 { INVALID_DATA * 10000 } else { failed() };
                    }
                }
                SET_MODE => {
                    let [mode] = numbers::<1>(job.b);
                    if mode < 0 || chmod(a, (mode & 0o7777) as u32) != 0 {
                        job.status = if mode < 0 { INVALID_DATA * 10000 } else { failed() };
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
                    let fd = open(a, flags::CLOEXEC);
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
                    job.push_int(size);
                }
                OPEN => {
                    // `b`: r read, w write (truncate), a append, x write a
                    // new file, u read and write without truncating.
                    let mode = match job.b.read() {
                        b'r' => 0,
                        b'w' => 1 | flags::CREAT | flags::TRUNC,
                        b'a' => 1 | flags::CREAT | flags::APPEND,
                        b'x' => 1 | flags::CREAT | flags::EXCL,
                        _ => 2 | flags::CREAT,
                    };
                    // A second letter `d`: direct I/O around the page cache.
                    let direct = job.b.add(1).read() == b'd';
                    let mode = if direct { mode | flags::DIRECT } else { mode };
                    let fd = open(a, mode | flags::CLOEXEC, 0o666 as core::ffi::c_uint);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    if direct {
                        // F_NOCACHE.
                        fcntl(fd, 48, 1);
                    }
                    job.push_int(i64::from(fd));
                }
                SYNC_DIR => {
                    let fd = open(a, flags::CLOEXEC);
                    if fd < 0 {
                        job.status = failed();
                        return;
                    }
                    if fsync(fd) != 0 {
                        job.status = failed();
                    }
                    close(fd);
                }
                STAT => {
                    let Some((dev, dev_n, ino, mode, mode_n, size, mtime)) = STAT_LAYOUT else {
                        job.status = UNSUPPORTED * 10000;
                        return;
                    };
                    let mut buf = [0u8; 256];
                    let r = if job.b.read() == b'l' { lstat(a, buf.as_mut_ptr()) } else { stat(a, buf.as_mut_ptr()) };
                    if r != 0 {
                        job.status = failed();
                        return;
                    }
                    let kind: &[u8] = match field(&buf, mode, mode_n) & 0o170000 {
                        0o040000 => b"d",
                        0o100000 => b"f",
                        0o120000 => b"l",
                        _ => b"o",
                    };
                    job.push(kind);
                    for v in [field(&buf, dev, dev_n), field(&buf, ino, 8), field(&buf, size, 8)] {
                        job.push(b" ");
                        job.push_int(v as i64);
                    }
                    // The last change, in nanoseconds since 1970.
                    let secs = field(&buf, mtime, 8) as i64;
                    let nanos = field(&buf, mtime + 8, 8) as i64;
                    job.push(b" ");
                    job.push_int(secs.saturating_mul(1_000_000_000).saturating_add(nanos));
                    // The permission bits.
                    job.push(b" ");
                    job.push_int((field(&buf, mode, mode_n) & 0o7777) as i64);
                }
                READ_LINK => {
                    let mut buf = [0u8; 4096];
                    let n = readlink(a, buf.as_mut_ptr().cast(), buf.len());
                    if n < 0 {
                        job.status = failed();
                        return;
                    }
                    job.push(&buf[..n as usize]);
                }
                EXE_PATH => {
                    let mut buf = [0u8; 4096];
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    {
                        let mut size = buf.len() as u32;
                        if _NSGetExecutablePath(buf.as_mut_ptr().cast(), &mut size) != 0 {
                            job.status = OTHER * 10000;
                            return;
                        }
                        // The path the program was started by may hold
                        // links and `..`: give the file itself.
                        let mut real = [0u8; 4096];
                        let found = if realpath(buf.as_ptr().cast(), real.as_mut_ptr().cast()).is_null() {
                            &buf
                        } else {
                            &real
                        };
                        let n = strlen(found.as_ptr().cast());
                        job.push(&found[..n]);
                    }
                    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
                    {
                        #[cfg(target_os = "freebsd")]
                        let link = c"/proc/curproc/file";
                        #[cfg(not(target_os = "freebsd"))]
                        let link = c"/proc/self/exe";
                        let n = readlink(link.as_ptr(), buf.as_mut_ptr().cast(), buf.len());
                        if n < 0 {
                            job.status = failed();
                            return;
                        }
                        job.push(&buf[..n as usize]);
                    }
                }
                CURRENT_DIR => {
                    let mut buf = [0u8; 4096];
                    if getcwd(buf.as_mut_ptr().cast(), buf.len()).is_null() {
                        job.status = failed();
                        return;
                    }
                    let n = strlen(buf.as_ptr().cast());
                    job.push(&buf[..n]);
                }
                TERMINAL => {
                    let [fd, _] = numbers::<2>(job.a);
                    let Ok(fd) = c_int::try_from(fd) else {
                        job.status = OTHER * 10000;
                        return;
                    };
                    if isatty(fd) != 1 {
                        job.status = NOT_FOUND * 10000;
                        return;
                    }
                    #[cfg(any(target_os = "linux", target_os = "android"))]
                    const TIOCGWINSZ: core::ffi::c_ulong = 0x5413;
                    #[cfg(not(any(target_os = "linux", target_os = "android")))]
                    const TIOCGWINSZ: core::ffi::c_ulong = 0x4008_7468;
                    // rows, columns, then pixels.
                    let mut size = [0u16; 4];
                    let (cols, rows) =
                        if ioctl(fd, TIOCGWINSZ, size.as_mut_ptr()) == 0 { (size[1], size[0]) } else { (0, 0) };
                    job.push_int(i64::from(cols));
                    job.push(b" ");
                    job.push_int(i64::from(rows));
                }
                ENV => {
                    let v = getenv(a);
                    if v.is_null() {
                        job.status = NOT_FOUND * 10000;
                        return;
                    }
                    job.push(core::slice::from_raw_parts(v.cast::<u8>(), strlen(v)));
                }
                _ => on_fd(job),
            }
        }
    }

    /// `LOCK`: `flock`, whose lock belongs to the open file, so two opens
    /// of one file exclude each other in one program as in two.
    pub fn lock(job: &mut Job) {
        let [fd, _] = numbers::<2>(job.a);
        let Ok(fd) = c_int::try_from(fd) else {
            job.status = OTHER * 10000 + 9;
            return;
        };
        // SAFETY: `b` holds `b_len` bytes.
        let how = if job.b_len == 0 { b'u' } else { unsafe { *job.b } };
        // LOCK_SH 1, LOCK_EX 2, LOCK_NB 4, LOCK_UN 8.
        let how = match how {
            b'x' => 2 | 4,
            b's' => 1 | 4,
            _ => 8,
        };
        loop {
            // SAFETY: `flock` takes any number as a descriptor.
            if unsafe { flock(fd, how) } == 0 {
                job.push(b"1");
                return;
            }
            match errno() {
                EINTR => {}
                e if e == flags::EWOULDBLOCK => {
                    job.push(b"0");
                    return;
                }
                _ => {
                    job.status = failed();
                    return;
                }
            }
        }
    }

    /// Whether the descriptor has a position, as a file has, and a pipe, a
    /// socket or a terminal has not.
    pub fn seeks(fd: i64) -> bool {
        // SAFETY: asks the system about a number; it changes nothing.
        unsafe { lseek(fd as c_int, 0, 1) >= 0 }
    }

    /// Run the buffered write `job` (`WRITE_FD` or `WRITE_AT`) on the
    /// calling carrier if its descriptor is a regular file: the system
    /// copies it into the page cache and returns, in about the time an I/O
    /// thread takes to be woken, and the fiber then needs no switch away
    /// and back. Pipes, sockets and terminals may wait for a reader, so
    /// they still go to an I/O thread. False when the write was not run.
    pub fn write_inline(job: &mut Job) -> bool {
        let [fd, _] = numbers::<2>(job.a);
        let Ok(fd) = c_int::try_from(fd) else { return false };
        if kind_of(fd) != Some(0o100000) {
            return false;
        }
        // SAFETY: `fd` is a descriptor the package opened.
        unsafe { on_fd(job) };
        true
    }

    /// The kind of file `fd` is (`S_IFMT` of its mode), `None` when the system
    /// does not say.
    ///
    /// Linux is asked for the kind alone. Since 6.13 a question about a
    /// file's times makes the next write give it a new one, which the next
    /// `fdatasync` then writes to disk beside the data: a log that was asked
    /// before each write took two writes for each sync, not one.
    fn kind_of(fd: c_int) -> Option<u64> {
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "riscv64")))]
        {
            use core::ffi::c_long;
            unsafe extern "C" {
                fn syscall(number: c_long, ...) -> c_long;
            }
            const STATX: c_long = if cfg!(target_arch = "x86_64") { 332 } else { 291 };
            const AT_EMPTY_PATH: c_long = 0x1000;
            const STATX_TYPE: c_long = 1;
            // `struct statx` has 256 bytes, its mode two at 28.
            let mut buf = [0u64; 32];
            // SAFETY: `buf` is a `struct statx`, and the path is empty.
            let done =
                unsafe { syscall(STATX, fd as c_long, c"".as_ptr(), AT_EMPTY_PATH, STATX_TYPE, buf.as_mut_ptr()) };
            if done == 0 {
                return Some(((buf[3] >> 32) & 0o170000) as u64);
            }
        }
        let (_, _, _, mode, mode_n, _, _) = STAT_LAYOUT?;
        let mut buf = [0u8; 256];
        // SAFETY: `buf` is larger than any `struct stat` of STAT_LAYOUT.
        if unsafe { fstat(fd, buf.as_mut_ptr()) } != 0 {
            return None;
        }
        Some((field(&buf, mode, mode_n) & 0o170000) as u64)
    }

    /// Run the read `job` (`READ_FD` or `READ_AT`) on the calling carrier as
    /// far as the system holds the file's bytes in memory, which takes less
    /// than a microsecond; an I/O thread, woken for it, takes twenty. False
    /// when more must be waited for, `job` holding what there was.
    pub fn read_inline(job: &mut Job) -> bool {
        if !KEPT_READS {
            return false;
        }
        job.kept_only = true;
        // SAFETY: a descriptor the package opened.
        unsafe { on_fd(job) };
        !core::mem::replace(&mut job.kept_only, false)
    }

    /// Whether the system reads what it holds in memory without waiting for
    /// more (`preadv2` with `RWF_NOWAIT`). Not on Android, whose older
    /// versions end a program that makes a system call they do not know.
    const KEPT_READS: bool =
        cfg!(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "riscv64")));

    /// `pread`, or `read` when `offset` is -1, of what is in memory; -1 when
    /// nothing is, or when the file or the system knows no such read.
    ///
    /// # Safety
    /// `p` has room for `count` bytes.
    unsafe fn read_kept(fd: c_int, p: *mut c_void, count: usize, offset: i64) -> isize {
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "riscv64")))]
        {
            use core::ffi::c_long;
            unsafe extern "C" {
                fn syscall(number: c_long, ...) -> c_long;
            }
            const PREADV2: c_long = if cfg!(target_arch = "x86_64") { 327 } else { 286 };
            const RWF_NOWAIT: c_long = 8;
            let part: [usize; 2] = [p as usize, count];
            // SAFETY: guaranteed by the caller; `part` is a `struct iovec`.
            // The offset's upper half is not looked at on 64-bit systems.
            unsafe {
                syscall(PREADV2, fd as c_long, part.as_ptr(), 1 as c_long, offset, 0 as c_long, RWF_NOWAIT) as isize
            }
        }
        #[cfg(not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "riscv64")
        )))]
        {
            let _ = (fd, p, count, offset);
            -1
        }
    }

    /// The operations on an open file.
    unsafe fn on_fd(job: &mut Job) {
        let [fd, x] = numbers::<2>(job.a);
        let Ok(fd) = c_int::try_from(fd) else {
            job.status = OTHER * 10000 + 9;
            return;
        };
        // SAFETY: `fd` is a descriptor the package opened, `b` holds `b_len`
        // bytes, and buffers are sized.
        unsafe {
            match job.op {
                CLOSE => {
                    if close(fd) != 0 {
                        job.status = failed();
                    }
                }
                READ_FD | READ_AT => {
                    // READ_FD: `b` is the most to read; READ_AT: `b` is the
                    // offset and the count.
                    let [p, q] = numbers::<2>(job.b);
                    let (mut offset, max) = if job.op == READ_FD { (-1, p) } else { (p, q) };
                    let mut want = max.clamp(0, 16 << 20) as usize;
                    if job.direct {
                        let (raw, buf) = aligned(want);
                        let n = loop {
                            let n = if offset < 0 {
                                read(fd, buf.cast(), want)
                            } else {
                                pread(fd, buf.cast(), want, offset)
                            };
                            if n < 0 && errno() == EINTR {
                                continue;
                            }
                            break n;
                        };
                        if n < 0 {
                            job.status = failed();
                        } else {
                            job.push(core::slice::from_raw_parts(buf, n as usize));
                        }
                        sys::dealloc(raw);
                        return;
                    }
                    let most = want;
                    job.reserve(most + TAIL);
                    // What `read_inline` found comes first.
                    let mut got = job.len;
                    if offset >= 0 {
                        offset += got as i64;
                    }
                    if got > 0 && !job.binary && job.op == READ_FD {
                        want = text_end(core::slice::from_raw_parts(job.out, got), most);
                    }
                    while got < want {
                        let p = job.out.add(got).cast();
                        let n = if job.kept_only {
                            read_kept(fd, p, want - got, offset)
                        } else if offset < 0 {
                            read(fd, p, want - got)
                        } else {
                            pread(fd, p, want - got, offset)
                        };
                        if n < 0 {
                            if errno() == EINTR {
                                continue;
                            }
                            if job.kept_only {
                                // The rest has to be waited for.
                                job.len = got;
                                return;
                            }
                            job.status = failed();
                            return;
                        }
                        if n == 0 {
                            break;
                        }
                        got += n as usize;
                        if offset >= 0 {
                            offset += n as i64;
                        }
                        if job.binary && fd == 0 {
                            // The standard input gives what has arrived:
                            // waiting to fill `max` would hold a reader
                            // of a pipe or a terminal.
                            break;
                        }
                        if !job.binary && (got == want || job.op == READ_FD) {
                            // Finish a UTF-8 sequence cut at the end.
                            want = text_end(core::slice::from_raw_parts(job.out, got), most);
                        }
                    }
                    job.len = got;
                    job.kept_only = false;
                }
                WRITE_FD | WRITE_AT => {
                    // Direct I/O writes from an aligned copy.
                    let (raw, from) = if job.direct {
                        let (raw, buf) = aligned(job.b_len);
                        core::ptr::copy_nonoverlapping(job.b, buf, job.b_len);
                        (raw, buf)
                    } else {
                        (core::ptr::null_mut(), job.b)
                    };
                    let mut at = 0;
                    while at < job.b_len {
                        let p = from.add(at).cast();
                        let n = if job.op == WRITE_FD {
                            write(fd, p, job.b_len - at)
                        } else {
                            pwrite(fd, p, job.b_len - at, x.saturating_add(at as i64))
                        };
                        if n < 0 {
                            if errno() == EINTR {
                                continue;
                            }
                            job.status = failed();
                            break;
                        }
                        at += n as usize;
                    }
                    if !raw.is_null() {
                        sys::dealloc(raw);
                    }
                }
                ALLOCATE => {
                    let [length] = numbers::<1>(job.b);
                    if !allocate(fd, x, length) {
                        job.status = failed();
                    }
                }
                SYNC | SYNC_DATA => {
                    if !sync_fd(fd, job.op == SYNC_DATA) {
                        job.status = failed();
                    }
                }
                SIZE => {
                    let here = lseek(fd, 0, 1);
                    let size = lseek(fd, 0, 2);
                    if here < 0 || size < 0 || lseek(fd, here, 0) < 0 {
                        job.status = failed();
                        return;
                    }
                    job.push_int(size);
                }
                _ => job.status = UNSUPPORTED * 10000,
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    //! The same operations through Win32. Paths are UTF-8 for the package
    //! and UTF-16 for the system; an open file is its handle, whose value
    //! the package keeps as a number. Files are opened shared for reading,
    //! writing and deleting, so that a file open in one place can still be
    //! renamed or removed in another, as on Unix.
    use super::*;
    use core::ffi::c_void;

    type Handle = *mut c_void;
    const INVALID: Handle = -1isize as Handle;

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_APPEND_DATA: u32 = 4;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const SHARE_ALL: u32 = 1 | 2 | 4;
    const CREATE_NEW: u32 = 1;
    const CREATE_ALWAYS: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const OPEN_ALWAYS: u32 = 4;
    const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
    const FSCTL_GET_REPARSE_POINT: u32 = 0x000900A8;
    const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE: u32 = 0x2;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
    const MOVEFILE_REPLACE_EXISTING: u32 = 1;
    const INVALID_ATTRIBUTES: u32 = u32::MAX;
    const STD_INPUT: u32 = -10i32 as u32;
    const STD_OUTPUT: u32 = -11i32 as u32;
    const STD_ERROR: u32 = -12i32 as u32;

    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const ERROR_PATH_NOT_FOUND: u32 = 3;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const ERROR_INVALID_DRIVE: u32 = 15;
    const ERROR_HANDLE_EOF: u32 = 38;
    const ERROR_BROKEN_PIPE: u32 = 109;
    const ERROR_FILE_EXISTS: u32 = 80;
    const ERROR_INVALID_NAME: u32 = 123;
    const ERROR_DIR_NOT_EMPTY: u32 = 145;
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const ERROR_DIRECTORY: u32 = 267;
    /// A link that leads back to itself.
    const ERROR_CANT_RESOLVE_FILENAME: u32 = 1921;
    const ERROR_NOT_A_REPARSE_POINT: u32 = 4390;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *mut c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn CloseHandle(h: Handle) -> i32;
        fn ReadFile(h: Handle, buf: *mut u8, len: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn WriteFile(h: Handle, buf: *const u8, len: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn GetFileSizeEx(h: Handle, size: *mut i64) -> i32;
        fn SetFilePointerEx(h: Handle, distance: i64, new: *mut i64, method: u32) -> i32;
        fn SetEndOfFile(h: Handle) -> i32;
        fn FlushFileBuffers(h: Handle) -> i32;
        fn LockFileEx(h: Handle, flags: u32, reserved: u32, low: u32, high: u32, at: *mut Overlapped) -> i32;
        fn UnlockFileEx(h: Handle, reserved: u32, low: u32, high: u32, at: *mut Overlapped) -> i32;
        fn GetFileAttributesW(name: *const u16) -> u32;
        fn DeleteFileW(name: *const u16) -> i32;
        fn CreateDirectoryW(name: *const u16, security: *mut c_void) -> i32;
        fn RemoveDirectoryW(name: *const u16) -> i32;
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        fn CreateSymbolicLinkW(link: *const u16, target: *const u16, flags: u32) -> u8;
        fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
        fn FindFirstFileW(pattern: *const u16, data: *mut u8) -> Handle;
        fn FindNextFileW(find: Handle, data: *mut u8) -> i32;
        fn FindClose(find: Handle) -> i32;
        fn GetFileInformationByHandle(h: Handle, info: *mut u32) -> i32;
        fn GetFileInformationByHandleEx(file: Handle, class: u32, info: *mut u8, size: u32) -> i32;
        fn GetFinalPathNameByHandleW(h: Handle, buf: *mut u16, len: u32, flags: u32) -> u32;
        fn DeviceIoControl(
            h: Handle,
            code: u32,
            input: *mut c_void,
            input_len: u32,
            output: *mut c_void,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn GetEnvironmentVariableW(name: *const u16, buf: *mut u16, len: u32) -> u32;
        fn GetModuleFileNameW(module: Handle, buf: *mut u16, len: u32) -> u32;
        fn GetCurrentDirectoryW(len: u32, buf: *mut u16) -> u32;
        fn GetStdHandle(which: u32) -> Handle;
        fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
        fn GetConsoleScreenBufferInfo(h: Handle, info: *mut i16) -> i32;
        fn GetLastError() -> u32;
        fn SetLastError(code: u32);
        fn SetFileInformationByHandle(h: Handle, class: u32, info: *const u32, size: u32) -> i32;
        fn GetFullPathNameW(name: *const u16, len: u32, buf: *mut u16, part: *mut *mut u16) -> u32;
    }

    /// `OVERLAPPED` for a transfer at an offset of a file opened for
    /// synchronous I/O.
    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: Handle,
    }

    impl Overlapped {
        fn at(offset: i64) -> Overlapped {
            Overlapped {
                internal: 0,
                internal_high: 0,
                offset: offset as u64 as u32,
                offset_high: ((offset as u64) >> 32) as u32,
                event: core::ptr::null_mut(),
            }
        }
    }

    /// A NUL-terminated UTF-16 copy of a UTF-8 string, freed when dropped.
    struct Wide(*mut u16);

    impl Wide {
        /// A path; `None` when `text` is not UTF-8.
        fn new(text: *const u8) -> Option<Wide> {
            Wide::with_suffix(text, "")
        }

        /// The path with `suffix` after it. A path past the 260 units of
        /// `MAX_PATH` (248 for a directory) is made whole and absolute,
        /// with `\\?\` before it, so that the system takes it.
        fn with_suffix(text: *const u8, suffix: &str) -> Option<Wide> {
            let w = Wide::text(text, suffix)?;
            Some(w.long().unwrap_or(w))
        }

        /// The long form of a path of 248 units or more, if it needs one.
        fn long(&self) -> Option<Wide> {
            const PAST: usize = 248;
            let p = self.0;
            // SAFETY: `p` is NUL-terminated.
            let n = unsafe {
                let mut n = 0;
                while p.add(n).read() != 0 {
                    n += 1;
                }
                n
            };
            let bs = u16::from(b'\\');
            // SAFETY: `p` holds `n` units and the NUL.
            let verbatim = n >= 4 && unsafe { p.read() == bs && p.add(1).read() == bs && p.add(3).read() == bs };
            if n < PAST || verbatim {
                return None;
            }
            // SAFETY: `p` is NUL-terminated; the first call asks for the room.
            let room = unsafe { GetFullPathNameW(p, 0, core::ptr::null_mut(), core::ptr::null_mut()) } as usize;
            if room == 0 {
                return None;
            }
            // `\\?\UNC\` is the longest prefix: 8 units.
            let out = sys::alloc((room + 8) * 2).cast::<u16>();
            // SAFETY: `out` holds `room + 8` units; the name goes after the
            // longest prefix, then moves to after the one it takes.
            unsafe {
                let full = out.add(8);
                let len = GetFullPathNameW(p, room as u32, full, core::ptr::null_mut()) as usize;
                if len == 0 || len >= room {
                    sys::dealloc(out.cast());
                    return None;
                }
                let unc = full.read() == bs && full.add(1).read() == bs;
                let (prefix, skip): (&[u8], usize) = if unc { (b"\\\\?\\UNC", 1) } else { (b"\\\\?\\", 0) };
                for (k, c) in prefix.iter().enumerate() {
                    out.add(k).write(u16::from(*c));
                }
                // A UNC path `\\server\share` keeps one of its backslashes.
                core::ptr::copy(full.add(skip), out.add(prefix.len()), len - skip + 1);
            }
            Some(Wide(out))
        }

        /// The copy of `text` with `suffix` after it, as it is.
        fn text(text: *const u8, suffix: &str) -> Option<Wide> {
            // SAFETY: `text` is NUL-terminated.
            let bytes = unsafe {
                let mut n = 0;
                while text.add(n).read() != 0 {
                    n += 1;
                }
                core::slice::from_raw_parts(text, n)
            };
            let s = core::str::from_utf8(bytes).ok()?;
            let n = s.encode_utf16().count() + suffix.encode_utf16().count();
            let p = sys::alloc((n + 1) * 2).cast::<u16>();
            // SAFETY: `p` has room for `n` units and the NUL.
            unsafe {
                for (i, u) in s.encode_utf16().chain(suffix.encode_utf16()).enumerate() {
                    p.add(i).write(u);
                }
                p.add(n).write(0);
            }
            Some(Wide(p))
        }
    }

    impl Drop for Wide {
        fn drop(&mut self) {
            // SAFETY: from `sys::alloc`, no longer used.
            unsafe { sys::dealloc(self.0.cast()) };
        }
    }

    /// Append UTF-16 text as UTF-8; an unpaired surrogate becomes U+FFFD.
    fn push_wide(job: &mut Job, units: &[u16]) {
        for c in core::char::decode_utf16(units.iter().copied()) {
            let mut buf = [0u8; 4];
            job.push(c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut buf).as_bytes());
        }
    }

    /// The units of a NUL-terminated UTF-16 string.
    fn units(p: *const u16, max: usize) -> &'static [u16] {
        let mut n = 0;
        // SAFETY: `p` holds a NUL within `max` units.
        unsafe {
            while n < max && p.add(n).read() != 0 {
                n += 1;
            }
            core::slice::from_raw_parts(p, n)
        }
    }

    /// The status of the failure `GetLastError` says, for an operation on
    /// `path` when given: Windows refuses to open a directory as a file
    /// with "access denied", which Unix calls "is a directory".
    fn failed_at(path: Option<&Wide>) -> i64 {
        // SAFETY: no preconditions.
        let e = unsafe { GetLastError() };
        let kind = match e {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_INVALID_DRIVE | ERROR_INVALID_NAME => NOT_FOUND,
            ERROR_ACCESS_DENIED if path.is_some_and(is_dir) => IS_A_DIRECTORY,
            // 1314: a privilege is not held, as for a symbolic link.
            ERROR_ACCESS_DENIED | 32 | 33 | 1314 => PERMISSION_DENIED,
            ERROR_FILE_EXISTS | ERROR_ALREADY_EXISTS => ALREADY_EXISTS,
            ERROR_DIRECTORY => NOT_A_DIRECTORY,
            ERROR_DIR_NOT_EMPTY => DIRECTORY_NOT_EMPTY,
            _ => OTHER,
        };
        kind * 10000 + i64::from(e % 10000)
    }

    fn failed() -> i64 {
        failed_at(None)
    }

    fn attributes(path: &Wide) -> u32 {
        // SAFETY: `path` is NUL-terminated.
        unsafe { GetFileAttributesW(path.0) }
    }

    fn is_dir(path: &Wide) -> bool {
        let a = attributes(path);
        a != INVALID_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY != 0
    }

    /// Remove the file's name at once, as `unlink` does, even while it is
    /// open elsewhere: a plain delete waits for the last handle to close,
    /// and its directory cannot be removed until then. Windows 10 1709
    /// and later, on NTFS; false where the system refuses, with the
    /// file left in place.
    fn posix_delete(path: &Wide) -> bool {
        const DELETE: u32 = 0x0001_0000;
        // FileDispositionInfoEx: delete, with POSIX semantics, ignoring
        // the read-only attribute.
        const DISPOSITION_EX: u32 = 21;
        let flags: u32 = 1 | 2 | 0x10;
        // A directory is not a file here: `unlink` refuses it too.
        // (A link to one is not: `remove_dir_link`.)
        if is_dir(path) {
            return false;
        }
        let h = open(path, DELETE, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT);
        if h == INVALID {
            return false;
        }
        // SAFETY: `h` is open; the information is one 32-bit word.
        let ok = unsafe { SetFileInformationByHandle(h, DISPOSITION_EX, &flags, 4) } != 0;
        // SAFETY: `h` is open.
        unsafe { CloseHandle(h) };
        ok
    }

    /// Remove `path` when it is a link to a directory, a symbolic link or a
    /// junction, and leave what it leads to, as `unlink` does. Such a link
    /// is a directory to Windows, which `DeleteFileW` refuses. False, with
    /// nothing changed, for anything else.
    fn remove_dir_link(path: &Wide) -> bool {
        // FileAttributeTagInfo: the attributes, then the reparse tag.
        const ATTRIBUTE_TAG_INFO: u32 = 9;
        if !is_dir(path) || attributes(path) & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return false;
        }
        let h =
            open(path, FILE_READ_ATTRIBUTES, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        if h == INVALID {
            return false;
        }
        let mut info = [0u32; 2];
        // SAFETY: `h` is open; the information is two 32-bit words.
        let known = unsafe { GetFileInformationByHandleEx(h, ATTRIBUTE_TAG_INFO, info.as_mut_ptr().cast(), 8) } != 0;
        // SAFETY: `h` is open.
        unsafe { CloseHandle(h) };
        // Not the other kinds: a folder a cloud drive keeps is one too.
        known
            && matches!(info[1], IO_REPARSE_TAG_SYMLINK | IO_REPARSE_TAG_MOUNT_POINT)
            // SAFETY: `path` is NUL-terminated.
            && unsafe { RemoveDirectoryW(path.0) } != 0
    }

    /// Rename `from` to `to`, replacing `to`, as `rename` does on other
    /// systems: with POSIX semantics, a file that is open elsewhere can be
    /// replaced (its open handles go on reading the old file), which a
    /// plain `MoveFileExW` refuses. Windows 10 1709 and later, on NTFS;
    /// false where the system refuses, with nothing changed.
    fn posix_rename(from: &Wide, to: &Wide) -> bool {
        const DELETE: u32 = 0x0001_0000;
        const SYNCHRONIZE: u32 = 0x0010_0000;
        // FileRenameInfoEx, with FILE_RENAME_FLAG_REPLACE_IF_EXISTS and
        // FILE_RENAME_FLAG_POSIX_SEMANTICS.
        const RENAME_INFO_EX: u32 = 22;
        let flags: u32 = 1 | 2;
        // The new name, absolute: a relative one would be taken from the
        // directory of the file, not the process's.
        const ROOM: usize = 32768;
        // FILE_RENAME_INFO: the flags, padding, the root directory handle
        // (none), the name's length in bytes, then the name, `\\?\`
        // first so that a long path is taken whole.
        let size = 20 + (4 + ROOM) * 2;
        let info = crate::raw_alloc(size).cast::<u8>();
        if info.is_null() {
            return false;
        }
        // SAFETY: `info` holds `size` bytes, 8-aligned; `to` is
        // NUL-terminated and the name gets `ROOM` units.
        let len = unsafe {
            core::ptr::write_bytes(info, 0, 20);
            info.cast::<u32>().write(flags);
            let name = info.add(20).cast::<u16>();
            for (k, c) in [b'\\', b'\\', b'?', b'\\'].into_iter().enumerate() {
                name.add(k).write(u16::from(c));
            }
            let n = GetFullPathNameW(to.0, ROOM as u32, name.add(4), core::ptr::null_mut()) as usize;
            if n == 0 || n >= ROOM {
                0
            } else if name.add(4).read() == u16::from(b'\\') {
                // A UNC or device path keeps its own form.
                core::ptr::copy(name.add(4), name, n);
                n
            } else {
                n + 4
            }
        };
        if len == 0 {
            // SAFETY: from `raw_alloc` above.
            unsafe { crate::raw_free(info.cast()) };
            return false;
        }
        // SAFETY: as above.
        unsafe { info.add(16).cast::<u32>().write((len * 2) as u32) };
        let size = 20 + (len + 1) * 2;
        let h =
            open(from, DELETE | SYNCHRONIZE, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        let ok = h != INVALID && {
            // SAFETY: `h` is open; `info` is a FILE_RENAME_INFO of `size`
            // bytes.
            let ok = unsafe { SetFileInformationByHandle(h, RENAME_INFO_EX, info.cast(), size as u32) } != 0;
            // SAFETY: `h` is open.
            unsafe { CloseHandle(h) };
            ok
        };
        // SAFETY: from `raw_alloc` above.
        unsafe { crate::raw_free(info.cast()) };
        ok
    }

    fn open(path: &Wide, access: u32, disposition: u32, flags: u32) -> Handle {
        // SAFETY: `path` is NUL-terminated; no security attributes or template.
        unsafe {
            CreateFileW(path.0, access, SHARE_ALL, core::ptr::null_mut(), disposition, flags, core::ptr::null_mut())
        }
    }

    /// The file's position, to put back after a transfer at an offset:
    /// Windows moves it, where `pread` and `pwrite` leave it. A transfer
    /// at an offset that runs beside one from the position, on the same
    /// file, may still see it move.
    struct Keep(Handle, i64);

    impl Keep {
        fn new(h: Handle, offset: i64) -> Option<Keep> {
            if offset < 0 {
                return None;
            }
            let mut here = 0i64;
            // SAFETY: `h` is open; FILE_CURRENT.
            if unsafe { SetFilePointerEx(h, 0, &mut here, 1) } == 0 {
                return None;
            }
            Some(Keep(h, here))
        }
    }

    impl Drop for Keep {
        fn drop(&mut self) {
            // SAFETY: `self.0` is open; FILE_BEGIN.
            unsafe { SetFilePointerEx(self.0, self.1, core::ptr::null_mut(), 0) };
        }
    }

    /// Write all of `bytes`, at `offset` unless it is negative.
    unsafe fn write_all(h: Handle, bytes: *const u8, len: usize, offset: i64) -> bool {
        let _keep = Keep::new(h, offset);
        let mut at = 0;
        while at < len {
            let chunk = (len - at).min(1 << 30) as u32;
            let mut n = 0u32;
            let mut o = Overlapped::at(offset.saturating_add(at as i64));
            let ov: *mut c_void = if offset < 0 { core::ptr::null_mut() } else { (&raw mut o).cast() };
            // SAFETY: `bytes` holds `len` bytes; `h` is open.
            if unsafe { WriteFile(h, bytes.add(at), chunk, &mut n, ov) } == 0 {
                return false;
            }
            at += n as usize;
        }
        true
    }

    /// Read up to `len` bytes into `buf`, at `offset` unless it is
    /// negative: the count, 0 at the end, `None` on a failure.
    unsafe fn read_some(h: Handle, buf: *mut u8, len: usize, offset: i64) -> Option<usize> {
        let _keep = Keep::new(h, offset);
        let mut n = 0u32;
        let mut o = Overlapped::at(offset);
        let ov: *mut c_void = if offset < 0 { core::ptr::null_mut() } else { (&raw mut o).cast() };
        // SAFETY: `buf` has room for `len` bytes; `h` is open.
        if unsafe { ReadFile(h, buf, len.min(1 << 30) as u32, &mut n, ov) } == 0 {
            // SAFETY: no preconditions.
            return match unsafe { GetLastError() } {
                // The end of a file read at an offset, or of a pipe.
                ERROR_HANDLE_EOF | ERROR_BROKEN_PIPE => Some(0),
                _ => None,
            };
        }
        Some(n as usize)
    }

    /// A buffer of `n` bytes aligned for direct I/O: the block to free and
    /// the aligned start.
    fn aligned(n: usize) -> (*mut u8, *mut u8) {
        let raw = sys::alloc(n + DIRECT_ALIGN);
        (raw, ((raw as usize + DIRECT_ALIGN - 1) & !(DIRECT_ALIGN - 1)) as *mut u8)
    }

    pub fn run(job: &mut Job) {
        if !matches!(
            job.op,
            CLOSE | READ_FD | WRITE_FD | READ_AT | WRITE_AT | SYNC | SYNC_DATA | SIZE | ALLOCATE | TERMINAL
        ) {
            on_path(job);
        } else {
            on_handle(job);
        }
    }

    /// Everything left of `h`. A function of its own for the size of its
    /// buffer: a write must fit the stack of a worker's idle fiber.
    ///
    /// # Safety
    /// `h` must be open.
    #[inline(never)]
    unsafe fn read_all(job: &mut Job, h: Handle) {
        let mut buf = [0u8; 64 * 1024];
        loop {
            // SAFETY: guaranteed by the caller; `buf` is as long as said.
            match unsafe { read_some(h, buf.as_mut_ptr(), buf.len(), -1) } {
                None => {
                    job.status = failed();
                    break;
                }
                Some(0) => break,
                Some(n) => job.push(&buf[..n]),
            }
        }
    }

    fn on_path(job: &mut Job) {
        let Some(a) = Wide::new(job.a) else {
            job.status = INVALID_DATA * 10000;
            return;
        };
        // SAFETY: paths are NUL-terminated, buffers sized, handles open.
        unsafe {
            match job.op {
                READ => {
                    let h = open(&a, GENERIC_READ, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL);
                    if h == INVALID {
                        job.status = failed_at(Some(&a));
                        return;
                    }
                    read_all(job, h);
                    CloseHandle(h);
                }
                WRITE | APPEND => {
                    let (access, disposition) =
                        if job.op == WRITE { (GENERIC_WRITE, CREATE_ALWAYS) } else { (FILE_APPEND_DATA, OPEN_ALWAYS) };
                    let h = open(&a, access, disposition, FILE_ATTRIBUTE_NORMAL);
                    if h == INVALID {
                        job.status = failed_at(Some(&a));
                        return;
                    }
                    if !write_all(h, job.b, job.b_len, -1) {
                        job.status = failed();
                    }
                    CloseHandle(h);
                }
                EXISTS => {
                    let attrs = attributes(&a);
                    if attrs == INVALID_ATTRIBUTES {
                        job.status = failed();
                    } else if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                        // What a link leads to, as `access` answers: the
                        // attributes are the link's own.
                        let h = open(&a, FILE_READ_ATTRIBUTES, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
                        if h == INVALID {
                            let nowhere = GetLastError() == ERROR_CANT_RESOLVE_FILENAME;
                            let status = failed();
                            // One that may not be opened still exists.
                            if nowhere || status / 10000 == NOT_FOUND {
                                job.status = status;
                            }
                        } else {
                            CloseHandle(h);
                        }
                    }
                }
                REMOVE => {
                    if !posix_delete(&a) && !remove_dir_link(&a) && DeleteFileW(a.0) == 0 {
                        job.status = failed_at(Some(&a));
                    }
                }
                CREATE_DIR => {
                    // With `p`, each directory on the way first, at either
                    // separator; only the last one's failure counts (the
                    // drive and `\\?\` prefixes fail on the way).
                    if job.b.read() == b'p' {
                        let mut i = 1;
                        while a.0.add(i).read() != 0 {
                            let c = a.0.add(i).read();
                            if c == u16::from(b'\\') || c == u16::from(b'/') {
                                a.0.add(i).write(0);
                                CreateDirectoryW(a.0, core::ptr::null_mut());
                                a.0.add(i).write(c);
                            }
                            i += 1;
                        }
                    }
                    if CreateDirectoryW(a.0, core::ptr::null_mut()) == 0 {
                        job.status = failed();
                    }
                }
                REMOVE_DIR => {
                    if RemoveDirectoryW(a.0) == 0 {
                        job.status = failed();
                    }
                }
                RENAME => {
                    let Some(b) = Wide::new(job.b) else {
                        job.status = INVALID_DATA * 10000;
                        return;
                    };
                    // Replacing the target, as `rename` does, even while it
                    // is open; where POSIX semantics are refused (an older
                    // system, a FAT volume, another volume), a plain move,
                    // which also gives the error the caller sees.
                    if !posix_rename(&a, &b) && MoveFileExW(a.0, b.0, MOVEFILE_REPLACE_EXISTING) == 0 {
                        job.status = failed();
                    }
                }
                SYMLINK => {
                    if job.b_len == 0 {
                        job.status = INVALID_DATA * 10000;
                        return;
                    }
                    // The link's target is its text, as written.
                    let Some(target) = Wide::text(job.b.add(1), "") else {
                        job.status = INVALID_DATA * 10000;
                        return;
                    };
                    // Without administrator rights, where developer mode
                    // allows it.
                    let dir = u32::from(job.b.read() == b'd');
                    if CreateSymbolicLinkW(a.0, target.0, dir | SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE) == 0 {
                        job.status = failed();
                    }
                }
                SET_MODE => {
                    let [mode] = numbers::<1>(job.b);
                    let old = attributes(&a);
                    if mode < 0 || old == INVALID_ATTRIBUTES {
                        job.status = if mode < 0 { INVALID_DATA * 10000 } else { failed() };
                        return;
                    }
                    let new =
                        if mode & 0o200 == 0 { old | FILE_ATTRIBUTE_READONLY } else { old & !FILE_ATTRIBUTE_READONLY };
                    if new != old && SetFileAttributesW(a.0, new) == 0 {
                        job.status = failed();
                    }
                }
                LIST => {
                    if attributes(&a) == INVALID_ATTRIBUTES {
                        job.status = failed();
                        return;
                    }
                    if !is_dir(&a) {
                        job.status = NOT_A_DIRECTORY * 10000 + i64::from(ERROR_DIRECTORY);
                        return;
                    }
                    let Some(pattern) = Wide::with_suffix(job.a, "\\*") else { return };
                    // WIN32_FIND_DATAW: the name, 260 units, starts at 44.
                    let mut data = [0u8; 600];
                    let find = FindFirstFileW(pattern.0, data.as_mut_ptr());
                    if find == INVALID {
                        if GetLastError() != ERROR_FILE_NOT_FOUND {
                            job.status = failed();
                        }
                        return;
                    }
                    loop {
                        let name = units(data.as_ptr().add(44).cast(), 260);
                        let dot = u16::from(b'.');
                        if name != [dot] && name != [dot, dot] {
                            push_wide(job, name);
                            job.push(&[0]);
                        }
                        if FindNextFileW(find, data.as_mut_ptr()) == 0 {
                            break;
                        }
                    }
                    FindClose(find);
                }
                INFO => {
                    // "d" for a directory, else "f" and the size in bytes.
                    if is_dir(&a) {
                        job.push(b"d");
                        return;
                    }
                    let h = open(&a, FILE_READ_ATTRIBUTES, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL);
                    if h == INVALID {
                        job.status = failed();
                        return;
                    }
                    let mut size = 0i64;
                    let ok = GetFileSizeEx(h, &mut size) != 0;
                    let status = if ok { 0 } else { failed() };
                    CloseHandle(h);
                    if !ok {
                        job.status = status;
                        return;
                    }
                    job.push(b"f");
                    job.push_int(size);
                }
                OPEN => {
                    // `b`: r read, w write (truncate), a append, x write a
                    // new file, u read and write without truncating; a
                    // second letter `d`, direct I/O around the cache.
                    let (access, disposition) = match job.b.read() {
                        b'r' => (GENERIC_READ, OPEN_EXISTING),
                        b'w' => (GENERIC_WRITE, CREATE_ALWAYS),
                        b'a' => (FILE_APPEND_DATA, OPEN_ALWAYS),
                        b'x' => (GENERIC_WRITE, CREATE_NEW),
                        _ => (GENERIC_READ | GENERIC_WRITE, OPEN_ALWAYS),
                    };
                    let direct = job.b.add(1).read() == b'd';
                    let flags =
                        if direct { FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH } else { FILE_ATTRIBUTE_NORMAL };
                    let h = open(&a, access, disposition, flags);
                    if h == INVALID {
                        job.status = failed_at(Some(&a));
                        return;
                    }
                    job.push_int(h as i64);
                }
                SYNC_DIR => {
                    // NTFS journals its directories: what a rename or a
                    // creation changed is durable once it returns, and a
                    // directory cannot be flushed as a file.
                    if attributes(&a) == INVALID_ATTRIBUTES {
                        job.status = failed();
                    } else if !is_dir(&a) {
                        job.status = NOT_A_DIRECTORY * 10000 + i64::from(ERROR_DIRECTORY);
                    }
                }
                STAT => {
                    let link = job.b.read() == b'l';
                    let mut flags = FILE_FLAG_BACKUP_SEMANTICS;
                    if link {
                        flags |= FILE_FLAG_OPEN_REPARSE_POINT;
                    }
                    let h = open(&a, FILE_READ_ATTRIBUTES, OPEN_EXISTING, flags);
                    if h == INVALID {
                        job.status = failed();
                        return;
                    }
                    // BY_HANDLE_FILE_INFORMATION, in 32-bit words:
                    // attributes, three times, the volume, the size (high,
                    // low), links, the index (high, low).
                    let mut info = [0u32; 13];
                    let ok = GetFileInformationByHandle(h, info.as_mut_ptr()) != 0;
                    let status = if ok { 0 } else { failed() };
                    CloseHandle(h);
                    if !ok {
                        job.status = status;
                        return;
                    }
                    let attrs = info[0];
                    let kind: &[u8] = if link && attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                        b"l"
                    } else if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
                        b"d"
                    } else {
                        b"f"
                    };
                    job.push(kind);
                    let index = (u64::from(info[11]) << 32 | u64::from(info[12])) & (i64::MAX as u64);
                    let size = (u64::from(info[8]) << 32 | u64::from(info[9])) & (i64::MAX as u64);
                    // Windows keeps one permission: whether it may be written.
                    let bits: u64 = match (attrs & FILE_ATTRIBUTE_DIRECTORY != 0, attrs & FILE_ATTRIBUTE_READONLY != 0)
                    {
                        (true, false) => 0o777,
                        (true, true) => 0o555,
                        (false, false) => 0o666,
                        (false, true) => 0o444,
                    };
                    for v in [u64::from(info[7]), index, size] {
                        job.push(b" ");
                        job.push_int(v as i64);
                    }
                    // The last write, in 100 ns ticks since 1601, as
                    // nanoseconds since 1970.
                    let ticks = (u64::from(info[6]) << 32 | u64::from(info[5])) as i64;
                    job.push(b" ");
                    job.push_int(ticks.saturating_sub(116_444_736_000_000_000).saturating_mul(100));
                    job.push(b" ");
                    job.push_int(bits as i64);
                }
                READ_LINK => {
                    // Where the link leads, as the system resolves it.
                    let h = open(
                        &a,
                        FILE_READ_ATTRIBUTES,
                        OPEN_EXISTING,
                        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                    );
                    if h == INVALID {
                        job.status = failed();
                        return;
                    }
                    let mut info = [0u32; 13];
                    let is_link = GetFileInformationByHandle(h, info.as_mut_ptr()) != 0
                        && info[0] & FILE_ATTRIBUTE_REPARSE_POINT != 0;
                    if !is_link {
                        CloseHandle(h);
                        job.status = OTHER * 10000 + i64::from(ERROR_NOT_A_REPARSE_POINT % 10000);
                        return;
                    }
                    // The target as the link holds it, which a link that
                    // leads nowhere has too: the name to show of a
                    // symbolic link or a junction.
                    let mut data = [0u16; 8192 + 16];
                    let mut got = 0u32;
                    let read = DeviceIoControl(
                        h,
                        FSCTL_GET_REPARSE_POINT,
                        core::ptr::null_mut(),
                        0,
                        data.as_mut_ptr().cast(),
                        (data.len() * 2) as u32,
                        &mut got,
                        core::ptr::null_mut(),
                    ) != 0;
                    CloseHandle(h);
                    let tag = u32::from(data[0]) | u32::from(data[1]) << 16;
                    // After the tag and two lengths: the offsets and
                    // lengths, in bytes, of the two names, then for a
                    // symbolic link its flags, then the names.
                    let names = match tag {
                        IO_REPARSE_TAG_SYMLINK => Some(10),
                        IO_REPARSE_TAG_MOUNT_POINT => Some(8),
                        _ => None,
                    };
                    if let (true, Some(names)) = (read, names) {
                        let (from, len) = (names + usize::from(data[6]) / 2, usize::from(data[7]) / 2);
                        if len > 0 && from + len <= data.len() && (from + len) * 2 <= got as usize {
                            push_wide(job, &data[from..from + len]);
                            return;
                        }
                    }
                    let h = open(&a, FILE_READ_ATTRIBUTES, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
                    if h == INVALID {
                        job.status = failed();
                        return;
                    }
                    let mut buf = [0u16; 4096];
                    let n = GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) as usize;
                    let status = if n == 0 || n >= buf.len() { failed() } else { 0 };
                    CloseHandle(h);
                    if status != 0 {
                        job.status = status;
                        return;
                    }
                    // Without the `\\?\` the system puts in front.
                    let mut path = &buf[..n];
                    let prefix: [u16; 4] = [b'\\'.into(), b'\\'.into(), b'?'.into(), b'\\'.into()];
                    if path.starts_with(&prefix) {
                        path = &path[4..];
                    }
                    push_wide(job, path);
                }
                CURRENT_DIR => {
                    let mut buf = [0u16; 32768];
                    let n = GetCurrentDirectoryW(buf.len() as u32, buf.as_mut_ptr()) as usize;
                    if n == 0 || n >= buf.len() {
                        job.status = failed();
                        return;
                    }
                    push_wide(job, &buf[..n]);
                }
                EXE_PATH => {
                    let mut buf = [0u16; 32768];
                    let n = GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) as usize;
                    if n == 0 || n >= buf.len() {
                        job.status = failed();
                        return;
                    }
                    push_wide(job, &buf[..n]);
                }
                ENV => {
                    SetLastError(0);
                    let mut buf = [0u16; 32768];
                    let n = GetEnvironmentVariableW(a.0, buf.as_mut_ptr(), buf.len() as u32) as usize;
                    if n == 0 && GetLastError() != 0 {
                        job.status = NOT_FOUND * 10000;
                        return;
                    }
                    if n >= buf.len() {
                        job.status = OTHER * 10000;
                        return;
                    }
                    push_wide(job, &buf[..n]);
                }
                _ => job.status = UNSUPPORTED * 10000,
            }
        }
    }

    /// The handle the package gave: 0, 1 and 2 are the standard input,
    /// output and error, as on Unix (no real handle has those values).
    fn handle(v: i64) -> Handle {
        // SAFETY: no preconditions.
        unsafe {
            match v {
                0 => GetStdHandle(STD_INPUT),
                1 => GetStdHandle(STD_OUTPUT),
                2 => GetStdHandle(STD_ERROR),
                v => v as isize as Handle,
            }
        }
    }

    /// `LOCK`: one byte far past any file's end is locked, so the lock
    /// stays advisory: a locked range itself cannot be read or written by
    /// others on Windows.
    pub fn lock(job: &mut Job) {
        let [h, _] = numbers::<2>(job.a);
        if h < 0 {
            job.status = OTHER * 10000 + 6;
            return;
        }
        let h = handle(h);
        // SAFETY: `b` holds `b_len` bytes.
        let how = if job.b_len == 0 { b'u' } else { unsafe { *job.b } };
        let mut at = Overlapped::at(1 << 62);
        // SAFETY: `h` is a handle the package opened and `at` lives
        // through the call, which does not wait.
        unsafe {
            if how == b'x' || how == b's' {
                // LOCKFILE_FAIL_IMMEDIATELY 1, LOCKFILE_EXCLUSIVE_LOCK 2.
                let flags = if how == b'x' { 3 } else { 1 };
                // A lock held the other way is given up first, as `flock`
                // does: Windows would refuse the handle its own range.
                UnlockFileEx(h, 0, 1, 0, &mut at);
                let mut at = Overlapped::at(1 << 62);
                if LockFileEx(h, flags, 0, 1, 0, &mut at) != 0 {
                    job.push(b"1");
                } else if matches!(GetLastError(), 33 | 997) {
                    // ERROR_LOCK_VIOLATION, ERROR_IO_PENDING.
                    job.push(b"0");
                } else {
                    job.status = failed();
                }
            } else if UnlockFileEx(h, 0, 1, 0, &mut at) != 0 || GetLastError() == 158 {
                // 158: it was not locked.
                job.push(b"1");
            } else {
                job.status = failed();
            }
        }
    }

    fn on_handle(job: &mut Job) {
        let [h, x] = numbers::<2>(job.a);
        if h < 0 {
            job.status = OTHER * 10000 + 6;
            return;
        }
        let stdin = h == 0;
        let h = handle(h);
        // SAFETY: `h` is a handle the package opened, `b` holds `b_len`
        // bytes, and buffers are sized.
        unsafe {
            match job.op {
                CLOSE => {
                    if CloseHandle(h) == 0 {
                        job.status = failed();
                    }
                }
                READ_FD | READ_AT => {
                    // READ_FD: `b` is the most to read; READ_AT: `b` is the
                    // offset and the count.
                    let [p, q] = numbers::<2>(job.b);
                    let (mut offset, max) = if job.op == READ_FD { (-1, p) } else { (p, q) };
                    let mut want = max.clamp(0, 16 << 20) as usize;
                    if job.direct {
                        let (raw, buf) = aligned(want);
                        match read_some(h, buf, want, offset) {
                            Some(n) => job.push(core::slice::from_raw_parts(buf, n)),
                            None => job.status = failed(),
                        }
                        sys::dealloc(raw);
                        return;
                    }
                    let most = want;
                    job.reserve(most + TAIL);
                    let mut got = 0;
                    while got < want {
                        let Some(n) = read_some(h, job.out.add(got), want - got, offset) else {
                            job.status = failed();
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        got += n;
                        if offset >= 0 {
                            offset += n as i64;
                        }
                        if job.binary && stdin {
                            // As on Unix: what has arrived is the answer.
                            break;
                        }
                        if !job.binary && (got == want || job.op == READ_FD) {
                            // Finish a UTF-8 sequence cut at the end.
                            want = text_end(core::slice::from_raw_parts(job.out, got), most);
                        }
                    }
                    job.len = got;
                }
                WRITE_FD | WRITE_AT => {
                    let offset = if job.op == WRITE_FD { -1 } else { x.max(0) };
                    let ok = if job.direct {
                        let (raw, buf) = aligned(job.b_len);
                        core::ptr::copy_nonoverlapping(job.b, buf, job.b_len);
                        let ok = write_all(h, buf, job.b_len, offset);
                        sys::dealloc(raw);
                        ok
                    } else {
                        write_all(h, job.b, job.b_len, offset)
                    };
                    if !ok {
                        job.status = failed();
                    }
                }
                ALLOCATE => {
                    // Grow the file to the end of the range; Windows fills
                    // what it adds with zeros, on the disk.
                    let [length] = numbers::<1>(job.b);
                    let end = if x < 0 || length < 0 { None } else { x.checked_add(length) };
                    let Some(end) = end else {
                        job.status = OTHER * 10000 + 87;
                        return;
                    };
                    let mut size = 0i64;
                    if GetFileSizeEx(h, &mut size) == 0 {
                        job.status = failed();
                        return;
                    }
                    if end > size {
                        let mut here = 0i64;
                        let ok = SetFilePointerEx(h, 0, &mut here, 1) != 0
                            && SetFilePointerEx(h, end, core::ptr::null_mut(), 0) != 0
                            && SetEndOfFile(h) != 0;
                        let status = if ok { 0 } else { failed() };
                        SetFilePointerEx(h, here, core::ptr::null_mut(), 0);
                        job.status = status;
                    }
                }
                SYNC | SYNC_DATA => {
                    if FlushFileBuffers(h) == 0 {
                        job.status = failed();
                    }
                }
                SIZE => {
                    let mut size = 0i64;
                    if GetFileSizeEx(h, &mut size) == 0 {
                        job.status = failed();
                        return;
                    }
                    job.push_int(size);
                }
                TERMINAL => {
                    let mut mode = 0u32;
                    if GetConsoleMode(h, &mut mode) == 0 {
                        job.status = NOT_FOUND * 10000;
                        return;
                    }
                    // CONSOLE_SCREEN_BUFFER_INFO: the window's left, top,
                    // right and bottom are its 6th to 9th 16-bit fields.
                    // The input has no screen buffer: the output's size.
                    let mut info = [0i16; 11];
                    let screen = if GetConsoleScreenBufferInfo(h, info.as_mut_ptr()) != 0 {
                        true
                    } else {
                        GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT), info.as_mut_ptr()) != 0
                    };
                    let (cols, rows) = if screen {
                        (i64::from(info[7]) - i64::from(info[5]) + 1, i64::from(info[8]) - i64::from(info[6]) + 1)
                    } else {
                        (0, 0)
                    };
                    job.push_int(cols);
                    job.push(b" ");
                    job.push_int(rows);
                }
                _ => job.status = UNSUPPORTED * 10000,
            }
        }
    }
}
