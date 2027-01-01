// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4): `dovy run --record` writes what a run
//! took from outside, and `dovy replay` runs the same build again on those
//! values.
//!
//! The `dovy` tool starts the program with `DOVY_RECORD=FILE` or
//! `DOVY_REPLAY=FILE` in its environment. A run with neither pays one load
//! and one branch ([`on`]) at each entry below, and nothing else.
//!
//! **Stage 1**: the inputs. The arguments, the hash seed, each reading of
//! a clock, each environment variable read, each value from the system's
//! random source, the number of cores and what the runtime reports about
//! itself.
//!
//! **Stage 2**: the order of the ordered operations. A fiber's
//! steps depend on another fiber only where the runtime lets one see or
//! wait for another: starting a fiber and its end, waiting for one, a
//! cancellation and each look at it, a task's failure, taking and giving
//! back an object lock (so `waitUntil`, channels and `select`, which are
//! made of them), a `lazy let`, a timeout armed, firing and disarmed, a
//! line printed, and each atomic step of an atomic value or a lock-free
//! collection with the retiring and the release of their blocks (a
//! program recorded or replayed is built so that these steps are calls
//! of the runtime, [`atomic`]). Recording writes each of
//! them, with its fiber, in the order they took effect: the line is
//! written inside the lock that makes the effect one step. Replaying runs
//! the program on one carrier, and a fiber that comes to such an operation
//! waits until it is the next one of the recording ([`turn`]): no count of
//! preemption checks is needed, since what a fiber does between two of
//! its ordered operations depends on no other fiber.
//!
//! **Stage 3**: the result of each operation on a file, the network or a
//! process, of each line read from the console and of each look at what
//! the system asked of the program ([`FILE`] and the kinds after it): the
//! replay gives it back and touches nothing. An operation whose arguments
//! are not the recorded ones, the bytes it writes among them, diverges.
//!
//! **Stage 4**, the simulations of 19.9, clusters among them: whether a
//! fiber entered one is an input, and so is each reading of its virtual
//! clock. The order holds the rest, its timeouts included, so a replay
//! simulates nothing. The result of a C function declared
//! `@Foreign(writes = false)` is an input too ([`FOREIGN`]).
//!
//! **Stage 5**: the settings marked `@Hidden` ([`SECRET`]). The recording
//! holds the digest of the value read, and the replay takes the value from
//! the file of `dovy replay --secrets` ([`given`]).
//!
//! The parts of a parallel loop write nothing another part does, so a
//! recorded run and its replay run them one after the other on the
//! calling fiber.
//!
//! Everything else that reaches outside a fiber (any other
//! foreign call, a platform thread) is outside what is built: the recording ends there with a mark, and the
//! replay stops there and says so ([`outside`]). The program that is
//! recorded is never stopped.
//!
//! **The file.** Little-endian, readable by its owner only:
//!
//! ```text
//! "DOVYTRACE\n"  format: u32  stage: u32
//! hash keys: 4 x u64       `dovy_rt_hash_keys`
//! build, target            texts (a length, then the bytes)
//! arguments                a count, then texts
//! operations, each:
//!   an input or the last one:  kind: u8  fiber  object  digest: u64  payload
//!   an ordered operation:      kind: u8  fiber  object  value
//! ```
//!
//! Lengths, counts, `fiber`, `object` and `value` are LEB128 numbers. A
//! fiber is named by its number: 0 for `main`, then one more for each
//! fiber started, in the order of the recording. An object (a lock, a
//! `lazy let`) is named by the order in which the recording first met it,
//! never by its address. The payload
//! of an input is its value; the last operation says how the recording
//! ended: [`ENDED`] with the exit status, [`MARK`] with the operation that
//! is outside the stage and where it was, [`LIMIT`] when `--record-limit`
//! was reached. A recording without one was cut (the program was killed).
//! Digests are SipHash-2-4 under the recording's key: 16 random bytes in
//! `FILE.key` beside the recording, the owner's only too, and never in the
//! recording itself, so that who holds a recording alone cannot try short
//! values against its digests. A replay needs the key and stops at the
//! start without it.
//!
//! **An encrypted recording** (`--record-key FILE`, whose 32 bytes come in
//! `DOVY_RECORD_KEY=FILE`) holds the same bytes in sealed parts:
//!
//! ```text
//! "DOVYCRYPT\n"  format: u32 (1)  start: 8 random bytes
//! parts, each:   size: u32  the bytes, encrypted  tag: 16 bytes
//! ```
//!
//! A part is sealed with ChaCha20-Poly1305 under the key of FILE. Its
//! nonce is `start`, then the part's number (u32, from 0), so no part can
//! be moved, and the 22 bytes before the parts are authenticated with
//! each. A file cut between two parts reads as a recording that was cut.
//!
//! `src/compiler-rs/dovy_cli/src/replay.rs` and `src/compiler/src/replay.dovy` read the
//! same formats.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use crate::diag::Text;
use crate::{fiber, seal, sys};

const OFF: u8 = 0;
const RECORDING: u8 = 1;
const REPLAYING: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(OFF);

/// Whether this run is recorded or replayed.
#[inline(always)]
pub(crate) fn on() -> bool {
    MODE.load(Ordering::Relaxed) != OFF
}

/// Whether a recorded run or a replay holds the program's end: what other
/// fibers print from then on, until the process is gone, is not of the run.
static OVER: AtomicBool = AtomicBool::new(false);

/// Whether a recorded run or a replay is over.
pub(crate) fn over() -> bool {
    OVER.load(Ordering::Relaxed)
}

const MAGIC: &[u8] = b"DOVYTRACE\n";
const FORMAT: u32 = 2;
/// An encrypted recording: what it starts with, its format, the size of
/// what comes before its parts, and the largest part.
const SEALED_MAGIC: &[u8] = b"DOVYCRYPT\n";
const SEALED_FORMAT: u32 = 1;
const SEALED_HEAD: usize = 22;
const PART: usize = ROOM;
/// What the header holds a digest of, under the recording's key: a replay
/// given another key says so at the start, not at the first operation.
const KEY_CHECK: &[u8] = b"dovy recording key";
const STAGE: u32 = 5;

/// Whether this run is a replay.
#[inline(always)]
pub(crate) fn replaying() -> bool {
    MODE.load(Ordering::Relaxed) == REPLAYING
}

/// The kinds of operation. Below `0x40`, inputs.
const CLOCK: u8 = 1;
pub(crate) const SYSTEM: u8 = 2;
const CARRIERS: u8 = 3;
/// An operation on a file, on the network or on a process, and what the
/// system asked of the program: the status and the result. A replay gives
/// them back and does nothing outside.
pub(crate) const FILE: u8 = 4;
pub(crate) const NETWORK: u8 = 5;
pub(crate) const PROCESS: u8 = 6;
pub(crate) const SIGNAL: u8 = 7;
/// A line of the console's input, with status 1 at its end.
pub(crate) const CONSOLE: u8 = 8;
/// Whether a fiber entered a simulation (19.9).
const SIMULATION: u8 = 9;
/// The result of a C function declared `writes = false`; the digest is of
/// its arguments, the addresses among them left out.
const FOREIGN: u8 = 10;
/// The value of a `@Hidden` setting: its status and its digest.
pub(crate) const SECRET: u8 = 11;
/// From `0x40`, the ordered operations. A fiber starts another, whose
/// number is the object; a fiber's function has returned.
const START: u8 = 0x40;
const END: u8 = 0x41;
/// A fiber has waited for another, the object: the value says whether
/// that one had ended (`await`), or is what cancels the waiting fiber
/// (the end of a block that holds a task).
pub(crate) const JOIN: u8 = 0x42;
/// The end of a block that holds a task begins to wait for it.
pub(crate) const LOOK: u8 = 0x43;
/// A look at whether the fiber is cancelled: the value is by what.
pub(crate) const CHECK: u8 = 0x44;
/// A fiber cancels another, the object.
pub(crate) const CANCEL: u8 = 0x45;
/// A task failed: its siblings are cancelled and its owner told.
pub(crate) const FAILED: u8 = 0x46;
/// An owner takes the failure of its tasks; it leaves a `runCaught`; its
/// function returns with a failure of its tasks left.
pub(crate) const SEEN: u8 = 0x47;
pub(crate) const LEAVE: u8 = 0x48;
pub(crate) const DROP: u8 = 0x49;
/// A fiber enters the `close()` of a dying object, where a cancellation
/// waits, and leaves it.
pub(crate) const SHIELD: u8 = 0x4A;
pub(crate) const UNSHIELD: u8 = 0x4B;
/// An object lock, the object, is taken and given back; `locked(a, b)`
/// chose which of the two it takes first.
pub(crate) const TAKE: u8 = 0x50;
pub(crate) const RELEASE: u8 = 0x51;
pub(crate) const PAIR: u8 = 0x52;
/// A fiber begins to compute a `lazy let`, the object, and has computed
/// it.
pub(crate) const ONCE_BEGIN: u8 = 0x58;
pub(crate) const ONCE_DONE: u8 = 0x59;
/// A fiber reads a computed `lazy let` whose value may hold tasks: the end
/// of the program releases it while these run, and they may read it.
pub(crate) const ONCE_READ: u8 = 0x5A;
/// The end of the program looks whether tasks still run, or takes a
/// `lazy let`, the object, to release it: the value is 1 when they do, or
/// when there is one.
pub(crate) const LET_GO: u8 = 0x5B;
/// A timeout is armed, with its number as the value, and disarmed; and
/// it fires on the fiber that is the object, which is no fiber's step:
/// the scheduler does it when its time has come.
pub(crate) const ARM: u8 = 0x68;
pub(crate) const DISARM: u8 = 0x69;
pub(crate) const FIRE: u8 = 0x6A;
/// One atomic step on a word of a lock-free collection or an atomic
/// value: the value is which step ([`LOAD`]...), plus 16 when a
/// compare-and-swap swapped. A program built for a recorded run makes
/// them through the runtime.
pub(crate) const ATOM: u8 = 0x70;
/// A block is retired from a lock-free collection: its number is the
/// order of these.
pub(crate) const RETIRE: u8 = 0x71;
/// A retired block is released: the value is its number times 256, plus
/// twice how deep in such releases the fiber is, plus 1 for the first of
/// a round.
pub(crate) const RECLAIM: u8 = 0x72;
/// A fiber gives up a reference to a shared object whose end the program
/// can see: the value says whether it was the last one, so this fiber runs
/// its `close()` and releases what it holds. A fiber about to change a
/// list of such objects finds whether it alone holds the list, which it
/// then changes in place. A weak reference to a shared object is read: the
/// value says whether the object was still there.
pub(crate) const GIVE_UP: u8 = 0x78;
pub(crate) const ALONE: u8 = 0x79;
pub(crate) const WEAK_READ: u8 = 0x7A;
/// The program reads the identity of an object: the value is the address
/// it had in the recorded run.
const IDENTITY: u8 = 0x7B;
/// A fiber asks which stripe of a striped counter it adds to: the value.
const STRIPE: u8 = 0x7C;
/// A test clock's wait, until every other fiber of its test waits, is over.
pub(crate) const SETTLE: u8 = 0x7D;
pub(crate) const LOAD: u64 = 1;
pub(crate) const STORE: u64 = 2;
pub(crate) const SWAP: u64 = 3;
pub(crate) const CAS: u64 = 4;
pub(crate) const ADD: u64 = 5;
/// Every fiber waits and nothing can wake one: the program fails here.
pub(crate) const DEADLOCK: u8 = 0x61;
/// A line printed: the object is 1 for standard output and 2 for standard
/// error, the value the digest of the line.
pub(crate) const OUTPUT: u8 = 0x60;
/// How a recording ended.
const ENDED: u8 = 0xF0;
const MARK: u8 = 0xF1;
const LIMIT: u8 = 0xF2;

/// The exit status of a replay that diverged, and of one that stopped
/// where the recording stops being exact.
const DIVERGED: i32 = 71;
const STOPPED: i32 = 72;
/// And of one that reached the operation `--until` names.
const REACHED: i32 = 73;

/// Any object, where [`turn`] is asked for an operation whose object the
/// recording tells.
pub(crate) const ANY: u64 = u64::MAX;

/// The clocks, as [`clock`] is told.
pub(crate) const MONOTONIC: u8 = 0;
pub(crate) const CPU: u8 = 1;
pub(crate) const WALL: u8 = 2;

/// What is kept in memory before it goes to the file. A program that is
/// killed loses at most this much of its recording.
const ROOM: usize = 16 * 1024;
/// What the last operation of a recording needs at most: its text is cut
/// to fit.
const LAST_ROOM: usize = 2048;

struct State {
    /// The recording's path, with a final NUL, and its length without.
    path: *mut u8,
    path_len: usize,
    /// Recording: operations not written yet.
    buf: *mut u8,
    len: usize,
    /// An encrypted recording: its key, what comes before its parts, the
    /// number of the next one, and room for one with its size and tag;
    /// null when the recording is not encrypted.
    seal_key: [u8; 32],
    head: [u8; SEALED_HEAD],
    parts: u32,
    part: *mut u8,
    /// Replaying: the file of `--secrets`, its path and its text.
    secrets_path: &'static [u8],
    secrets: &'static [u8],
    /// Bytes in the file, and the most it may hold (0 for no limit).
    written: u64,
    limit: u64,
    /// Replaying: the whole recording, and where the next operation is.
    data: *const u8,
    size: usize,
    at: usize,
    /// Replaying: where the arguments start, and how many there are.
    args_at: usize,
    args: usize,
    key: [u64; 2],
    /// Operations recorded or replayed so far.
    count: u64,
    /// The number the next fiber started gets.
    fibers: u64,
    /// Replaying: the fibers started that have not ended; for each fiber
    /// number, the fiber when it waits for its turn; how many do; and the
    /// operation `--until` names, or 0.
    live: u64,
    waiters: *mut *mut u8,
    waiters_room: usize,
    waiting: u64,
    until: u64,
    /// The number of each object met: addresses (0 for a free place, 1
    /// for one given up), their numbers, the places, those used, the
    /// objects there, and the number of the next one.
    keys: *mut usize,
    numbers: *mut u64,
    places: usize,
    used: usize,
    held: usize,
    objects: u64,
    /// The number the next block retired from a lock-free collection gets.
    retired: u64,
}

static BUSY: AtomicBool = AtomicBool::new(false);
// SAFETY (for every use below): written by `init` before any Dovy code
// runs, then only with `BUSY` held.
static mut STATE: State = State {
    path: core::ptr::null_mut(),
    path_len: 0,
    buf: core::ptr::null_mut(),
    len: 0,
    seal_key: [0; 32],
    head: [0; SEALED_HEAD],
    parts: 0,
    part: core::ptr::null_mut(),
    secrets_path: &[],
    secrets: &[],
    written: 0,
    limit: 0,
    data: core::ptr::null(),
    size: 0,
    at: 0,
    args_at: 0,
    args: 0,
    key: [0; 2],
    count: 0,
    fibers: 1,
    live: 1,
    waiters: core::ptr::null_mut(),
    waiters_room: 0,
    waiting: 0,
    until: 0,
    keys: core::ptr::null_mut(),
    numbers: core::ptr::null_mut(),
    places: 0,
    used: 0,
    held: 0,
    objects: 1,
    retired: 0,
};

/// The state, for the statement that asks: never kept across a call that
/// asks for it again.
fn state() -> &'static mut State {
    // SAFETY: as documented on `STATE`.
    unsafe { &mut *(&raw mut STATE) }
}

fn lock() {
    fiber::short_lock(&BUSY);
}

fn unlock() {
    BUSY.store(false, Ordering::Release);
}

// ------------------------------------------------------------- digests

/// SipHash-2-4 of the bytes written, under a 128-bit key.
struct Sip {
    v: [u64; 4],
    tail: u64,
    held: usize,
    total: usize,
}

impl Sip {
    fn new(key: [u64; 2]) -> Sip {
        Sip {
            v: [
                key[0] ^ 0x736f_6d65_7073_6575,
                key[1] ^ 0x646f_7261_6e64_6f6d,
                key[0] ^ 0x6c79_6765_6e65_7261,
                key[1] ^ 0x7465_6462_7974_6573,
            ],
            tail: 0,
            held: 0,
            total: 0,
        }
    }

    fn round(&mut self) {
        let v = &mut self.v;
        v[0] = v[0].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(13) ^ v[0];
        v[0] = v[0].rotate_left(32);
        v[2] = v[2].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(16) ^ v[2];
        v[0] = v[0].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(21) ^ v[0];
        v[2] = v[2].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(17) ^ v[2];
        v[2] = v[2].rotate_left(32);
    }

    fn word(&mut self, m: u64) {
        self.v[3] ^= m;
        self.round();
        self.round();
        self.v[0] ^= m;
    }

    fn write(&mut self, bytes: &[u8]) {
        self.total += bytes.len();
        for b in bytes {
            self.tail |= u64::from(*b) << (8 * self.held);
            self.held += 1;
            if self.held == 8 {
                let m = core::mem::take(&mut self.tail);
                self.held = 0;
                self.word(m);
            }
        }
    }

    /// A number, and a text with its length: so that two texts one after
    /// the other never read as one.
    fn number(&mut self, v: u64) {
        self.write(&v.to_le_bytes());
    }

    fn text(&mut self, bytes: &[u8]) {
        self.number(bytes.len() as u64);
        self.write(bytes);
    }

    fn finish(mut self) -> u64 {
        let last = self.tail | ((self.total as u64) << 56);
        self.word(last);
        self.v[2] ^= 0xff;
        for _ in 0..4 {
            self.round();
        }
        self.v[0] ^ self.v[1] ^ self.v[2] ^ self.v[3]
    }
}

fn digest_of(parts: impl FnOnce(&mut Sip)) -> u64 {
    let mut sip = Sip::new(state().key);
    parts(&mut sip);
    sip.finish()
}

// ------------------------------------------------------------- writing

/// Add `bytes` to what goes to the file. `BUSY` held, or in `init`.
fn put(bytes: &[u8]) {
    if state().len + bytes.len() > ROOM {
        flush();
    }
    if bytes.len() > ROOM {
        write_out(bytes);
        return;
    }
    let s = state();
    // SAFETY: `buf` holds `ROOM` bytes and `len + bytes.len()` fits.
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), s.buf.add(s.len), bytes.len()) };
    s.len += bytes.len();
}

fn put_number(mut v: u64) {
    let mut bytes = [0u8; 10];
    let mut n = 0;
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        bytes[n] = if v == 0 { b } else { b | 0x80 };
        n += 1;
        if v == 0 {
            break;
        }
    }
    put(&bytes[..n]);
}

fn put_text(bytes: &[u8]) {
    put_number(bytes.len() as u64);
    put(bytes);
}

fn flush() {
    let s = state();
    if s.len > 0 {
        // SAFETY: `len` bytes of `buf` were written.
        let bytes = unsafe { core::slice::from_raw_parts(s.buf, s.len) };
        s.len = 0;
        write_out(bytes);
    }
}

/// The nonce of part `n` of an encrypted recording that starts with `head`.
fn part_nonce(head: &[u8; SEALED_HEAD], n: u32) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..8].copy_from_slice(&head[SEALED_HEAD - 8..]);
    nonce[8..].copy_from_slice(&n.to_le_bytes());
    nonce
}

/// Append `bytes` to the recording, in sealed parts when it is encrypted.
fn write_out(bytes: &[u8]) {
    if state().part.is_null() {
        append(bytes);
        return;
    }
    for piece in bytes.chunks(PART) {
        let s = state();
        // SAFETY: `part` holds `PART` bytes, a size and a tag, and
        // `BUSY` is held.
        let room = unsafe { core::slice::from_raw_parts_mut(s.part, PART + 4 + seal::TAG) };
        let end = 4 + piece.len();
        room[..4].copy_from_slice(&(piece.len() as u32).to_le_bytes());
        room[4..end].copy_from_slice(piece);
        let tag = seal::seal(&s.seal_key, &part_nonce(&s.head, s.parts), &s.head, &mut room[4..end]);
        room[end..end + seal::TAG].copy_from_slice(&tag);
        // No two parts of a recording have one number: it ends at the last.
        let Some(next) = s.parts.checked_add(1) else {
            MODE.store(OFF, Ordering::Relaxed);
            return;
        };
        s.parts = next;
        if !append(&room[..end + seal::TAG]) {
            return;
        }
    }
}

/// Append `bytes` to the file. A recording that cannot be written is
/// given up, and the program goes on: `false`.
fn append(bytes: &[u8]) -> bool {
    let s = state();
    // SAFETY: `path` holds `path_len` bytes.
    let path = unsafe { core::slice::from_raw_parts(s.path, s.path_len) };
    if crate::fs::own_file(crate::fs::OWN_APPEND, path, bytes, &mut |_| {}) != 0 {
        if MODE.swap(OFF, Ordering::Relaxed) == RECORDING {
            sys::write_stderr(b"dovy: cannot write the recording ");
            sys::write_stderr(path);
            sys::write_stderr(b": the run goes on without it\n");
        }
        return false;
    }
    s.written += bytes.len() as u64;
    true
}

/// Whether an operation of `size` bytes still fits: when the recording
/// reaches its limit, it ends instead. `BUSY` held.
fn fits(kind: u8, size: u64) -> bool {
    let s = state();
    // Each sealed part has its size and its tag.
    let size = if s.part.is_null() { size } else { size + (size / PART as u64 + 1) * (4 + seal::TAG as u64) };
    let full = s.limit != 0 && kind < ENDED && s.written + s.len as u64 + size + LAST_ROOM as u64 > s.limit;
    if full {
        last(LIMIT, 0, b"");
        return false;
    }
    state().count += 1;
    true
}

/// Write an input, or the last operation, whose payload is `head` then
/// `rest`. `BUSY` held.
fn operation(kind: u8, digest: u64, head: &[u8], rest: &[u8]) {
    if !fits(kind, (head.len() + rest.len() + 32) as u64) {
        return;
    }
    put(&[kind]);
    put_number(fiber::number());
    put_number(0);
    put(&digest.to_le_bytes());
    put_number((head.len() + rest.len()) as u64);
    put(head);
    put(rest);
}

/// Write an ordered operation of the running fiber. `BUSY` held.
fn ordered(kind: u8, object: u64, value: u64) {
    if !fits(kind, 32) {
        return;
    }
    put(&[kind]);
    put_number(fiber::number());
    put_number(object);
    put_number(value);
}

/// Whether operations of `kind` are written by [`ordered`].
fn is_ordered(kind: u8) -> bool {
    (START..ENDED).contains(&kind)
}

/// Write the operation that ends the recording, and stop recording.
fn last(kind: u8, digest: u64, payload: &[u8]) {
    MODE.store(OFF, Ordering::Relaxed);
    operation(kind, digest, &payload[..payload.len().min(LAST_ROOM - 64)], b"");
    flush();
}

// ------------------------------------------------------------- reading

struct Operation {
    kind: u8,
    fiber: u64,
    object: u64,
    digest: u64,
    value: u64,
    payload: &'static [u8],
    /// Where the operation after it starts.
    end: usize,
}

fn data() -> &'static [u8] {
    let s = state();
    if s.data.is_null() {
        return &[];
    }
    // SAFETY: `data` holds `size` bytes, kept for the program's life.
    unsafe { core::slice::from_raw_parts(s.data, s.size) }
}

fn number_at(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let b = *bytes.get(*at)?;
        *at += 1;
        if shift >= 64 {
            return None;
        }
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
    }
}

fn text_at<'a>(bytes: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let n = number_at(bytes, at)? as usize;
    let text = bytes.get(*at..at.checked_add(n)?)?;
    *at += n;
    Some(text)
}

fn word_at(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let v = u64::from_le_bytes(bytes.get(*at..*at + 8)?.try_into().ok()?);
    *at += 8;
    Some(v)
}

/// The next operation of the recording, which stays the next one, or
/// `None` where the recording was cut. `BUSY` held.
fn peek() -> Option<Operation> {
    peek_at(state().at)
}

/// The operation of the recording at `at`.
fn peek_at(mut at: usize) -> Option<Operation> {
    let bytes = data();
    let kind = *bytes.get(at)?;
    at += 1;
    let fiber = number_at(bytes, &mut at)?;
    let object = number_at(bytes, &mut at)?;
    if is_ordered(kind) {
        let value = number_at(bytes, &mut at)?;
        return Some(Operation { kind, fiber, object, digest: 0, value, payload: &[], end: at });
    }
    let digest = word_at(bytes, &mut at)?;
    let payload = text_at(bytes, &mut at)?;
    Some(Operation { kind, fiber, object, digest, value: 0, payload, end: at })
}

// ------------------------------------------------------------- start

/// The value of the environment variable `name` (with a final NUL), which
/// is then removed: a program this one starts is not this run.
fn taken(name: &[u8]) -> Option<&'static [u8]> {
    let value = sys::env_value(name)?;
    let copy = sys::alloc(value.len() + 1);
    // SAFETY: `copy` has room for the value and a NUL.
    let kept = unsafe {
        core::ptr::copy_nonoverlapping(value.as_ptr(), copy, value.len());
        copy.add(value.len()).write(0);
        core::slice::from_raw_parts(copy, value.len())
    };
    sys::env_remove(name);
    Some(kept)
}

/// Start recording or replaying when the environment asks for it. Called
/// once, after the hash keys and the arguments are set and before any
/// Dovy code runs.
pub(crate) fn init() {
    let replay = taken(b"DOVY_REPLAY\0");
    let record = taken(b"DOVY_RECORD\0");
    let build = taken(b"DOVY_RECORD_BUILD\0").unwrap_or(b"");
    let number = |v: Option<&'static [u8]>| {
        v.and_then(|v| core::str::from_utf8(v).ok()).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0)
    };
    let limit = number(taken(b"DOVY_RECORD_LIMIT\0"));
    let sealed = taken(b"DOVY_RECORD_KEY\0");
    let secrets = taken(b"DOVY_REPLAY_SECRETS\0");
    let until = number(taken(b"DOVY_REPLAY_UNTIL\0"));
    let s = state();
    if let Some(path) = replay {
        s.path = path.as_ptr().cast_mut();
        s.path_len = path.len();
        s.until = until;
        let sealed = sealed.is_some_and(|file| {
            s.seal_key = sealing_key(file);
            true
        });
        if let Some(file) = secrets {
            s.secrets_path = file;
            s.secrets = whole_file(file).unwrap_or_else(|| {
                sys::write_stderr(b"dovy replay: cannot read ");
                sys::write_stderr(file);
                sys::write_stderr(b", the file of `--secrets`\n");
                sys::exit(crate::FAILURE_STATUS)
            });
        }
        load(path, sealed);
    } else if let Some(path) = record {
        s.path = path.as_ptr().cast_mut();
        s.path_len = path.len();
        s.limit = limit;
        s.buf = sys::alloc(ROOM);
        if let Some(file) = sealed {
            s.seal_key = sealing_key(file);
            s.head[..SEALED_MAGIC.len()].copy_from_slice(SEALED_MAGIC);
            s.head[SEALED_MAGIC.len()..SEALED_HEAD - 8].copy_from_slice(&SEALED_FORMAT.to_le_bytes());
            s.part = sys::alloc(PART + 4 + seal::TAG);
            // Without them two recordings could share their nonces.
            if s.part.is_null() || !sys::random_bytes(&mut s.head[SEALED_HEAD - 8..]) {
                sys::write_stderr(b"dovy: cannot encrypt the recording: the system gives no random bytes\n");
                sys::exit(crate::FAILURE_STATUS);
            }
        }
        start(path, build);
    }
}

/// The bytes of the file at `path`, kept for the program's life.
fn whole_file(path: &[u8]) -> Option<&'static [u8]> {
    let mut found = None;
    let status = crate::fs::own_file(crate::fs::OWN_READ, path, b"", &mut |bytes| found = Some(kept(&[bytes])));
    if status == 0 { Some(found.unwrap_or(&[])) } else { None }
}

/// A copy of `parts`, one after the other, kept for the program's life.
fn kept(parts: &[&[u8]]) -> &'static [u8] {
    let size = parts.iter().map(|p| p.len()).sum::<usize>();
    let copy = sys::alloc(size.max(1));
    let mut at = 0;
    for p in parts {
        // SAFETY: `copy` has room for every part.
        unsafe { core::ptr::copy_nonoverlapping(p.as_ptr(), copy.add(at), p.len()) };
        at += p.len();
    }
    // SAFETY: `size` bytes were written, and nothing else has them.
    unsafe { core::slice::from_raw_parts(copy, size) }
}

/// A value the file of `--secrets` gives for `name`, from the `n`th line
/// that names it (an option may be given twice): what follows `name=`, or, after `name=@`, the content of the file named
/// there, from the directory of the file of `--secrets`.
fn given(name: &[u8], n: usize) -> Option<&'static [u8]> {
    let lines = state().secrets.split(|b| *b == b'\n').filter_map(|l| {
        let l = l.strip_suffix(b"\r").unwrap_or(l);
        l.strip_prefix(name)?.strip_prefix(b"=")
    });
    let line = lines.skip(n).next()?;
    let Some(file) = line.strip_prefix(b"@") else { return Some(line) };
    let separator = |b: &u8| *b == b'/' || cfg!(windows) && *b == b'\\';
    let whole = file.first().is_some_and(separator) || cfg!(windows) && file.get(1) == Some(&b':');
    let beside = state().secrets_path;
    let dir = if whole { 0 } else { beside.iter().rposition(separator).map_or(0, |i| i + 1) };
    whole_file(kept(&[&beside[..dir], file]))
}

/// Replaying: the secret `name`, whose digest the recording holds. The
/// line breaks at the end of the value given may differ, since a file of
/// one secret often ends with one.
fn secret(name: &[u8], digest: u64) -> &'static [u8] {
    let is = |v: &[u8]| digest_of(|d| d.text(v)) == digest;
    let mut why = Text::new();
    let mut n = 0;
    while let Some(value) = given(name, n) {
        n += 1;
        if is(value) {
            return value;
        }
        let end = value.iter().rposition(|b| *b != b'\n' && *b != b'\r').map_or(0, |i| i + 1);
        for ending in [&b""[..], b"\n", b"\r\n"] {
            let value = kept(&[&value[..end], ending]);
            if is(value) {
                return value;
            }
        }
    }
    if n > 0 {
        why.push(b"the value `--secrets` gives for ");
        why.push(name);
        why.push(b" is not the one of the recorded run");
    } else {
        why.push(b"the recording does not hold the secret ");
        why.push(name);
        why.push(b": give it to `dovy replay --secrets FILE`, on a line `");
        why.push(name);
        why.push(b"=VALUE` of that file, or `");
        why.push(name);
        why.push(b"=@PATH` for the content of another");
    }
    stopped(why.bytes())
}

/// The key of encrypted recordings in the file at `path` (with a final
/// NUL past its end): 32 bytes, or the program does not start.
fn sealing_key(path: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    let mut whole = false;
    let status = crate::fs::own_file(crate::fs::OWN_READ, path, b"", &mut |bytes| {
        if bytes.len() == key.len() {
            key.copy_from_slice(bytes);
            whole = true;
        }
    });
    if status != 0 || !whole {
        sys::write_stderr(b"dovy: ");
        sys::write_stderr(path);
        sys::write_stderr(b" is not a key of `--record-key`, which is a file of 32 bytes\n");
        sys::exit(crate::FAILURE_STATUS);
    }
    key
}

/// Decrypt the encrypted recording in `bytes` where it lies, and move its
/// parts together at the start: their size, or why it cannot be read. A
/// part cut short ends it, as an operation cut short does.
fn unsealed(key: &[u8; 32], bytes: &mut [u8]) -> Result<usize, &'static [u8]> {
    let Some(head) = bytes.get(..SEALED_HEAD).and_then(|h| <[u8; SEALED_HEAD]>::try_from(h).ok()) else {
        return Err(b"is cut in its header");
    };
    if head[SEALED_MAGIC.len()..SEALED_HEAD - 8] != SEALED_FORMAT.to_le_bytes() {
        return Err(b"was written by a newer dovy");
    }
    let (mut at, mut to, mut n) = (SEALED_HEAD, 0, 0u32);
    while let Some(size) = bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes) {
        let (from, end) = (at + 4, at + 4 + size as usize);
        if size as usize <= PART && end + seal::TAG > bytes.len() {
            break;
        }
        let mut tag = [0u8; seal::TAG];
        if size as usize <= PART {
            tag.copy_from_slice(&bytes[end..end + seal::TAG]);
        }
        if size as usize > PART || !seal::open(key, &part_nonce(&head, n), &head, &mut bytes[from..end], &tag) {
            return Err(if n == 0 {
                b"is encrypted with another key than the one `--record-key` names"
            } else {
                b"was changed after it was written"
            });
        }
        bytes.copy_within(from..end, to);
        to += size as usize;
        at = end + seal::TAG;
        n = n.wrapping_add(1);
    }
    Ok(to)
}

/// `path` with `.key` after it: where a recording's key is.
fn key_path(path: &[u8]) -> Text {
    let mut out = Text::new();
    out.push(path);
    out.push(b".key");
    out
}

/// An empty file at `path` that only its owner reads and writes.
fn owners_file(path: &[u8]) -> bool {
    use crate::fs::{OWN_MODE, OWN_WRITE, own_file};
    // 0o600: a recording holds what the program read.
    own_file(OWN_WRITE, path, b"", &mut |_| {}) == 0 && own_file(OWN_MODE, path, b"384", &mut |_| {}) == 0
}

/// Begin the recording at `path`: its key in a file beside it, an empty
/// file of the owner's, then the header.
fn start(path: &[u8], build: &[u8]) {
    let mut key = [0u8; 16];
    if !sys::random_bytes(&mut key) {
        key[..8].copy_from_slice(&sys::now().to_le_bytes());
        key[8..].copy_from_slice(&(sys::wall_now() as u64).to_le_bytes());
    }
    let beside = key_path(path);
    if state().buf.is_null()
        || !owners_file(path)
        || !owners_file(beside.bytes())
        || crate::fs::own_file(crate::fs::OWN_APPEND, beside.bytes(), &key, &mut |_| {}) != 0
    {
        sys::write_stderr(b"dovy: cannot write the recording ");
        sys::write_stderr(path);
        sys::write_stderr(b" and its key\n");
        sys::exit(crate::FAILURE_STATUS);
    }
    let s = state();
    s.key = [
        u64::from_le_bytes(key[..8].try_into().unwrap_or([0; 8])),
        u64::from_le_bytes(key[8..].try_into().unwrap_or([0; 8])),
    ];
    MODE.store(RECORDING, Ordering::Relaxed);
    if !s.part.is_null() {
        append(&s.head);
    }
    put(MAGIC);
    put(&FORMAT.to_le_bytes());
    put(&STAGE.to_le_bytes());
    for k in &crate::dovy_rt_hash_keys {
        put(&k.load(Ordering::Relaxed).to_le_bytes());
    }
    put(&digest_of(|d| d.text(KEY_CHECK)).to_le_bytes());
    put_text(build);
    put_text(crate::fs::target_triple().as_bytes());
    let argc = crate::ARGC.load(Ordering::Relaxed);
    let argv = crate::ARGV.load(Ordering::Relaxed);
    put_number(argc as u64);
    // The option before this argument, when it may be its hidden value.
    let mut hidden: Option<&[u8]> = None;
    for i in 0..argc {
        // SAFETY: `argv` holds `argc` C strings, by the C start-up code.
        let arg = unsafe {
            let p = argv.add(i).read();
            if p.is_null() { &[][..] } else { core::ffi::CStr::from_ptr(p).to_bytes() }
        };
        if !arg.starts_with(b"--") {
            match hidden.take() {
                Some(option) => put_secret_arg(b' ', option, arg),
                None => put_text(arg),
            }
            continue;
        }
        let end = arg.iter().position(|b| *b == b'=').unwrap_or(arg.len());
        let option = &arg[..end];
        let secret = i > 0 && option.len() > 2 && may_be_hidden(&option[2..]);
        let value = arg.get(end + 1..).unwrap_or(&[]);
        // `--password= VALUE`: the space is a slip, and what follows is one.
        hidden = (secret && value.is_empty()).then_some(option);
        if secret && !value.is_empty() {
            put_secret_arg(b'=', option, value);
        } else {
            put_text(arg);
        }
    }
    flush();
}

/// An argument that holds a secret (33.4), which no other starts as: a NUL,
/// the digest of the value, then `=` when the argument is `option=value` and
/// a space when it is the value alone, and the option.
fn put_secret_arg(shape: u8, option: &[u8], value: &[u8]) {
    put_number((10 + option.len()) as u64);
    put(&[0]);
    put(&digest_of(|d| d.text(value)).to_le_bytes());
    put(&[shape]);
    put(option);
}

/// Whether the option `path`, without its `--`, may give a `@Hidden`
/// setting: its keys are compared as the configuration does (24.3), whatever
/// their case and without `-` and `_`. Bytes that are not ASCII are left out
/// too, so that no other spelling of them passes.
fn may_be_hidden(path: &[u8]) -> bool {
    fn plain(key: &[u8]) -> impl Iterator<Item = u8> + '_ {
        key.iter().filter(|b| b.is_ascii_alphanumeric()).map(u8::to_ascii_lowercase)
    }
    let same = |a: &[u8], b: &[u8]| plain(a).eq(plain(b));
    crate::trace::any_hidden(&mut |name| match name.split_first() {
        Some((b'=', name)) => path.split(|b| *b == b'.').any(|key| same(key, name)),
        Some((b'~', name)) => path.rsplit(|b| *b == b'.').next().is_some_and(|key| same(key, name)),
        Some((b'+', _)) => false,
        // Under the root of a configuration type: is it one of its settings?
        Some((b'@', root)) => {
            let mut keys = path.split(|b| *b == b'.');
            let mut root = root.split(|b| *b == b'.').filter(|key| !key.is_empty());
            if !root.all(|r| keys.next().is_some_and(|key| same(key, r))) {
                return false;
            }
            let known = |key| crate::trace::any_hidden(&mut |n| n.strip_prefix(b"+").is_some_and(|n| same(key, n)));
            let mut keys = keys.peekable();
            keys.peek().is_none() || !keys.all(known)
        }
        _ => true,
    })
}

/// Read the recording at `path`, encrypted when `sealed`, and take its
/// hash keys and arguments.
fn load(path: &[u8], sealed: bool) {
    let refuse = |why: &[u8]| -> ! {
        sys::write_stderr(b"dovy replay: ");
        sys::write_stderr(path);
        sys::write_stderr(b": ");
        sys::write_stderr(why);
        sys::write_stderr(b"\n");
        sys::exit(crate::FAILURE_STATUS)
    };
    let status = crate::fs::own_file(crate::fs::OWN_READ, path, b"", &mut |bytes| {
        let copy = sys::alloc(bytes.len().max(1));
        // SAFETY: `copy` has room for the bytes.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), copy, bytes.len()) };
        let s = state();
        s.data = copy;
        s.size = bytes.len();
    });
    if status != 0 || state().data.is_null() {
        refuse(b"cannot be read");
    }
    if data().starts_with(SEALED_MAGIC) {
        if !sealed {
            refuse(b"is encrypted: `--record-key FILE` names its key");
        }
        let s = state();
        // SAFETY: `load` copied the `size` bytes, and nothing else has them.
        let bytes = unsafe { core::slice::from_raw_parts_mut(s.data.cast_mut(), s.size) };
        match unsealed(&s.seal_key, bytes) {
            Ok(size) => s.size = size,
            Err(why) => refuse(why),
        }
    } else if sealed {
        refuse(b"is not encrypted, and `--record-key` is for one that is");
    }
    let bytes = data();
    if !bytes.starts_with(MAGIC) {
        refuse(b"is not a recording");
    }
    let mut at = MAGIC.len();
    let header = (|| {
        let format = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
        let stage = u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?);
        at += 8;
        let mut hash = [0u64; 4];
        for k in &mut hash {
            *k = word_at(bytes, &mut at)?;
        }
        let check = if format == FORMAT { word_at(bytes, &mut at)? } else { 0 };
        let _build = text_at(bytes, &mut at)?;
        let target = text_at(bytes, &mut at)?;
        let args = number_at(bytes, &mut at)? as usize;
        let args_at = at;
        for _ in 0..args {
            text_at(bytes, &mut at)?;
        }
        Some((format, stage, hash, check, target, args, args_at))
    })();
    let Some((format, stage, hash, check, target, args, args_at)) = header else { refuse(b"is cut in its header") };
    if format < FORMAT {
        refuse(b"was written by an older dovy");
    }
    if format > FORMAT || stage > STAGE {
        refuse(b"was written by a newer dovy");
    }
    if target != crate::fs::target_triple().as_bytes() {
        refuse(b"was recorded on another target");
    }
    // The key, which is not in the recording.
    let beside = key_path(path);
    let mut key = [0u8; 16];
    let mut whole = false;
    let status = crate::fs::own_file(crate::fs::OWN_READ, beside.bytes(), b"", &mut |bytes| {
        if bytes.len() == key.len() {
            key.copy_from_slice(bytes);
            whole = true;
        }
    });
    if status != 0 || !whole {
        sys::write_stderr(b"dovy replay: the recording's key ");
        sys::write_stderr(beside.bytes());
        sys::write_stderr(b" is missing: a recording is replayed with the key written beside it\n");
        sys::exit(crate::FAILURE_STATUS);
    }
    let s = state();
    s.key = [
        u64::from_le_bytes(key[..8].try_into().unwrap_or([0; 8])),
        u64::from_le_bytes(key[8..].try_into().unwrap_or([0; 8])),
    ];
    if digest_of(|d| d.text(KEY_CHECK)) != check {
        sys::write_stderr(b"dovy replay: the key ");
        sys::write_stderr(beside.bytes());
        sys::write_stderr(b" is not this recording's: a recording is replayed with the key written beside it\n");
        sys::exit(crate::FAILURE_STATUS);
    }
    let s = state();
    s.args = args;
    s.args_at = args_at;
    s.at = at;
    for (k, v) in crate::dovy_rt_hash_keys.iter().zip(hash) {
        k.store(v, Ordering::Relaxed);
    }
    MODE.store(REPLAYING, Ordering::Relaxed);
}

// ------------------------------------------------------------- replay

/// Where the running fiber is, as lines of a trace.
fn place(out: &mut Text) {
    place_at(out, 0);
}

/// The same from the frame record at `record`, or 0 to search for one.
fn place_at(out: &mut Text, record: usize) {
    // Where Dovy code lies, which a walk of the stack needs.
    crate::trace::find_code();
    let mut stack = [0usize; crate::diag::DEPTH];
    let n = fiber::own_frames_at(&mut stack, 0, record);
    // The program's own frames: what it called in the prelude and the
    // standard library, whose files are named `<...>`, is left out unless
    // there is nothing else.
    let mut own = 0;
    for pc in &stack[..n] {
        crate::trace::frames_at(*pc, &mut |name, file, _| {
            own += usize::from(!name.is_empty() && !file.starts_with(b"<"));
        });
    }
    let mut shown = 0;
    for pc in &stack[..n] {
        crate::trace::frames_at(*pc, &mut |name, file, line| {
            if name.is_empty() || shown == 6 || (own != 0 && file.starts_with(b"<")) {
                return;
            }
            shown += 1;
            out.push(b"\n\tat ");
            out.push(name);
            out.push(b" ");
            out.push(file);
            if line != 0 {
                out.push(b":");
                out.int(line as u64);
            }
        });
    }
}

fn kind_name(kind: u8) -> &'static [u8] {
    match kind {
        CLOCK => b"a reading of the clock",
        SYSTEM => b"an input from the system",
        CARRIERS => b"the number of carriers",
        FILE => b"an operation on a file",
        NETWORK => b"an operation on the network",
        PROCESS => b"an operation on a process",
        SIGNAL => b"a look at what the system asked of the program",
        FOREIGN => b"a foreign call",
        SECRET => b"the reading of a secret",
        SIMULATION => b"the start of a simulation",
        SETTLE => b"the end of a test clock's wait",
        CONSOLE => b"a line of the console's input",
        START => b"the start of a fiber",
        END => b"the end of a fiber",
        JOIN => b"the end of a wait for a fiber",
        LOOK => b"the wait for a task at the end of its block",
        CHECK => b"a look at whether the fiber is cancelled",
        CANCEL => b"the cancellation of a fiber",
        FAILED => b"the failure of a task",
        SEEN => b"a task's failure taken by its owner",
        LEAVE => b"the end of a `runCaught`",
        DROP => b"the end of a function whose task failed",
        SHIELD => b"the start of a `close()`",
        UNSHIELD => b"the end of a `close()`",
        TAKE => b"an object lock taken",
        RELEASE => b"an object lock given back",
        PAIR => b"the order `locked(a, b)` takes its locks in",
        ONCE_BEGIN => b"the start of a `lazy let`",
        ONCE_DONE => b"the end of a `lazy let`",
        ONCE_READ => b"the reading of a `lazy let` that holds tasks",
        LET_GO => b"the release of a `lazy let` at the end of the program",
        OUTPUT => b"a line printed",
        DEADLOCK => b"a deadlock",
        ATOM => b"an atomic step",
        RETIRE => b"a block retired from a lock-free collection",
        RECLAIM => b"a retired block released",
        GIVE_UP => b"a reference to a shared object given up",
        ALONE => b"a change to a shared list",
        WEAK_READ => b"a weak reference read",
        IDENTITY => b"the identity of an object",
        STRIPE => b"an addition to a striped counter",
        ARM => b"a timeout armed",
        DISARM => b"a timeout disarmed",
        FIRE => b"a timeout firing",
        ENDED => b"the end of the program",
        MARK => b"an operation outside the recording's stage",
        LIMIT => b"the recording's size limit",
        _ => b"an operation this dovy does not know",
    }
}

/// End the replay: it is no longer the recorded run.
fn diverged(recorded: &[u8], asked: &[u8]) -> ! {
    MODE.store(OFF, Ordering::Relaxed);
    let mut out = Text::new();
    out.push(b"dovy replay: diverged at operation ");
    out.int(state().count + 1);
    out.push(b": the recording holds ");
    out.push(recorded);
    out.push(b", the program ");
    out.push(asked);
    place(&mut out);
    out.push(b"\nthis is another build, or the run used something the recording does not hold\n");
    sys::write_stderr(out.bytes());
    sys::exit_now(DIVERGED)
}

/// End the replay where the recording stops being exact.
fn stopped(why: &[u8]) -> ! {
    stopped_at(0, why)
}

/// The same, where the frame record at `record` says.
fn stopped_at(record: usize, why: &[u8]) -> ! {
    MODE.store(OFF, Ordering::Relaxed);
    let mut out = Text::new();
    out.push(b"dovy replay: stopped at operation ");
    out.int(state().count + 1);
    out.push(b": ");
    out.push(why);
    place_at(&mut out, record);
    out.push(b"\nreplay is exact up to here\n");
    sys::write_stderr(out.bytes());
    sys::exit_now(STOPPED)
}

/// What the recording says when it holds no further operation.
const CUT: &[u8] = b"the recording was cut here (the recorded program was stopped)";
const FULL: &[u8] = b"the recording reached its size limit (--record-limit)";

/// A debugger stops here, at the operation `dovy replay --until` names:
/// `operation` is its number, and the fiber that made it is running.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn dovy_replay_reached(operation: u64) -> u64 {
    core::hint::black_box(operation)
}

/// End the replay at the operation `--until` names, which it just made.
fn reached(op: &Operation) -> ! {
    MODE.store(OFF, Ordering::Relaxed);
    let mut out = Text::new();
    out.push(b"dovy replay: reached operation ");
    out.int(state().count);
    out.push(b": ");
    out.push(kind_name(op.kind));
    out.push(b", by fiber ");
    out.int(op.fiber);
    place(&mut out);
    out.push(b"\n");
    sys::write_stderr(out.bytes());
    dovy_replay_reached(state().count);
    sys::exit_now(REACHED)
}

/// The place of fiber `n` among those that wait for their turn. `BUSY`
/// held.
fn waiter(n: u64) -> *mut *mut u8 {
    let s = state();
    let n = n as usize;
    if n >= s.waiters_room {
        let room = (n + 1).next_power_of_two().max(64);
        let grown = sys::alloc(room * core::mem::size_of::<*mut u8>()).cast::<*mut u8>();
        // SAFETY: `grown` has room for `room` pointers, and the old table
        // holds `waiters_room` of them. The old table is not given back:
        // tables double, so all of them together are smaller than the last.
        unsafe {
            for i in 0..room {
                grown.add(i).write(if i < s.waiters_room { s.waiters.add(i).read() } else { core::ptr::null_mut() });
            }
        }
        s.waiters = grown;
        s.waiters_room = room;
    }
    // SAFETY: `n` is below `waiters_room`.
    unsafe { s.waiters.add(n) }
}

/// The fiber that waits for the turn the recording gives next, no longer
/// waiting; null when that fiber does not wait. `BUSY` held.
fn next_waiter() -> *mut u8 {
    // A timeout that fires before it is the scheduler's own: the fiber
    // whose operation follows does it as it takes its turn ([`upcoming`]).
    let mut op = peek();
    while let Some(fire) = op.as_ref().filter(|op| op.kind == FIRE) {
        op = peek_at(fire.end);
    }
    let Some(op) = op else { return core::ptr::null_mut() };
    if op.fiber as usize >= state().waiters_room {
        return core::ptr::null_mut();
    }
    // SAFETY: a place of the table.
    let f = unsafe { core::mem::replace(&mut *waiter(op.fiber), core::ptr::null_mut()) };
    if !f.is_null() {
        state().waiting -= 1;
    }
    f
}

/// The next operation of the recording that a fiber makes, after the
/// timeouts the recording fires before it have fired. Not done as the
/// operation before them is taken, whose effect comes first: done when a
/// fiber next looks for its turn. The scheduler's lock and `BUSY` held.
fn upcoming() -> Option<Operation> {
    loop {
        let op = peek()?;
        if op.kind != FIRE {
            return Some(op);
        }
        let s = state();
        s.at = op.end;
        s.count += 1;
        fiber::fire_replayed(op.value);
        if s.until != 0 && s.count == s.until {
            reached(&op);
        }
    }
}

/// The running fiber waits: `op`, the next operation of the recording,
/// is another fiber's. The scheduler's lock and `BUSY` held; both are
/// let go, and the fiber runs again when its turn may have come.
fn wait_turn(op: &Operation) {
    let s = state();
    if s.waiting + 1 >= s.live && op.kind == DEADLOCK {
        // Every fiber waits, as in the recorded run, which found here
        // that none could be woken: the replay fails as it did.
        s.at = op.end;
        s.count += 1;
        unlock();
        fiber::turn_unlock();
        fiber::deadlocked();
    }
    if s.waiting + 1 >= s.live {
        // Every other fiber waits for its turn too, so none comes to
        // the operation the recording holds next.
        let mut asked = Text::new();
        asked.push(b"has no fiber left to make it (fiber ");
        asked.int(op.fiber);
        asked.push(b" made it in the recording, and fiber ");
        asked.int(fiber::number());
        asked.push(b" waits for its own next operation)");
        diverged(kind_name(op.kind), asked.bytes());
    }
    // SAFETY: a place of the table.
    unsafe { *waiter(fiber::number()) = fiber::turn_fiber() };
    state().waiting += 1;
    unlock();
    fiber::turn_park();
}

/// Take the operation `op`, the next of the recording, which the running
/// fiber just reached: the fiber whose turn comes after it is made
/// ready. The scheduler's lock and `BUSY` held; `BUSY` is let go.
fn consume(op: &Operation) {
    let s = state();
    s.at = op.end;
    s.count += 1;
    match op.kind {
        START => s.live += 1,
        END => s.live -= 1,
        _ => {}
    }
    if s.until != 0 && s.count == s.until {
        reached(op);
    }
    let woken = next_waiter();
    unlock();
    if !woken.is_null() {
        fiber::turn_wake(woken);
    }
}

/// Replaying: wait until the next operation of the recording is the
/// running fiber's, and take it: it must be of `kind`, on `object`
/// unless that is [`ANY`], or on the object at the address `key` unless
/// that is 0. `None` when the replay is over.
fn take(kind: u8, object: u64, key: usize) -> Option<Operation> {
    loop {
        let waits = fiber::can_wait();
        if waits {
            fiber::turn_lock();
        }
        lock();
        if MODE.load(Ordering::Relaxed) != REPLAYING {
            unlock();
            if waits {
                fiber::turn_unlock();
            }
            return None;
        }
        let op = match if waits { upcoming() } else { peek() } {
            None => stopped(CUT),
            Some(op) if op.kind == LIMIT => stopped(FULL),
            Some(op) => op,
        };
        // A deadlock is no fiber's step: the recording holds it where
        // every fiber waited.
        if waits && (op.fiber != fiber::number() || op.kind == DEADLOCK) {
            wait_turn(&op);
            continue;
        }
        if op.kind != kind {
            let mut asked = Text::new();
            asked.push(b"came to ");
            asked.push(kind_name(kind));
            diverged(kind_name(op.kind), asked.bytes());
        }
        let object = if key == 0 { object } else { number(key) };
        if object != ANY && op.object != object {
            diverged(kind_name(op.kind), b"made it on another object");
        }
        if waits {
            consume(&op);
            fiber::turn_unlock();
        } else {
            let s = state();
            s.at = op.end;
            s.count += 1;
            unlock();
        }
        return Some(op);
    }
}

/// The value the recording holds for the input the program asks for.
fn replayed(kind: u8, digest: u64) -> &'static [u8] {
    match take(kind, 0, 0) {
        Some(op) if op.digest == digest => op.payload,
        Some(op) => {
            state().count -= 1;
            diverged(kind_name(op.kind), b"asked for it with other arguments")
        }
        None => &[],
    }
}

// ------------------------------------------------------------- order

/// Replaying: the running fiber comes to an ordered operation of `kind`
/// on `object`, and waits here until it is the next one of the recording;
/// the value recorded with it. Called before the operation takes effect,
/// with no lock held. 0 when the run is not a replay.
pub(crate) fn turn(kind: u8, object: u64) -> u64 {
    if !replaying() {
        return 0;
    }
    take(kind, object, 0).map_or(0, |op| op.value)
}

/// The ordered operation of `kind` on `object` took effect, with `value`.
/// Recording: it is written, so the caller holds the lock that makes the
/// effect and this line one step. Replaying: `want` is what [`turn`] gave
/// for it, and the replay ends when the value is another.
pub(crate) fn result(kind: u8, object: u64, value: u64, want: u64) {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                ordered(kind, object, value);
            }
            unlock();
        }
        REPLAYING if value != want => {
            state().count -= 1;
            diverged(kind_name(kind), b"made it with another result");
        }
        _ => {}
    }
}

/// One atomic step of a program built for a recorded run: `step` does it
/// and says whether a compare-and-swap swapped. Recording, the step and
/// its line are one step under the recorder's lock, which every atomic
/// step of the program then takes; replaying, it waits for its turn.
pub(crate) fn atomic(what: u64, step: impl FnOnce() -> (i64, bool)) -> i64 {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            let (value, swapped) = step();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                ordered(ATOM, 0, what | u64::from(swapped) << 4);
            }
            unlock();
            value
        }
        REPLAYING => {
            let want = turn(ATOM, 0);
            let (value, swapped) = step();
            result(ATOM, 0, what | u64::from(swapped) << 4, want);
            value
        }
        _ => step().0,
    }
}

/// Whether the program has started a fiber: until then nothing is shared,
/// and the order of what [`step`] records follows from the program alone.
static SHARED: AtomicBool = AtomicBool::new(false);

pub(crate) fn shared() -> bool {
    SHARED.load(Ordering::Relaxed)
}

/// One step on the counts of the object at `obj`, with its outcome, which
/// the order of these steps fixes. Recording, the step and its line are one
/// under the recorder's lock; replaying, it waits for its turn.
pub(crate) fn step(kind: u8, obj: *mut u8, step: impl FnOnce() -> bool) -> bool {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            let outcome = step();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                ordered(kind, number(obj as usize), u64::from(outcome));
            }
            unlock();
            outcome
        }
        REPLAYING => {
            let want = turn_on(kind, obj);
            let outcome = step();
            result(kind, 0, u64::from(outcome), want);
            outcome
        }
        _ => step(),
    }
}

/// As [`step`], for an outcome the order does not fix: replaying, it is the
/// recorded one, and `yes` makes it so when it was yes.
pub(crate) fn outcome(kind: u8, obj: *mut u8, real: impl FnOnce() -> bool, yes: impl FnOnce()) -> bool {
    if !replaying() {
        return step(kind, obj, real);
    }
    let Some(op) = take(kind, ANY, obj as usize) else { return real() };
    if op.value != 0 {
        yes();
    }
    op.value != 0
}

/// The address the program is told for the object at `obj`.
pub(crate) fn identity(obj: *mut u8) -> i64 {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            result_on(IDENTITY, obj, obj as u64, 0);
            obj as i64
        }
        REPLAYING => take(IDENTITY, ANY, obj as usize).map_or(obj as i64, |op| op.value as i64),
        _ => obj as i64,
    }
}

/// The stripe of a striped counter the running fiber is told, `real` when
/// recording.
pub(crate) fn stripe(real: i64) -> i64 {
    if replaying() {
        return turn(STRIPE, 0) as i64;
    }
    result(STRIPE, 0, real as u64, 0);
    real
}

/// A block is retired: its number, the order of these in the run.
pub(crate) fn retired() -> u64 {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            let s = state();
            let n = s.retired;
            s.retired += 1;
            if MODE.load(Ordering::Relaxed) == RECORDING {
                ordered(RETIRE, 0, 0);
            }
            unlock();
            n
        }
        REPLAYING => {
            let _ = take(RETIRE, 0, 0);
            let s = state();
            s.retired += 1;
            s.retired - 1
        }
        _ => 0,
    }
}

/// Recording: the retired block `number` is released now, at `depth`,
/// the `first` of its round or not.
pub(crate) fn reclaimed(number: u64, depth: u32, first: bool) {
    if MODE.load(Ordering::Relaxed) == RECORDING {
        lock();
        if MODE.load(Ordering::Relaxed) == RECORDING {
            ordered(RECLAIM, 0, number << 8 | u64::from(depth.min(127)) << 1 | u64::from(first));
        }
        unlock();
    }
}

/// Replaying: whether the running fiber's next operation in the recording
/// is the release of a retired block at `depth`, the first of a round or
/// not as `first` says; then the fiber waits for its turn, takes it and
/// gets the block's number. Called with no lock held.
pub(crate) fn reclaim_turn(depth: u32, first: bool) -> Option<u64> {
    loop {
        let waits = fiber::can_wait();
        if waits {
            fiber::turn_lock();
        }
        lock();
        let done = |found: Option<u64>| {
            unlock();
            if waits {
                fiber::turn_unlock();
            }
            found
        };
        if MODE.load(Ordering::Relaxed) != REPLAYING {
            return done(None);
        }
        let Some(next) = (if waits { upcoming() } else { peek() }) else { return done(None) };
        let next_end = next.end;
        // The running fiber's next operation, past those of the others.
        let me = fiber::number();
        let mut mine = Some(next);
        while let Some(op) = mine.as_ref().filter(|op| op.fiber != me || matches!(op.kind, FIRE | DEADLOCK)) {
            if op.kind >= ENDED {
                return done(None);
            }
            mine = peek_at(op.end);
        }
        let Some(mine) = mine else { return done(None) };
        let fits = mine.kind == RECLAIM
            && mine.value >> 1 & 127 == u64::from(depth.min(127))
            && mine.value & 1 == u64::from(first);
        if !fits {
            return done(None);
        }
        if next_end != mine.end {
            // Others come first: the fiber waits for its turn.
            match peek() {
                Some(next) if waits => wait_turn(&next),
                _ => return done(None),
            }
            continue;
        }
        if waits {
            consume(&mine);
            fiber::turn_unlock();
        } else {
            let s = state();
            s.at = mine.end;
            s.count += 1;
            unlock();
        }
        return Some(mine.value >> 8);
    }
}

/// [`turn`] for an operation on the object at `obj`, a lock or the cell
/// of a `lazy let`.
pub(crate) fn turn_on(kind: u8, obj: *mut u8) -> u64 {
    if !replaying() {
        return 0;
    }
    take(kind, ANY, obj as usize).map_or(0, |op| op.value)
}

/// [`result`] for an operation on the object at `obj`.
pub(crate) fn result_on(kind: u8, obj: *mut u8, value: u64, want: u64) {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                ordered(kind, number(obj as usize), value);
            }
            unlock();
        }
        _ => result(kind, 0, value, want),
    }
}

/// A fiber starts another: the number of the new one.
pub(crate) fn started() -> u64 {
    SHARED.store(true, Ordering::Relaxed);
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            let n = state().fibers;
            state().fibers += 1;
            if MODE.load(Ordering::Relaxed) == RECORDING {
                ordered(START, n, 0);
            }
            unlock();
            n
        }
        REPLAYING => {
            let Some(op) = take(START, ANY, 0) else { return 0 };
            let n = state().fibers;
            state().fibers += 1;
            if op.object != n {
                state().count -= 1;
                diverged(kind_name(START), b"started another fiber");
            }
            n
        }
        _ => 0,
    }
}

/// Whether the run is recorded or replayed, and started a fiber: what the
/// end of the program releases may then be read by other fibers.
pub(crate) fn crowd() -> bool {
    on() && SHARED.load(Ordering::Relaxed)
}

/// The running fiber's function has returned.
pub(crate) fn finished() {
    let want = turn(END, 0);
    result(END, 0, 0, want);
}

/// Where an address is looked up among the objects met.
fn place_of(key: usize, places: usize) -> usize {
    ((key >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) & (places - 1)
}

/// Which addresses may have a number: a bit for each of 4096 places an
/// address falls on, never cleared, so that the end of an object that
/// was never numbered takes no lock.
static NUMBERED: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];

fn numbered(key: usize) -> (&'static AtomicU64, u64) {
    let bit = place_of(key, 4096);
    (&NUMBERED[bit / 64], 1 << (bit % 64))
}

/// Where `key` is among the objects met, if it is. `BUSY` held.
fn found(key: usize) -> Option<usize> {
    let s = state();
    if s.places == 0 {
        return None;
    }
    let mut i = place_of(key, s.places);
    loop {
        // SAFETY: `i` is below `places`; a free place ends every chain,
        // since the table is never more than half used.
        let k = unsafe { s.keys.add(i).read() };
        if k == key {
            return Some(i);
        }
        if k == 0 {
            return None;
        }
        i = (i + 1) & (s.places - 1);
    }
}

/// Put `key` with `number` in a table that has room. `BUSY` held.
fn keep(key: usize, number: u64) {
    let s = state();
    let mut i = place_of(key, s.places);
    // SAFETY: as in `found`.
    unsafe {
        while s.keys.add(i).read() > 1 {
            i = (i + 1) & (s.places - 1);
        }
        if s.keys.add(i).read() == 0 {
            s.used += 1;
        }
        s.keys.add(i).write(key);
        s.numbers.add(i).write(number);
    }
    s.held += 1;
}

/// Room in the table of objects for one more. `BUSY` held.
fn make_room() {
    let s = state();
    if (s.used + 1) * 2 > s.places {
        // A new table, without the places given up.
        let places = ((s.held + 1) * 4).next_power_of_two().max(64);
        let (keys, numbers, old) = (s.keys, s.numbers, s.places);
        s.keys = sys::alloc(places * core::mem::size_of::<usize>()).cast();
        s.numbers = sys::alloc(places * core::mem::size_of::<u64>()).cast();
        s.places = places;
        s.used = 0;
        s.held = 0;
        // SAFETY: the new tables hold `places` entries, the old ones
        // `old`. The old ones are not given back, as in `waiter`.
        unsafe {
            for i in 0..places {
                s.keys.add(i).write(0);
            }
            for i in 0..old {
                let k = keys.add(i).read();
                if k > 1 {
                    keep(k, numbers.add(i).read());
                }
            }
        }
    }
}

/// The number of the object at the address `key` in this run: the order
/// in which the run's ordered operations first met it, so it is asked for
/// as an operation is written or taken, never before. An address names an
/// object only until [`forget`]. `BUSY` held.
fn number(key: usize) -> u64 {
    if let Some(i) = found(key) {
        // SAFETY: a place of the table.
        unsafe { state().numbers.add(i).read() }
    } else {
        make_room();
        let n = state().objects;
        state().objects += 1;
        keep(key, n);
        let (word, bit) = numbered(key);
        word.fetch_or(bit, Ordering::Relaxed);
        n
    }
}

/// The object at `obj` dies: its address may name another one from now.
pub(crate) fn forget(obj: *mut u8) {
    let key = obj as usize;
    let (word, bit) = numbered(key);
    if word.load(Ordering::Relaxed) & bit == 0 {
        return;
    }
    lock();
    if let Some(i) = found(key) {
        // SAFETY: a place of the table.
        unsafe { state().keys.add(i).write(1) };
        state().held -= 1;
    }
    unlock();
}

/// The object at `from`, a list that grew, is at `to` from now.
pub(crate) fn moved(from: *mut u8, to: *mut u8) {
    let key = from as usize;
    let (word, bit) = numbered(key);
    if from == to || word.load(Ordering::Relaxed) & bit == 0 {
        return;
    }
    lock();
    if let Some(i) = found(key) {
        // SAFETY: a place of the table.
        let n = unsafe {
            state().keys.add(i).write(1);
            state().numbers.add(i).read()
        };
        state().held -= 1;
        make_room();
        keep(to as usize, n);
        let (word, bit) = numbered(to as usize);
        word.fetch_or(bit, Ordering::Relaxed);
    }
    unlock();
}

/// Replaying: whether the running fiber begins to compute the `lazy let`
/// whose cell is at `cell` now, as the recording's next operation says. When
/// that operation is another fiber's, this fiber waits first, until its
/// turn may have come or a `lazy let` changed ([`wake_all`]), and the
/// answer is no: the caller looks at the cell again, as it does when the
/// cell, whose state is `state`, changed since. Called with no lock held,
/// for a cell nobody computed when the caller looked.
pub(crate) fn once_turn(cell: *mut u8, state: &AtomicU64) -> bool {
    fiber::turn_lock();
    // The state changes only under this lock.
    if state.load(Ordering::Acquire) != 0 {
        fiber::turn_unlock();
        return false;
    }
    lock();
    if MODE.load(Ordering::Relaxed) != REPLAYING {
        unlock();
        fiber::turn_unlock();
        return true;
    }
    let op = match upcoming() {
        None => stopped(CUT),
        Some(op) if op.kind == LIMIT => stopped(FULL),
        Some(op) => op,
    };
    if op.fiber != fiber::number() || op.kind == DEADLOCK {
        wait_turn(&op);
        return false;
    }
    if op.kind != ONCE_BEGIN {
        diverged(kind_name(op.kind), b"read a `lazy let` that no fiber has computed");
    }
    if op.object != number(cell as usize) {
        diverged(kind_name(op.kind), b"began another `lazy let`");
    }
    consume(&op);
    fiber::turn_unlock();
    true
}

/// Replaying: whether the running fiber begins to compute the `lazy let` at
/// `cell`, whose value may hold tasks, or reads it, as the recording says;
/// it waits for its turn first. `None` when the replay is over.
pub(crate) fn once_look(cell: *mut u8) -> Option<bool> {
    loop {
        fiber::turn_lock();
        lock();
        if MODE.load(Ordering::Relaxed) != REPLAYING {
            unlock();
            fiber::turn_unlock();
            return None;
        }
        let op = match upcoming() {
            None => stopped(CUT),
            Some(op) if op.kind == LIMIT => stopped(FULL),
            Some(op) => op,
        };
        if op.fiber != fiber::number() || op.kind == DEADLOCK {
            wait_turn(&op);
            continue;
        }
        if op.kind != ONCE_BEGIN && op.kind != ONCE_READ {
            diverged(kind_name(op.kind), b"read a `lazy let` that holds tasks");
        }
        if op.object != number(cell as usize) {
            diverged(kind_name(op.kind), b"read another `lazy let`");
        }
        consume(&op);
        fiber::turn_unlock();
        return Some(op.kind == ONCE_BEGIN);
    }
}

/// Replaying: the running fiber waits for a `lazy let` that another fiber
/// computes, until [`wake_all`] or its turn, unless it is computed by now, as
/// `state` says. Called with no lock held.
pub(crate) fn once_wait(state: &AtomicU64) {
    fiber::turn_lock();
    if state.load(Ordering::Acquire) != 1 {
        fiber::turn_unlock();
        return;
    }
    lock();
    if MODE.load(Ordering::Relaxed) != REPLAYING {
        unlock();
        fiber::turn_unlock();
        return;
    }
    match upcoming() {
        None => stopped(CUT),
        Some(op) if op.kind == LIMIT => stopped(FULL),
        Some(op) if op.fiber == fiber::number() && op.kind != DEADLOCK => {
            diverged(kind_name(op.kind), b"waits for a `lazy let` another fiber computes")
        }
        Some(op) => wait_turn(&op),
    }
}

/// Replaying: every fiber that waits for its turn looks again, since a
/// `lazy let` some of them wait for was computed.
pub(crate) fn wake_all() {
    fiber::turn_lock();
    lock();
    let s = state();
    for n in 0..s.waiters_room {
        // SAFETY: a place of the table.
        let f = unsafe { core::mem::replace(&mut *s.waiters.add(n), core::ptr::null_mut()) };
        if !f.is_null() {
            s.waiting -= 1;
            fiber::turn_wake(f);
        }
    }
    unlock();
    fiber::turn_unlock();
}

/// The running fiber prints the line `text` to `stream`, as [`result`]
/// says; whether it is to be written, which it is unless the run is over.
pub(crate) fn line(stream: u64, text: &[u8], want: u64) -> bool {
    let digest = digest_of(|d| d.text(text));
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            let recorded = MODE.load(Ordering::Relaxed) == RECORDING;
            if recorded {
                ordered(OUTPUT, stream, digest);
            }
            let written = recorded || !over();
            unlock();
            written
        }
        REPLAYING => {
            result(OUTPUT, stream, digest, want);
            true
        }
        _ => !over(),
    }
}

// ------------------------------------------------------------- inputs

/// A reading of a clock: `real` when recording, the recorded one when
/// replaying.
pub(crate) fn clock(which: u8, real: i64) -> i64 {
    number_input(CLOCK, digest_of(|d| d.number(u64::from(which))), real)
}

/// An input that is one number: `real` when recording, the recorded one
/// when replaying.
fn number_input(kind: u8, digest: u64, real: i64) -> i64 {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                operation(kind, digest, &real.to_le_bytes(), b"");
            }
            unlock();
            real
        }
        REPLAYING => {
            let bytes = replayed(kind, digest);
            bytes.try_into().map_or(real, i64::from_le_bytes)
        }
        _ => real,
    }
}

/// The number of carriers the program is told.
pub(crate) fn carriers(real: i64) -> i64 {
    number_input(CARRIERS, digest_of(|_| {}), real)
}

/// The digest of a foreign call: its slots, those that hold a value.
pub(crate) fn foreign_digest<'a>(shape: i64, args: &mut dyn Iterator<Item = &'a [u8]>) -> u64 {
    digest_of(|d| {
        d.number(shape as u64);
        for a in args {
            d.text(a);
        }
    })
}

/// Replaying: the recorded result of the foreign call, which is not made.
pub(crate) fn foreign_replayed(digest: u64) -> Option<&'static [u8]> {
    if !replaying() {
        return None;
    }
    let bytes = replayed(FOREIGN, digest);
    replaying().then_some(bytes)
}

/// Recording: the result of the foreign call just made.
pub(crate) fn foreign_recorded(digest: u64, result: &[u8]) {
    lock();
    if MODE.load(Ordering::Relaxed) == RECORDING {
        operation(FOREIGN, digest, result, b"");
    }
    unlock();
}

/// How entering a simulation went, as `dovy_rt_sim_enter` says it.
pub(crate) fn simulation(real: i64) -> i64 {
    number_input(SIMULATION, digest_of(|_| {}), real)
}

fn system_digest(op: i64, a: &[u8], b: &[u8], with_arguments: bool) -> u64 {
    digest_of(|d| {
        d.number(op as u64);
        if with_arguments {
            d.text(a);
            d.text(b);
        }
    })
}

/// Before an input of `dovy_rt_fs`: when replaying, its recorded status
/// and result, and the operation is not run. `with_arguments` is false for
/// an operation whose arguments are addresses.
pub(crate) fn system_replayed(
    kind: u8,
    op: i64,
    a: &[u8],
    b: &[u8],
    with_arguments: bool,
) -> Option<(i64, &'static [u8])> {
    if MODE.load(Ordering::Relaxed) != REPLAYING {
        return None;
    }
    let bytes = replayed(kind, system_digest(op, a, b, with_arguments));
    if bytes.len() < 8 {
        // The replay ended meanwhile: the operation runs.
        return None;
    }
    let status = i64::from_le_bytes(bytes[..8].try_into().unwrap_or([0; 8]));
    if kind == SECRET && status == 0 {
        let digest = bytes[8..].try_into().map_or(0, u64::from_le_bytes);
        // The replay stops at this operation, which was counted.
        state().count -= 1;
        let value = secret(a, digest);
        state().count += 1;
        return Some((status, value));
    }
    Some((status, &bytes[8..]))
}

/// After an input of `dovy_rt_fs` ran: record its status and result.
pub(crate) fn system_recorded(kind: u8, op: i64, a: &[u8], b: &[u8], with_arguments: bool, status: i64, result: &[u8]) {
    if MODE.load(Ordering::Relaxed) != RECORDING {
        return;
    }
    lock();
    if MODE.load(Ordering::Relaxed) == RECORDING {
        let digest = system_digest(op, a, b, with_arguments);
        if kind == SECRET && status == 0 {
            let value = digest_of(|d| d.text(result));
            operation(kind, digest, &status.to_le_bytes(), &value.to_le_bytes());
        } else {
            operation(kind, digest, &status.to_le_bytes(), result);
        }
    }
    unlock();
}

/// The program's arguments when replaying: how many, and one of them.
pub(crate) fn arg_count() -> Option<usize> {
    (MODE.load(Ordering::Relaxed) == REPLAYING).then(|| state().args)
}

pub(crate) fn arg(index: usize) -> Option<&'static [u8]> {
    if MODE.load(Ordering::Relaxed) != REPLAYING {
        return None;
    }
    let (mut at, args) = (state().args_at, state().args);
    let bytes = data();
    let mut found: &[u8] = &[];
    for _ in 0..=index.min(args.saturating_sub(1)) {
        found = text_at(bytes, &mut at).unwrap_or(&[]);
    }
    if index >= args {
        return Some(&[]);
    }
    // One that holds a secret, as `put_secret_arg` writes it.
    let Some((digest, rest)) = found.strip_prefix(b"\0").and_then(|f| f.split_first_chunk()) else {
        return Some(found);
    };
    let Some((shape, option)) = rest.split_first() else { return Some(&[]) };
    let value = secret(option, u64::from_le_bytes(*digest));
    Some(if *shape == b'=' { kept(&[option, b"=", value]) } else { value })
}

// ------------------------------------------------------------- limits

/// The program reaches `what`, which this stage neither records nor
/// replays. Recording: the recording ends here with a mark, and the
/// program goes on. Replaying: the replay stops here.
pub(crate) fn outside(what: &'static [u8]) {
    outside_at(0, what);
}

/// The same, reached from the Dovy code that the frame record at `record`
/// names (0: it is searched for).
pub(crate) fn outside_at(record: usize, what: &'static [u8]) {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                let mut text = Text::new();
                text.push(what);
                place_at(&mut text, record);
                let digest = digest_of(|d| d.text(what));
                last(MARK, digest, text.bytes());
            }
            unlock();
        }
        REPLAYING => {
            let digest = digest_of(|d| d.text(what));
            match take(MARK, 0, 0) {
                Some(op) if op.digest == digest => {
                    state().count -= 1;
                    stopped_at(record, what)
                }
                Some(op) => {
                    state().count -= 1;
                    let mut asked = Text::new();
                    asked.push(b"reached ");
                    asked.push(what);
                    diverged(kind_name(op.kind), asked.bytes())
                }
                None => {}
            }
        }
        _ => {}
    }
}

/// The program ends with `status`: the recording's last operation, or the
/// replay's last check. In a replay the fiber that ends the program first
/// waits for the operations the recording holds before its end, which
/// other fibers make; not when `now` says the program cannot wait (it
/// failed in a way that leaves no fiber to run).
pub(crate) fn ended(status: i32, now: bool) {
    match MODE.load(Ordering::Relaxed) {
        RECORDING => {
            lock();
            if MODE.load(Ordering::Relaxed) == RECORDING {
                OVER.store(true, Ordering::Relaxed);
                last(ENDED, 0, &i64::from(status).to_le_bytes());
            }
            unlock();
            // A line the recording holds is written before the process ends.
            crate::printed();
        }
        REPLAYING => loop {
            let waits = !now && fiber::can_wait();
            if waits {
                fiber::turn_lock();
            }
            lock();
            let over = || {
                OVER.store(true, Ordering::Relaxed);
                MODE.store(OFF, Ordering::Relaxed);
                unlock();
                if waits {
                    fiber::turn_unlock();
                }
            };
            if MODE.load(Ordering::Relaxed) != REPLAYING {
                return over();
            }
            match if waits { upcoming() } else { peek() } {
                // The recording stopped being exact before the program's end.
                None | Some(Operation { kind: LIMIT, .. }) => return over(),
                // The end is written by whatever ends the program, which
                // is no fiber's own step when the program fails.
                Some(op) if waits && op.fiber != fiber::number() && op.kind != ENDED => wait_turn(&op),
                Some(op) if op.kind == ENDED && op.payload == i64::from(status).to_le_bytes() => return over(),
                Some(op) if op.kind == ENDED => diverged(b"the end of the program with another status", b"ended"),
                Some(op) => diverged(kind_name(op.kind), b"ended"),
            }
        },
        _ => {}
    }
}
