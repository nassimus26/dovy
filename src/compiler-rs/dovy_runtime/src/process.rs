// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Running other programs, for the standard library's `os` package
//! (chapter 17): `os.run` starts a program with its arguments, working
//! directory and environment, writes its standard input, collects its
//! standard output and error, and waits for it, killing it past a
//! deadline. The call blocks, so it runs on the scheduler's I/O threads
//! while the calling fiber is parked, as file operations do (`fs`).
//!
//! The package calls `dovy_rt_fs` with [`RUN`]: `a` holds the request as
//! fields, each `LENGTH:BYTES`, in this order: the deadline in
//! milliseconds (`-1` for none), `1` to start from an empty environment
//! plus `2` to start the program in a group of its own,
//! `1` to let the program write to this process's standard output and
//! error instead of collecting them, the working directory (empty to keep the caller's), the program, the
//! count of arguments and the arguments, the count of environment changes
//! and the changes (`NAME=VALUE` sets a variable, `NAME` removes it). `b`
//! is the standard input. The result is `STATUS TIMED_OUT OUT_LEN
//! ERR_LEN`, a line break, then the output and the error output, each
//! made valid UTF-8 (a byte that is not is replaced by U+FFFD). `STATUS`
//! is the exit status, or minus the signal that ended the program.

use crate::fs::Job;
use crate::sys;

/// The operation, as the package numbers it.
pub const RUN: i64 = 28;

/// `os.start`: the same request with no deadline, the streams field
/// `100 + in + 4 * out + 16 * err` (0 a pipe, 1 this process's own, 2 a
/// file, 3 nothing) and the three files' paths at the end. The program
/// keeps running: the answer is `ID PID IN OUT ERR`, the id naming it in
/// the operations below and each of the last three 1 when that stream is
/// a pipe.
pub const START: i64 = 34;
/// `a` is `ID WHICH`, `b` the most to read: what has arrived on the
/// program's standard output (1) or error (2), nothing at its end. Text,
/// made valid UTF-8 and never cut inside a character, unless binary.
pub const CHILD_READ: i64 = 35;
/// `a` is `ID`: all of `b` written to the program's standard input.
pub const CHILD_WRITE: i64 = 36;
/// `a` is `ID WHICH`: this side's end of the pipe closed. With 3 the
/// program is given up instead, its pipes closed and its id free: it is
/// killed if it still runs, or with 4 left to run on.
pub const CHILD_CLOSE: i64 = 37;
/// `a` is `ID`, `b` a number of milliseconds or -1: the exit status once
/// the program has ended (minus the signal that ended it), nothing when
/// the time passes first.
pub const CHILD_WAIT: i64 = 38;
/// `a` is `ID`, `b` a signal's number, 0 to kill.
pub const CHILD_SIGNAL: i64 = 39;

/// Whether `op` is this module's.
pub fn owns(op: i64) -> bool {
    op == RUN || (START..=CHILD_SIGNAL).contains(&op)
}

/// The kinds of `IoErrorKind` in the package, counted from 1.
const NOT_FOUND: i64 = 1;
const PERMISSION_DENIED: i64 = 2;
const INVALID_DATA: i64 = 7;
#[cfg(windows)]
const UNSUPPORTED: i64 = 8;
const OTHER: i64 = 9;
const CLOSED: i64 = 10;
const BROKEN_PIPE: i64 = 13;

/// How long the output of a program killed at its deadline is still read,
/// in case a program it started keeps the pipes open.
const GRACE_NS: u64 = 2_000_000_000;

/// A request, read from the job's `a`.
struct Request<'a> {
    deadline_ms: i64,
    clear_env: bool,
    /// The program starts a group of its own, ended as a whole: the
    /// programs it starts are in it.
    group: bool,
    /// Where the program's standard input comes from.
    input: To<'a>,
    /// Where the program's standard output and error go.
    out: To<'a>,
    err: To<'a>,
    dir: &'a [u8],
    program: &'a [u8],
    args: List<'a>,
    env: List<'a>,
}

/// What one of the program's three streams is: a pipe to this process
/// (which `os.run` feeds or collects), this process's own stream, a file
/// (read as the input, made or emptied as an output), or nothing.
#[derive(Clone, Copy, PartialEq)]
enum To<'a> {
    Collect,
    Inherit,
    File(&'a [u8]),
    Null,
}

/// A counted list of fields, read again each time it is walked.
#[derive(Clone, Copy)]
struct List<'a> {
    bytes: &'a [u8],
    count: usize,
}

impl<'a> List<'a> {
    fn iter(self) -> impl Iterator<Item = &'a [u8]> {
        let mut f = Fields { bytes: self.bytes, at: 0 };
        (0..self.count).map_while(move |_| f.next())
    }
}

/// The name of an environment entry, up to its `=`.
fn name_of(e: &[u8]) -> &[u8] {
    &e[..e.iter().position(|b| *b == b'=').unwrap_or(e.len())]
}

/// The fields of `bytes`, each `LENGTH:BYTES`.
struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    fn next(&mut self) -> Option<&'a [u8]> {
        let mut len = 0usize;
        loop {
            let c = *self.bytes.get(self.at)?;
            self.at += 1;
            if c == b':' {
                break;
            }
            if !c.is_ascii_digit() {
                return None;
            }
            len = len.checked_mul(10)?.checked_add(usize::from(c - b'0'))?;
        }
        let end = self.at.checked_add(len)?;
        let field = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(field)
    }

    fn number(&mut self) -> Option<i64> {
        let f = self.next()?;
        let (neg, digits) = match f.split_first() {
            Some((b'-', rest)) => (true, rest),
            _ => (false, f),
        };
        if digits.is_empty() {
            return None;
        }
        let mut v: i64 = 0;
        for &c in digits {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v.checked_mul(10)?.checked_add(i64::from(c - b'0'))?;
        }
        Some(if neg { -v } else { v })
    }

    /// A count, then that many fields.
    fn list(&mut self) -> Option<List<'a>> {
        let count = usize::try_from(self.number()?).ok()?;
        let start = self.at;
        for _ in 0..count {
            self.next()?;
        }
        Some(List { bytes: &self.bytes[start..self.at], count })
    }
}

fn parse(bytes: &[u8]) -> Option<Request<'_>> {
    let mut f = Fields { bytes, at: 0 };
    let deadline_ms = f.number()?;
    // 1: an empty environment; 2: a group of its own.
    let flags = f.number()?;
    if !(0..=3).contains(&flags) {
        return None;
    }
    let (clear_env, group) = (flags & 1 != 0, flags & 2 != 0);
    // 0: both collected; 1: both inherited; otherwise 10 + out + 3 * err
    // with 0 collected, 1 inherited and 2 a file, whose paths end the
    // request.
    let streams = f.number()?;
    let dir = f.next()?;
    let program = f.next()?;
    let args = f.list()?;
    let env = f.list()?;
    let mut input = To::Collect;
    let (mut out, mut err) = match streams {
        0 => (To::Collect, To::Collect),
        1 => (To::Inherit, To::Inherit),
        10..=18 => {
            let mode = |m: i64| if m == 0 { To::Collect } else { To::Inherit };
            (mode((streams - 10) % 3), mode((streams - 10) / 3))
        }
        100..=163 => {
            // `os.start`: each stream by itself, the three paths last.
            let paths = [f.next()?, f.next()?, f.next()?];
            let mut modes = [To::Collect; 3];
            for (k, m) in modes.iter_mut().enumerate() {
                *m = match ((streams - 100) >> (2 * k)) & 3 {
                    0 => To::Collect,
                    1 => To::Inherit,
                    2 if !paths[k].is_empty() && !paths[k].contains(&0) => To::File(paths[k]),
                    2 => return None,
                    _ => To::Null,
                };
            }
            input = modes[0];
            (modes[1], modes[2])
        }
        _ => return None,
    };
    if (10..100).contains(&streams) {
        let (o, e) = (f.next()?, f.next()?);
        if (streams - 10) % 3 == 2 {
            out = To::File(o);
        }
        if (streams - 10) / 3 == 2 {
            err = To::File(e);
        }
        if [out, err].iter().any(|t| matches!(t, To::File(p) if p.is_empty() || p.contains(&0))) {
            return None;
        }
    }
    let r = Request { deadline_ms, clear_env, group, input, out, err, dir, program, args, env };
    let names_ok = env.iter().all(|e| !name_of(e).is_empty() && !e.contains(&0));
    (f.at == bytes.len() && !program.is_empty() && names_ok).then_some(r)
}

/// Collected output: bytes in a growing `sys::alloc` buffer.
struct Buf {
    p: *mut u8,
    len: usize,
    cap: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { p: core::ptr::null_mut(), len: 0, cap: 0 }
    }

    fn push(&mut self, more: &[u8]) {
        if self.len + more.len() > self.cap {
            self.cap = (self.cap * 2).max(self.len + more.len()).max(4096);
            // SAFETY: `p` is null or from `sys::alloc`.
            self.p = unsafe { if self.p.is_null() { sys::alloc(self.cap) } else { sys::realloc(self.p, self.cap) } };
        }
        // SAFETY: the buffer has room for `more` past `len`.
        unsafe { core::ptr::copy_nonoverlapping(more.as_ptr(), self.p.add(self.len), more.len()) };
        self.len += more.len();
    }

    fn bytes(&self) -> &[u8] {
        if self.p.is_null() {
            &[]
        } else {
            // SAFETY: `p` holds `len` bytes.
            unsafe { core::slice::from_raw_parts(self.p, self.len) }
        }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        if !self.p.is_null() {
            // SAFETY: from `sys::alloc`, no longer used.
            unsafe { sys::dealloc(self.p) };
        }
    }
}

/// `bytes` as UTF-8, each invalid sequence replaced by U+FFFD.
fn push_lossy(job: &mut Job, bytes: &[u8]) {
    for chunk in bytes.utf8_chunks() {
        job.push(chunk.valid().as_bytes());
        if !chunk.invalid().is_empty() {
            job.push("\u{FFFD}".as_bytes());
        }
    }
}

fn lossy_len(bytes: &[u8]) -> usize {
    bytes.utf8_chunks().map(|c| c.valid().len() + if c.invalid().is_empty() { 0 } else { 3 }).sum()
}

/// What a finished run gives back.
fn finish(job: &mut Job, status: i64, timed_out: bool, out: &Buf, err: &Buf) {
    if status < 0 {
        job.push(b"-");
    }
    job.push_int(status.abs());
    job.push(if timed_out { b" 1 " } else { b" 0 " });
    job.push_int(lossy_len(out.bytes()) as i64);
    job.push(b" ");
    job.push_int(lossy_len(err.bytes()) as i64);
    job.push(b"\n");
    push_lossy(job, out.bytes());
    push_lossy(job, err.bytes());
}

/// Run the request in `job`.
pub fn run(job: &mut Job) {
    match job.op {
        RUN | START => {
            // SAFETY: `a` is NUL-terminated and stays alive for the job.
            let a = unsafe { core::slice::from_raw_parts(job.a, strlen(job.a)) };
            // SAFETY: `b` holds `b_len` bytes.
            let input = unsafe { core::slice::from_raw_parts(job.b, job.b_len) };
            let Some(request) = parse(a) else {
                job.status = INVALID_DATA * 10000;
                return;
            };
            if job.op == RUN {
                imp::run(job, &request, input);
            } else {
                children::start(job, &request);
            }
        }
        CHILD_READ => children::read(job),
        CHILD_WRITE => children::write(job),
        CHILD_CLOSE => children::close(job),
        CHILD_WAIT => children::wait(job),
        _ => children::signal(job),
    }
}

/// The programs `os.start` started and has not given up: the package
/// holds only an id, so a handle that is closed, or one of a program that
/// was given up, names nothing and never another program's process or
/// descriptor. Fibers on several threads use one program at once (one
/// reads its output while another waits for it, a third kills it), so
/// every operation looks the program up under a lock, counts itself in,
/// and works on the pipe or the process outside the lock.
mod children {
    use super::*;
    use core::sync::atomic::{AtomicBool, Ordering};

    struct Child {
        live: bool,
        /// Counts the programs this slot has held: part of the id.
        generation: u32,
        /// The process: its id on Unix, its handle on Windows.
        process: isize,
        /// Its group, when it has one of its own: 1 on Unix, where the
        /// group has the process's number, the job's handle on Windows; 0
        /// for none.
        group: isize,
        /// Its exit status, once it has ended and was waited for.
        status: Option<i64>,
        /// This side's ends of the pipes of the three streams, -1 for
        /// none.
        ends: [isize; 3],
        /// The reads or writes under way on each end, and whether it is to
        /// be closed when they are done.
        busy: [u32; 3],
        closing: [bool; 3],
        /// The operations under way on the program.
        users: u32,
        /// A thread is in the system's wait for the process.
        waiting: bool,
        /// Given up: the slot is free once no operation uses it.
        released: bool,
    }

    static LOCKED: AtomicBool = AtomicBool::new(false);
    static mut CHILDREN: *mut Child = core::ptr::null_mut();
    static mut CAPACITY: usize = 0;

    /// The lock on the table, held for a few instructions or a system call
    /// that does not wait.
    struct Table;

    impl Table {
        fn take() -> Table {
            while LOCKED.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
                sys::yield_thread();
            }
            Table
        }

        /// The slot at `index`, which this thread has counted itself into
        /// or found under this lock.
        fn slot(&mut self, index: usize) -> &mut Child {
            // SAFETY: `index` is below the capacity, and the table is
            // read and written only under the lock.
            unsafe { &mut *CHILDREN.add(index) }
        }

        /// The program `id` names, unless it was given up.
        fn find(&mut self, id: i64) -> Option<(usize, &mut Child)> {
            let index = (id & 0xffff) as usize;
            // SAFETY: read under the lock.
            if id <= 0 || index >= unsafe { CAPACITY } {
                return None;
            }
            let c = self.slot(index);
            (c.live && !c.released && i64::from(c.generation) == id >> 16).then_some((index, c))
        }

        /// A free slot, the table grown when it has none.
        fn free_slot(&mut self) -> Option<usize> {
            // SAFETY: the table is read and replaced under the lock.
            unsafe {
                for i in 0..CAPACITY {
                    if !(*CHILDREN.add(i)).live {
                        return Some(i);
                    }
                }
                if CAPACITY >= 1 << 16 {
                    return None;
                }
                let grown = (CAPACITY * 2).max(16);
                let size = grown * core::mem::size_of::<Child>();
                let p = if CHILDREN.is_null() { sys::alloc(size) } else { sys::realloc(CHILDREN.cast(), size) };
                let p = p.cast::<Child>();
                for i in CAPACITY..grown {
                    p.add(i).write(Child {
                        live: false,
                        generation: 0,
                        process: 0,
                        group: 0,
                        status: None,
                        ends: [-1; 3],
                        busy: [0; 3],
                        closing: [false; 3],
                        users: 0,
                        waiting: false,
                        released: false,
                    });
                }
                CHILDREN = p;
                let first = CAPACITY;
                CAPACITY = grown;
                Some(first)
            }
        }

        /// One operation less on the program at `index`: an end that was
        /// to be closed is, and a program given up frees its slot.
        fn done(&mut self, index: usize, end: Option<usize>) {
            let c = self.slot(index);
            if let Some(k) = end {
                c.busy[k] -= 1;
                if c.busy[k] == 0 && c.closing[k] {
                    imp::close_end(c.ends[k]);
                    c.ends[k] = -1;
                    c.closing[k] = false;
                }
            }
            c.users -= 1;
            if c.released && c.users == 0 {
                for k in 0..3 {
                    if c.ends[k] >= 0 {
                        imp::close_end(c.ends[k]);
                        c.ends[k] = -1;
                    }
                }
                imp::forget(c.process, c.group, c.status.is_some());
                c.live = false;
            }
        }
    }

    impl Drop for Table {
        fn drop(&mut self) {
            LOCKED.store(false, Ordering::Release);
        }
    }

    /// The numbers of a text, separated by spaces: `count` of them.
    fn numbers<const N: usize>(p: *const u8, len: usize) -> Option<[i64; N]> {
        // SAFETY: the job's text holds `len` bytes.
        let text = unsafe { core::slice::from_raw_parts(p, len) };
        let mut out = [0i64; N];
        let mut parts = text.split(|b| *b == b' ');
        for slot in &mut out {
            let part = parts.next()?;
            let (negative, digits) = match part.split_first() {
                Some((b'-', rest)) => (true, rest),
                _ => (false, part),
            };
            if digits.is_empty() || digits.len() > 18 || !digits.iter().all(u8::is_ascii_digit) {
                return None;
            }
            let v = digits.iter().fold(0i64, |v, d| v * 10 + i64::from(d - b'0'));
            *slot = if negative { -v } else { v };
        }
        parts.next().is_none().then_some(out)
    }

    fn a_numbers<const N: usize>(job: &Job) -> Option<[i64; N]> {
        numbers(job.a, strlen(job.a))
    }

    pub fn start(job: &mut Job, request: &Request<'_>) {
        imp::reap_orphans();
        let Some((process, pid, ends, group)) = imp::start(job, request) else { return };
        let mut table = Table::take();
        let Some(index) = table.free_slot() else {
            drop(table);
            for e in ends {
                if e >= 0 {
                    imp::close_end(e);
                }
            }
            imp::forget(process, group, false);
            job.status = OTHER * 10000;
            return;
        };
        let c = table.slot(index);
        c.generation = if c.generation >= 0x7fff_ffff { 1 } else { c.generation + 1 };
        c.live = true;
        c.process = process;
        c.group = group;
        c.status = None;
        c.ends = ends;
        c.busy = [0; 3];
        c.closing = [false; 3];
        c.users = 0;
        c.waiting = false;
        c.released = false;
        let id = i64::from(c.generation) << 16 | index as i64;
        drop(table);
        job.push_int(id);
        job.push(b" ");
        job.push_int(pid);
        for e in ends {
            job.push(if e >= 0 { b" 1" } else { b" 0" });
        }
    }

    /// The end `which` of the program in `a`, counted as in use.
    fn enter(job: &mut Job, id: i64, which: usize) -> Option<(usize, isize)> {
        let mut table = Table::take();
        let found = table.find(id).and_then(|(index, c)| {
            (c.ends[which] >= 0 && !c.closing[which]).then(|| {
                c.busy[which] += 1;
                c.users += 1;
                (index, c.ends[which])
            })
        });
        if found.is_none() {
            job.status = CLOSED * 10000;
        }
        found
    }

    pub fn read(job: &mut Job) {
        let Some([id, which]) = a_numbers::<2>(job) else {
            job.status = INVALID_DATA * 10000;
            return;
        };
        let max = numbers::<1>(job.b, job.b_len).map_or(0, |[m]| m);
        if !(1..=2).contains(&which) || max <= 0 {
            job.status = INVALID_DATA * 10000;
            return;
        }
        let Some((index, end)) = enter(job, id, which as usize) else { return };
        let mut buf = [0u8; 64 * 1024];
        let want = (max as usize).min(buf.len() - 3);
        let mut got = 0;
        match imp::read_end(end, &mut buf[..want]) {
            Ok(n) => got = n,
            Err(status) => job.status = status,
        }
        if !job.binary && got > 0 {
            // A character cut at the end is read to its end, which is at
            // most three bytes, whatever they look like the start of.
            let most = got + 3;
            loop {
                let more = cut_tail(&buf[..got]).min(most - got);
                if more == 0 {
                    break;
                }
                match imp::read_end(end, &mut buf[got..got + more]) {
                    Ok(n) if n > 0 => got += n,
                    _ => break,
                }
            }
        }
        Table::take().done(index, Some(which as usize));
        if job.binary {
            job.push(&buf[..got]);
        } else {
            push_lossy(job, &buf[..got]);
        }
    }

    /// The bytes still missing from the UTF-8 sequence `bytes` ends in.
    fn cut_tail(bytes: &[u8]) -> usize {
        for back in 1..=bytes.len().min(3) {
            let b = bytes[bytes.len() - back];
            if b & 0xc0 == 0x80 {
                continue;
            }
            let length = match b {
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => 1,
            };
            return length.max(back) - back;
        }
        0
    }

    pub fn write(job: &mut Job) {
        let Some([id]) = a_numbers::<1>(job) else {
            job.status = INVALID_DATA * 10000;
            return;
        };
        let Some((index, end)) = enter(job, id, 0) else { return };
        // SAFETY: `b` holds `b_len` bytes.
        let bytes = unsafe { core::slice::from_raw_parts(job.b, job.b_len) };
        if let Err(status) = imp::write_end(end, bytes) {
            job.status = status;
        }
        Table::take().done(index, Some(0));
    }

    pub fn close(job: &mut Job) {
        let Some([id, which]) = a_numbers::<2>(job) else {
            job.status = INVALID_DATA * 10000;
            return;
        };
        if !(0..=4).contains(&which) {
            job.status = INVALID_DATA * 10000;
            return;
        }
        if which > 2 {
            release(id, which == 4);
            return;
        }
        let k = which as usize;
        let mut table = Table::take();
        // Closing twice, or after the program was given up, is no error.
        if let Some((_, c)) = table.find(id)
            && c.ends[k] >= 0
        {
            if c.busy[k] > 0 {
                c.closing[k] = true;
            } else {
                imp::close_end(c.ends[k]);
                c.ends[k] = -1;
            }
        }
    }

    /// The exit status of the program at `index`, waited for until
    /// `deadline`; the caller has counted itself in.
    fn wait_for(index: usize, deadline: Option<u64>) -> Option<i64> {
        let mut pause = 200_000u64;
        loop {
            let mut table = Table::take();
            let c = table.slot(index);
            if c.status.is_some() {
                return c.status;
            }
            let process = c.process;
            if !c.waiting {
                if let Some(status) = imp::exited(process) {
                    c.status = Some(status);
                    return c.status;
                }
                if deadline.is_none() && imp::WAITS {
                    // The system's own wait, which returns the instant
                    // the program ends; the others look at `status`.
                    c.waiting = true;
                    drop(table);
                    let status = imp::wait(process);
                    let mut table = Table::take();
                    let c = table.slot(index);
                    c.waiting = false;
                    c.status = Some(status);
                    return c.status;
                }
            }
            drop(table);
            let now = sys::now();
            if deadline.is_some_and(|d| now >= d) {
                return None;
            }
            let left = deadline.map_or(u64::MAX, |d| d - now);
            imp::pause(process, pause.min(left));
            pause = (pause * 2).min(imp::LONGEST_PAUSE);
        }
    }

    pub fn wait(job: &mut Job) {
        let (Some([id]), Some([ms])) = (a_numbers::<1>(job), numbers::<1>(job.b, job.b_len)) else {
            job.status = INVALID_DATA * 10000;
            return;
        };
        let mut table = Table::take();
        let Some((index, c)) = table.find(id) else {
            job.status = CLOSED * 10000;
            return;
        };
        c.users += 1;
        drop(table);
        let deadline = (ms >= 0).then(|| sys::now() + (ms as u64).saturating_mul(1_000_000));
        let status = wait_for(index, deadline);
        Table::take().done(index, None);
        if let Some(status) = status {
            if status < 0 {
                job.push(b"-");
            }
            job.push_int(status.abs());
        }
    }

    pub fn signal(job: &mut Job) {
        let (Some([id]), Some([number])) = (a_numbers::<1>(job), numbers::<1>(job.b, job.b_len)) else {
            job.status = INVALID_DATA * 10000;
            return;
        };
        let mut table = Table::take();
        let Some((_, c)) = table.find(id) else {
            job.status = CLOSED * 10000;
            return;
        };
        // A program that has ended and was waited for has no process any
        // more: its number may be another program's by now. Its group
        // lives as long as a program in it.
        if (c.status.is_none() || c.group != 0)
            && let Err(status) = imp::signal(c.process, c.group, number)
        {
            job.status = status;
        }
    }

    /// Give the program up, killed unless `detach`.
    fn release(id: i64, detach: bool) {
        let mut table = Table::take();
        // Given up twice is no error.
        let Some((index, c)) = table.find(id) else { return };
        c.released = true;
        c.users += 1;
        for k in 0..3 {
            if c.ends[k] >= 0 {
                if c.busy[k] > 0 {
                    c.closing[k] = true;
                } else {
                    imp::close_end(c.ends[k]);
                    c.ends[k] = -1;
                }
            }
        }
        let kill = !detach && c.status.is_none();
        if !detach && (kill || c.group != 0) {
            let _ = imp::signal(c.process, c.group, 0);
        }
        drop(table);
        if kill {
            // Killed: it ends at once, and is not left as a dead process
            // the system keeps for its parent.
            wait_for(index, None);
        }
        Table::take().done(index, None);
    }
}

/// The length of the NUL-terminated text at `p`.
fn strlen(p: *const u8) -> usize {
    let mut n = 0;
    // SAFETY: `p` is NUL-terminated.
    unsafe {
        while p.add(n).read() != 0 {
            n += 1;
        }
    }
    n
}

/// A NUL-terminated copy, from `sys::alloc`.
#[cfg(unix)]
fn c_string(bytes: &[u8]) -> *mut u8 {
    let p = sys::alloc(bytes.len() + 1);
    // SAFETY: `p` has room for the bytes and the NUL.
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        p.add(bytes.len()).write(0);
    }
    p
}

/// The milliseconds left before `deadline` (nanoseconds on `sys::now`),
/// for a wait: -1 for none, at least 0.
fn left_ms(deadline: Option<u64>) -> i64 {
    match deadline {
        None => -1,
        Some(d) => {
            let now = sys::now();
            if now >= d { 0 } else { ((d - now) / 1_000_000 + 1).min(i64::from(i32::MAX) as u64) as i64 }
        }
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use core::ffi::{c_char, c_int, c_short, c_void};

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: c_short,
        revents: c_short,
    }

    unsafe extern "C" {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn pipe(fds: *mut c_int) -> c_int;
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn poll(fds: *mut PollFd, n: u64, timeout: c_int) -> c_int;
        fn kill(pid: c_int, sig: c_int) -> c_int;
        fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
        fn nanosleep(request: *const [i64; 2], left: *mut [i64; 2]) -> c_int;
        fn sigemptyset(set: *mut c_void) -> c_int;
        fn sigaddset(set: *mut c_void, sig: c_int) -> c_int;
        fn pthread_sigmask(how: c_int, set: *const c_void, old: *mut c_void) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn _NSGetEnviron() -> *mut *const *const c_char;
        #[cfg_attr(any(target_os = "macos", target_os = "ios"), link_name = "__error")]
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(target_os = "freebsd", link_name = "__error")]
        #[cfg_attr(target_os = "android", link_name = "__errno")]
        fn errno_location() -> *mut c_int;
    }

    #[cfg(not(target_os = "android"))]
    unsafe extern "C" {
        fn posix_spawnp(
            pid: *mut c_int,
            file: *const c_char,
            actions: *const c_void,
            attr: *const c_void,
            argv: *const *const c_char,
            envp: *const *const c_char,
        ) -> c_int;
        fn posix_spawn_file_actions_init(actions: *mut c_void) -> c_int;
        fn posix_spawn_file_actions_destroy(actions: *mut c_void) -> c_int;
        fn posix_spawn_file_actions_adddup2(actions: *mut c_void, fd: c_int, new: c_int) -> c_int;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        fn posix_spawn_file_actions_addinherit_np(actions: *mut c_void, fd: c_int) -> c_int;
        fn posix_spawn_file_actions_addchdir_np(actions: *mut c_void, path: *const c_char) -> c_int;
        fn posix_spawnattr_init(attr: *mut c_void) -> c_int;
        fn posix_spawnattr_destroy(attr: *mut c_void) -> c_int;
        fn posix_spawnattr_setflags(attr: *mut c_void, flags: c_short) -> c_int;
        fn posix_spawnattr_setpgroup(attr: *mut c_void, group: c_int) -> c_int;
        fn posix_spawnattr_setsigmask(attr: *mut c_void, mask: *const c_void) -> c_int;
        fn posix_spawnattr_setsigdefault(attr: *mut c_void, set: *const c_void) -> c_int;
    }

    /// Android got `posix_spawn` with its version 9, and the action that
    /// changes the folder with its version 14. A library that names a
    /// function the system lacks does not load at all, so they are looked
    /// up when a program is started, which fails with `ENOSYS` without
    /// them.
    #[cfg(target_os = "android")]
    use spawning::*;
    #[cfg(target_os = "android")]
    mod spawning {
        use super::{c_char, c_int, c_short, c_void};

        unsafe extern "C" {
            fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        }

        const ENOSYS: c_int = 38;

        macro_rules! looked_up {
            ($($name:ident($($arg:ident: $ty:ty),*);)*) => {$(
                /// # Safety
                /// As the C function of this name.
                pub unsafe fn $name($($arg: $ty),*) -> c_int {
                    // SAFETY: a NUL-terminated name, looked up in every
                    // library (`RTLD_DEFAULT`, null on 64-bit Android).
                    let at = unsafe { dlsym(core::ptr::null_mut(), concat!(stringify!($name), "\0").as_ptr().cast()) };
                    if at.is_null() {
                        return ENOSYS;
                    }
                    // SAFETY: the C library's function, of this type.
                    unsafe {
                        let call: unsafe extern "C" fn($($ty),*) -> c_int = core::mem::transmute(at);
                        call($($arg),*)
                    }
                }
            )*};
        }

        looked_up! {
            posix_spawnp(
                pid: *mut c_int,
                file: *const c_char,
                actions: *const c_void,
                attr: *const c_void,
                argv: *const *const c_char,
                envp: *const *const c_char
            );
            posix_spawn_file_actions_init(actions: *mut c_void);
            posix_spawn_file_actions_destroy(actions: *mut c_void);
            posix_spawn_file_actions_adddup2(actions: *mut c_void, fd: c_int, new: c_int);
            posix_spawn_file_actions_addchdir_np(actions: *mut c_void, path: *const c_char);
            posix_spawnattr_init(attr: *mut c_void);
            posix_spawnattr_destroy(attr: *mut c_void);
            posix_spawnattr_setflags(attr: *mut c_void, flags: c_short);
            posix_spawnattr_setpgroup(attr: *mut c_void, group: c_int);
            posix_spawnattr_setsigmask(attr: *mut c_void, mask: *const c_void);
            posix_spawnattr_setsigdefault(attr: *mut c_void, set: *const c_void);
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    unsafe extern "C" {
        static environ: *const *const c_char;
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    mod c {
        pub const O_NONBLOCK: i32 = 0o4000;
        pub const O_CLOEXEC: i32 = 0o2000000;
        // O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC
        pub const CREATE: i32 = 1 | 0o100 | 0o1000 | 0o2000000;
        pub const EAGAIN: i32 = 11;
        pub const SIG_BLOCK: i32 = 0;
        pub const SPAWN_FLAGS: i16 = 0x04 | 0x08;
    }
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    mod c {
        pub const O_NONBLOCK: i32 = 4;
        #[cfg(target_os = "freebsd")]
        pub const O_CLOEXEC: i32 = 0x100000;
        // O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC
        #[cfg(target_os = "freebsd")]
        pub const CREATE: i32 = 1 | 0x200 | 0x400 | 0x100000;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        pub const CREATE: i32 = 1 | 0x200 | 0x400 | 0x1000000;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        pub const O_CLOEXEC: i32 = 0x1000000;
        pub const EAGAIN: i32 = 35;
        pub const SIG_BLOCK: i32 = 1;
        // POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK, and on Apple
        // systems POSIX_SPAWN_CLOEXEC_DEFAULT: the child gets only its
        // three standard descriptors.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        pub const SPAWN_FLAGS: i16 = 0x04 | 0x08 | 0x4000;
        #[cfg(target_os = "freebsd")]
        pub const SPAWN_FLAGS: i16 = 0x10 | 0x20;
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const F_SETFD: c_int = 2;
    const F_GETFL: c_int = 3;
    const F_SETFL: c_int = 4;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const FD_CLOEXEC: c_int = 1;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const F_SETNOSIGPIPE: c_int = 73;
    const EINTR: i32 = 4;
    const ESRCH: i32 = 3;
    const EPIPE: i32 = 32;
    const O_RDWR: c_int = 2;
    const WNOHANG: c_int = 1;
    const SIGKILL: c_int = 9;
    const SIGPIPE: c_int = 13;
    const POLLIN: c_short = 1;
    const POLLOUT: c_short = 4;

    fn errno() -> i32 {
        // SAFETY: errno is thread-local and always readable.
        unsafe { *errno_location() }
    }

    fn failed(e: i32) -> i64 {
        let kind = match e {
            2 | 20 => NOT_FOUND,
            1 | 13 => PERMISSION_DENIED,
            _ => OTHER,
        };
        kind * 10000 + i64::from(e)
    }

    /// The process's environment.
    fn environment() -> *const *const c_char {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        // SAFETY: always valid in a program.
        unsafe {
            *_NSGetEnviron()
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        // SAFETY: the C library's environment.
        unsafe {
            environ
        }
    }

    /// A pipe whose two ends are closed in programs this one starts. On
    /// Linux and FreeBSD both ends are made so atomically (`pipe2`), so a
    /// program another thread starts meanwhile cannot inherit them; Apple
    /// systems have no `pipe2`, and there each program is started with
    /// `POSIX_SPAWN_CLOEXEC_DEFAULT`, which closes every descriptor it is
    /// not given.
    fn pipe_pair() -> Option<[c_int; 2]> {
        let mut fds = [-1 as c_int; 2];
        // SAFETY: `fds` has room for two descriptors.
        unsafe {
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            if pipe2(fds.as_mut_ptr(), c::O_CLOEXEC) != 0 {
                return None;
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                if pipe(fds.as_mut_ptr()) != 0 {
                    return None;
                }
                for fd in fds {
                    fcntl(fd, F_SETFD, FD_CLOEXEC);
                }
            }
        }
        Some(fds)
    }

    fn close_all(fds: &[c_int]) {
        for &fd in fds {
            if fd >= 0 {
                // SAFETY: an open descriptor of this call's.
                unsafe { close(fd) };
            }
        }
    }

    fn nonblocking(fd: c_int) {
        // SAFETY: `fd` is open.
        unsafe {
            let fl = fcntl(fd, F_GETFL);
            fcntl(fd, F_SETFL, fl | c::O_NONBLOCK);
        }
    }

    /// The child's environment: the process's, or none, with the changes.
    /// The strings it points to are the process's, or copies that `run`
    /// frees (the entries past `kept`).
    fn child_env(request: &Request<'_>) -> (*mut *const c_char, usize, usize) {
        let mut count = 0usize;
        let env = environment();
        if !request.clear_env && !env.is_null() {
            // SAFETY: the environment is a null-terminated array.
            unsafe {
                while !(*env.add(count)).is_null() {
                    count += 1;
                }
            }
        }
        let size = core::mem::size_of::<*const c_char>();
        let list = sys::alloc((count + request.env.count + 1) * size).cast::<*const c_char>();
        let mut n = 0usize;
        // SAFETY: `list` has room for every entry and the null.
        unsafe {
            for i in 0..count {
                let e = *env.add(i);
                let bytes = core::slice::from_raw_parts(e.cast::<u8>(), strlen(e.cast()));
                let name = name_of(bytes);
                if !request.env.iter().any(|c| name_of(c) == name) {
                    *list.add(n) = e;
                    n += 1;
                }
            }
            let kept = n;
            for (i, c) in request.env.iter().enumerate() {
                // A later change to the same name wins.
                let later = request.env.iter().skip(i + 1).any(|d| name_of(d) == name_of(c));
                if c.contains(&b'=') && !later {
                    *list.add(n) = c_string(c).cast();
                    n += 1;
                }
            }
            *list.add(n) = core::ptr::null();
            (list, kept, n)
        }
    }

    /// `f` called with the program, its arguments and environment and
    /// its directory as C wants them, which are freed after it.
    fn prepared<R>(
        request: &Request<'_>,
        f: impl FnOnce(*mut u8, *mut *const c_char, *mut *const c_char, Option<*mut u8>) -> R,
    ) -> R {
        // The arguments, the program's name first.
        let size = core::mem::size_of::<*const c_char>();
        let argv = sys::alloc((request.args.count + 2) * size).cast::<*const c_char>();
        let program = c_string(request.program);
        // SAFETY: `argv` has room for the program, the arguments and null.
        unsafe {
            *argv = program.cast();
            for (i, a) in request.args.iter().enumerate() {
                *argv.add(i + 1) = c_string(a).cast();
            }
            *argv.add(request.args.count + 1) = core::ptr::null();
        }
        let (envp, kept, n_env) = child_env(request);
        let dir = (!request.dir.is_empty()).then(|| c_string(request.dir));
        let result = f(program, argv, envp, dir);
        // SAFETY: all from `sys::alloc`, no longer used.
        unsafe {
            for i in 0..=request.args.count {
                sys::dealloc((*argv.add(i)).cast_mut().cast());
            }
            for i in kept..n_env {
                sys::dealloc((*envp.add(i)).cast_mut().cast());
            }
            sys::dealloc(argv.cast());
            sys::dealloc(envp.cast());
            if let Some(d) = dir {
                sys::dealloc(d);
            }
        }
        result
    }

    pub fn run(job: &mut Job, request: &Request<'_>, input: &[u8]) {
        prepared(request, |program, argv, envp, dir| spawn_and_wait(job, request, input, program, argv, envp, dir));
    }

    /// A write to a pipe whose reader is gone gives EPIPE on this thread
    /// instead of ending the process. The set holds SIGPIPE alone.
    fn block_sigpipe() -> [u64; 16] {
        let mut set = [0u64; 16];
        // SAFETY: `set` is larger than any system's `sigset_t`.
        unsafe {
            sigemptyset(set.as_mut_ptr().cast());
            sigaddset(set.as_mut_ptr().cast(), SIGPIPE);
            pthread_sigmask(c::SIG_BLOCK, set.as_ptr().cast(), core::ptr::null_mut());
        }
        set
    }

    /// Start the program with its three streams as the request says: its
    /// process, and this side's end of each stream that is a pipe (-1 for
    /// the others). The error is the job's status.
    fn spawn(
        request: &Request<'_>,
        program: *mut u8,
        argv: *mut *const c_char,
        envp: *mut *const c_char,
        dir: Option<*mut u8>,
    ) -> Result<(c_int, [c_int; 3]), i64> {
        // The child starts with no signal blocked (`SETSIGMASK`) and
        // SIGPIPE at its default.
        let set = block_sigpipe();
        let mut theirs = [-1 as c_int; 3];
        let mut ours = [-1 as c_int; 3];
        for (k, to) in [request.input, request.out, request.err].into_iter().enumerate() {
            let opened = |path: &[u8], flags: c_int| {
                let name = c_string(path);
                // SAFETY: `name` is NUL-terminated.
                let fd = unsafe { open(name.cast(), flags, 0o666 as c_int) };
                let err = errno();
                // SAFETY: from `c_string`.
                unsafe { sys::dealloc(name) };
                if fd < 0 { Err(err) } else { Ok(fd) }
            };
            let made = match to {
                To::Inherit => continue,
                To::Collect => match pipe_pair() {
                    Some(p) => {
                        // The program reads its input and writes the others.
                        ours[k] = if k == 0 { p[1] } else { p[0] };
                        Ok(if k == 0 { p[0] } else { p[1] })
                    }
                    None => Err(errno()),
                },
                // A file: read as the input, made or emptied as an output.
                To::File(path) => opened(path, if k == 0 { c::O_CLOEXEC } else { c::CREATE }),
                To::Null => opened(b"/dev/null", O_RDWR | c::O_CLOEXEC),
            };
            match made {
                Ok(fd) => theirs[k] = fd,
                Err(err) => {
                    close_all(&theirs);
                    close_all(&ours);
                    return Err(failed(err));
                }
            }
        }
        let mut actions = [0u64; 32];
        let mut attr = [0u64; 64];
        let mut empty = [0u64; 16];
        let mut pid: c_int = 0;
        // SAFETY: the buffers are larger than the systems' structures; the
        // strings are NUL-terminated and the arrays null-terminated.
        let spawned = unsafe {
            posix_spawn_file_actions_init(actions.as_mut_ptr().cast());
            for (k, fd) in theirs.into_iter().enumerate() {
                if fd >= 0 {
                    posix_spawn_file_actions_adddup2(actions.as_mut_ptr().cast(), fd, k as c_int);
                } else {
                    // Apple systems close what is not named
                    // (`POSIX_SPAWN_CLOEXEC_DEFAULT`).
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    posix_spawn_file_actions_addinherit_np(actions.as_mut_ptr().cast(), k as c_int);
                }
            }
            // Not in the wrong folder where the system cannot change it.
            let moved = match dir {
                Some(d) => posix_spawn_file_actions_addchdir_np(actions.as_mut_ptr().cast(), d.cast()),
                None => 0,
            };
            posix_spawnattr_init(attr.as_mut_ptr().cast());
            // `POSIX_SPAWN_SETPGROUP` with 0: a group of its own, whose
            // number is the process's.
            let flags = if request.group { c::SPAWN_FLAGS | 0x02 } else { c::SPAWN_FLAGS };
            posix_spawnattr_setflags(attr.as_mut_ptr().cast(), flags);
            if request.group {
                posix_spawnattr_setpgroup(attr.as_mut_ptr().cast(), 0);
            }
            sigemptyset(empty.as_mut_ptr().cast());
            posix_spawnattr_setsigmask(attr.as_mut_ptr().cast(), empty.as_ptr().cast());
            posix_spawnattr_setsigdefault(attr.as_mut_ptr().cast(), set.as_ptr().cast());
            let r = if moved != 0 {
                moved
            } else {
                posix_spawnp(&mut pid, program.cast(), actions.as_ptr().cast(), attr.as_ptr().cast(), argv, envp)
            };
            posix_spawn_file_actions_destroy(actions.as_mut_ptr().cast());
            posix_spawnattr_destroy(attr.as_mut_ptr().cast());
            r
        };
        close_all(&theirs);
        if spawned != 0 {
            close_all(&ours);
            return Err(failed(spawned));
        }
        // Apple systems send the SIGPIPE of a write to a pipe whose reader
        // is gone to the whole process, where a thread that has it unblocked
        // takes it and the program ends: the pipe itself is told to give
        // EPIPE alone. A child that stops reading its input is no failure.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if ours[0] >= 0 {
            // SAFETY: our open descriptor.
            unsafe { fcntl(ours[0], F_SETNOSIGPIPE, 1 as c_int) };
        }
        Ok((pid, ours))
    }

    fn spawn_and_wait(
        job: &mut Job,
        request: &Request<'_>,
        input: &[u8],
        program: *mut u8,
        argv: *mut *const c_char,
        envp: *mut *const c_char,
        dir: Option<*mut u8>,
    ) {
        let (pid, [mut stdin, mut stdout, mut stderr]) = match spawn(request, program, argv, envp, dir) {
            Ok(started) => started,
            Err(status) => {
                job.status = status;
                return;
            }
        };
        for fd in [stdin, stdout, stderr] {
            if fd >= 0 {
                nonblocking(fd);
            }
        }
        if input.is_empty() {
            close_all(&[stdin]);
            stdin = -1;
        }
        let deadline = (request.deadline_ms >= 0).then(|| sys::now() + request.deadline_ms as u64 * 1_000_000);
        let (mut out, mut err) = (Buf::new(), Buf::new());
        let mut written = 0usize;
        let mut timed_out = false;
        let mut grace: Option<u64> = None;
        let mut buf = [0u8; 64 * 1024];
        while stdout >= 0 || stderr >= 0 || stdin >= 0 {
            let mut fds: [PollFd; 3] = core::array::from_fn(|_| PollFd { fd: -1, events: 0, revents: 0 });
            fds[0] = PollFd { fd: stdin, events: POLLOUT, revents: 0 };
            fds[1] = PollFd { fd: stdout, events: POLLIN, revents: 0 };
            fds[2] = PollFd { fd: stderr, events: POLLIN, revents: 0 };
            let limit = grace.or(deadline);
            let wait = left_ms(limit);
            // SAFETY: `fds` holds three entries; negative ones are skipped.
            let ready = unsafe { poll(fds.as_mut_ptr(), 3, wait as c_int) };
            if ready < 0 {
                if errno() == EINTR {
                    continue;
                }
                break;
            }
            if ready == 0 && limit.is_some_and(|d| sys::now() >= d) {
                if grace.is_some() {
                    // Something the program started holds the pipes.
                    break;
                }
                // SAFETY: `pid` is our child, not yet waited for.
                unsafe { kill(if request.group { -pid } else { pid }, SIGKILL) };
                timed_out = true;
                close_all(&[stdin]);
                stdin = -1;
                grace = Some(sys::now() + GRACE_NS);
                continue;
            }
            if stdin >= 0 && fds[0].revents != 0 {
                let rest = &input[written..];
                // SAFETY: `rest` is readable for its length.
                let n = unsafe { write(stdin, rest.as_ptr().cast(), rest.len().min(buf.len())) };
                if n > 0 {
                    written += n as usize;
                }
                let gone = n < 0 && errno() != c::EAGAIN && errno() != EINTR;
                if written == input.len() || gone {
                    close_all(&[stdin]);
                    stdin = -1;
                }
            }
            for (k, fd, sink) in [(1usize, &mut stdout, &mut out), (2, &mut stderr, &mut err)] {
                if *fd < 0 || fds[k].revents == 0 {
                    continue;
                }
                // SAFETY: `buf` is writable for its length.
                let n = unsafe { read(*fd, buf.as_mut_ptr().cast(), buf.len()) };
                if n > 0 {
                    sink.push(&buf[..n as usize]);
                } else if n == 0 || (errno() != c::EAGAIN && errno() != EINTR) {
                    close_all(&[*fd]);
                    *fd = -1;
                }
            }
        }
        close_all(&[stdin, stdout, stderr]);
        let mut status: c_int = 0;
        loop {
            // SAFETY: `pid` is our child.
            let r = unsafe { waitpid(pid, &mut status, 0) };
            if r >= 0 || errno() != EINTR {
                break;
            }
        }
        let code = if status & 0x7f == 0 { i64::from((status >> 8) & 0xff) } else { -i64::from(status & 0x7f) };
        finish(job, code, timed_out, &out, &err);
    }

    /// Whether `wait` exists: the system's own wait for one process.
    pub const WAITS: bool = true;
    /// The longest sleep between two looks at a process that is waited
    /// for with a deadline, in nanoseconds.
    pub const LONGEST_PAUSE: u64 = 5_000_000;

    /// `os.start`: the process, its number, and this side's pipe ends.
    pub fn start(job: &mut Job, request: &Request<'_>) -> Option<(isize, i64, [isize; 3], isize)> {
        match prepared(request, |program, argv, envp, dir| spawn(request, program, argv, envp, dir)) {
            Ok((pid, ends)) => {
                Some((pid as isize, i64::from(pid), ends.map(|e| e as isize), isize::from(request.group)))
            }
            Err(status) => {
                job.status = status;
                None
            }
        }
    }

    /// What has arrived on a pipe, up to the buffer's size; 0 at its end.
    pub fn read_end(end: isize, buf: &mut [u8]) -> Result<usize, i64> {
        loop {
            // SAFETY: `buf` is writable for its length.
            let n = unsafe { read(end as c_int, buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                return Ok(n as usize);
            }
            if errno() != EINTR {
                return Err(failed(errno()));
            }
        }
    }

    /// All of `bytes` written to a pipe.
    pub fn write_end(end: isize, mut bytes: &[u8]) -> Result<(), i64> {
        block_sigpipe();
        while !bytes.is_empty() {
            // SAFETY: `bytes` is readable for its length.
            let n = unsafe { write(end as c_int, bytes.as_ptr().cast(), bytes.len()) };
            if n >= 0 {
                bytes = &bytes[n as usize..];
            } else if errno() == EPIPE {
                return Err(BROKEN_PIPE * 10000 + i64::from(EPIPE));
            } else if errno() != EINTR {
                return Err(failed(errno()));
            }
        }
        Ok(())
    }

    pub fn close_end(end: isize) {
        close_all(&[end as c_int]);
    }

    fn exit_code(status: c_int) -> i64 {
        if status & 0x7f == 0 { i64::from((status >> 8) & 0xff) } else { -i64::from(status & 0x7f) }
    }

    /// The status of the process if it has ended, without waiting.
    pub fn exited(process: isize) -> Option<i64> {
        let mut status: c_int = 0;
        loop {
            // SAFETY: our child, not yet waited for.
            let r = unsafe { waitpid(process as c_int, &mut status, WNOHANG) };
            if r == 0 {
                return None;
            }
            if r > 0 {
                return Some(exit_code(status));
            }
            if errno() != EINTR {
                // Not this process's to wait for any more (a program that
                // ignores SIGCHLD has the system do it).
                return Some(0);
            }
        }
    }

    /// The status of the process, waited for.
    pub fn wait(process: isize) -> i64 {
        let mut status: c_int = 0;
        loop {
            // SAFETY: our child.
            let r = unsafe { waitpid(process as c_int, &mut status, 0) };
            if r >= 0 {
                return exit_code(status);
            }
            if errno() != EINTR {
                return 0;
            }
        }
    }

    pub fn pause(_process: isize, nanos: u64) {
        let request = [(nanos / 1_000_000_000) as i64, (nanos % 1_000_000_000) as i64];
        // SAFETY: a `timespec` of two 64-bit numbers, as on every 64-bit
        // system this runs on.
        unsafe { nanosleep(&request, core::ptr::null_mut()) };
    }

    /// Send signal `number` to the process, or to its whole group when it
    /// has one; SIGKILL for 0.
    pub fn signal(process: isize, group: isize, number: i64) -> Result<(), i64> {
        if !(0..=64).contains(&number) {
            return Err(INVALID_DATA * 10000);
        }
        let number = if number == 0 { SIGKILL } else { number as c_int };
        let to = if group != 0 { -(process as c_int) } else { process as c_int };
        // SAFETY: our child, not yet waited for, so the number is its own;
        // a group's number is not given to another while it has a member.
        if unsafe { kill(to, number) } != 0 && errno() != ESRCH {
            return Err(failed(errno()));
        }
        Ok(())
    }

    /// Processes given up while they ran: waited for when they have
    /// ended, so the system does not keep them as dead processes.
    static ORPHANS: [core::sync::atomic::AtomicI32; 64] = [const { core::sync::atomic::AtomicI32::new(0) }; 64];

    /// The process is no longer in the table.
    pub fn forget(process: isize, _group: isize, waited: bool) {
        use core::sync::atomic::Ordering;
        if waited || exited(process).is_some() {
            return;
        }
        for slot in &ORPHANS {
            if slot.compare_exchange(0, process as i32, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
                return;
            }
        }
    }

    pub fn reap_orphans() {
        use core::sync::atomic::Ordering;
        for slot in &ORPHANS {
            let pid = slot.load(Ordering::Acquire);
            if pid != 0 && exited(pid as isize).is_some() {
                let _ = slot.compare_exchange(pid, 0, Ordering::AcqRel, Ordering::Relaxed);
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use core::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }

    #[repr(C)]
    struct StartupInfo {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        x_size: u32,
        y_size: u32,
        x_chars: u32,
        y_chars: u32,
        fill: u32,
        flags: u32,
        show: u16,
        reserved2: u16,
        reserved3: *mut u8,
        stdin: Handle,
        stdout: Handle,
        stderr: Handle,
    }

    #[repr(C)]
    struct ProcessInformation {
        process: Handle,
        thread: Handle,
        process_id: u32,
        thread_id: u32,
    }

    unsafe extern "system" {
        fn CreatePipe(read: *mut Handle, write: *mut Handle, attrs: *const SecurityAttributes, size: u32) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            attrs: *const SecurityAttributes,
            creation: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn SetHandleInformation(h: Handle, mask: u32, flags: u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn ReadFile(h: Handle, buf: *mut u8, n: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn WriteFile(h: Handle, buf: *const u8, n: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn CreateProcessW(
            app: *const u16,
            command: *mut u16,
            process_attrs: *const c_void,
            thread_attrs: *const c_void,
            inherit: i32,
            flags: u32,
            env: *const c_void,
            dir: *const u16,
            startup: *const StartupInfo,
            info: *mut ProcessInformation,
        ) -> i32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
        fn TerminateProcess(h: Handle, code: u32) -> i32;
        fn CreateJobObjectW(attrs: *const c_void, name: *const u16) -> Handle;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, code: u32) -> i32;
        fn ResumeThread(thread: Handle) -> u32;
        fn CreateThread(
            attrs: *const c_void,
            stack: usize,
            start: extern "system" fn(*mut c_void) -> u32,
            arg: *mut c_void,
            flags: u32,
            id: *mut u32,
        ) -> Handle;
        fn GetLastError() -> u32;
        fn CancelSynchronousIo(thread: Handle) -> i32;
        fn GetStdHandle(which: u32) -> Handle;
        fn GetCurrentProcess() -> Handle;
        fn DuplicateHandle(
            from_process: Handle,
            from: Handle,
            to_process: Handle,
            to: *mut Handle,
            access: u32,
            inherit: i32,
            options: u32,
        ) -> i32;
        fn SwitchToThread() -> i32;
        fn GetEnvironmentStringsW() -> *mut u16;
        fn GetEnvironmentVariableW(name: *const u16, buf: *mut u16, len: u32) -> u32;
        fn GetModuleFileNameW(module: Handle, buf: *mut u16, len: u32) -> u32;
        fn GetSystemDirectoryW(buf: *mut u16, len: u32) -> u32;
        fn SearchPathW(
            path: *const u16,
            file: *const u16,
            extension: *const u16,
            len: u32,
            buf: *mut u16,
            part: *mut *mut u16,
        ) -> u32;
        fn FreeEnvironmentStringsW(env: *mut u16) -> i32;
        fn MultiByteToWideChar(page: u32, flags: u32, s: *const u8, n: i32, out: *mut u16, size: i32) -> i32;
    }

    const HANDLE_FLAG_INHERIT: u32 = 1;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const DUPLICATE_SAME_ACCESS: u32 = 2;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const ERROR_BROKEN_PIPE: u32 = 109;
    const ERROR_NO_DATA: u32 = 232;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const FILE_SHARE_DELETE: u32 = 4;
    const CREATE_ALWAYS: u32 = 2;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

    /// Held while a program is started (see `run`).
    static SPAWNING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    struct SpawnLock;

    impl SpawnLock {
        fn take() -> SpawnLock {
            use core::sync::atomic::Ordering;
            while SPAWNING.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
                // SAFETY: gives up the rest of the time slice.
                unsafe { SwitchToThread() };
            }
            SpawnLock
        }
    }

    impl Drop for SpawnLock {
        fn drop(&mut self) {
            SPAWNING.store(false, core::sync::atomic::Ordering::Release);
        }
    }
    const STARTF_USESTDHANDLES: u32 = 0x100;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x400;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_SUSPENDED: u32 = 4;
    const INFINITE: u32 = 0xFFFF_FFFF;
    const WAIT_TIMEOUT: u32 = 0x102;
    const CP_UTF8: u32 = 65001;

    fn failed(e: u32) -> i64 {
        let kind = match e {
            2 | 3 | 267 => NOT_FOUND,
            5 => PERMISSION_DENIED,
            _ => OTHER,
        };
        kind * 10000 + i64::from(e)
    }

    /// UTF-16 text in a growing buffer.
    struct Wide {
        p: *mut u16,
        len: usize,
        cap: usize,
    }

    impl Wide {
        fn new() -> Wide {
            Wide { p: core::ptr::null_mut(), len: 0, cap: 0 }
        }

        fn push_unit(&mut self, u: u16) {
            if self.len + 1 > self.cap {
                self.cap = (self.cap * 2).max(256);
                // SAFETY: `p` is null or from `sys::alloc`.
                self.p = unsafe {
                    if self.p.is_null() { sys::alloc(self.cap * 2) } else { sys::realloc(self.p.cast(), self.cap * 2) }
                }
                .cast();
            }
            // SAFETY: room for one more unit.
            unsafe { self.p.add(self.len).write(u) };
            self.len += 1;
        }

        fn push_utf8(&mut self, s: &[u8]) {
            if s.is_empty() {
                return;
            }
            // SAFETY: the sizes are those of the buffers.
            unsafe {
                let n = MultiByteToWideChar(CP_UTF8, 0, s.as_ptr(), s.len() as i32, core::ptr::null_mut(), 0);
                for _ in 0..n {
                    self.push_unit(0);
                }
                self.len -= n as usize;
                MultiByteToWideChar(CP_UTF8, 0, s.as_ptr(), s.len() as i32, self.p.add(self.len), n);
                self.len += n as usize;
            }
        }
    }

    impl Drop for Wide {
        fn drop(&mut self) {
            if !self.p.is_null() {
                // SAFETY: from `sys::alloc`.
                unsafe { sys::dealloc(self.p.cast()) };
            }
        }
    }

    /// One argument quoted as the C runtime's command-line parser reads
    /// it back: backslashes doubled only before a quote.
    fn push_arg(cmd: &mut Wide, arg: &[u8]) {
        let plain = !arg.is_empty() && !arg.iter().any(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | b'"'));
        if plain {
            cmd.push_utf8(arg);
            return;
        }
        cmd.push_unit(u16::from(b'"'));
        let mut slashes = 0usize;
        let mut start = 0usize;
        for (k, &b) in arg.iter().enumerate() {
            if b == b'\\' {
                slashes += 1;
                continue;
            }
            if b == b'"' {
                cmd.push_utf8(&arg[start..k]);
                for _ in 0..=slashes {
                    cmd.push_unit(u16::from(b'\\'));
                }
                start = k;
            }
            slashes = 0;
        }
        cmd.push_utf8(&arg[start..]);
        for _ in 0..slashes {
            cmd.push_unit(u16::from(b'\\'));
        }
        cmd.push_unit(u16::from(b'"'));
    }

    /// Whether Windows runs `program` with `cmd.exe`: a batch file. The
    /// system ignores dots and spaces at the end of a name.
    fn is_batch(program: &[u8]) -> bool {
        let end = program.iter().rposition(|b| !matches!(b, b'.' | b' ')).map_or(0, |p| p + 1);
        let tail = &program[end.saturating_sub(4)..end];
        tail.eq_ignore_ascii_case(b".bat") || tail.eq_ignore_ascii_case(b".cmd")
    }

    /// One argument of a batch file. `cmd.exe` reads the line before the
    /// file does, and outside quotes takes `&`, `|` and others as commands,
    /// so every argument is quoted; a quote is written twice, which leaves
    /// it inside, and `%` is followed by an empty variable, so that no name
    /// after it is replaced. A line break would end the command: false, and
    /// the program is not started.
    fn push_batch_arg(cmd: &mut Wide, arg: &[u8]) -> bool {
        if arg.iter().any(|b| matches!(b, b'\r' | b'\n')) {
            return false;
        }
        cmd.push_unit(u16::from(b'"'));
        let mut slashes = 0usize;
        let mut start = 0usize;
        for (k, &b) in arg.iter().enumerate() {
            if b == b'\\' {
                slashes += 1;
                continue;
            }
            if b == b'"' {
                cmd.push_utf8(&arg[start..k]);
                for _ in 0..slashes {
                    cmd.push_unit(u16::from(b'\\'));
                }
                cmd.push_unit(u16::from(b'"'));
                start = k;
            } else if b == b'%' {
                cmd.push_utf8(&arg[start..k]);
                cmd.push_utf8(b"%%cd:~,");
                start = k;
            }
            slashes = 0;
        }
        cmd.push_utf8(&arg[start..]);
        for _ in 0..slashes {
            cmd.push_unit(u16::from(b'\\'));
        }
        cmd.push_unit(u16::from(b'"'));
        true
    }

    /// Where the program `name`, given without a directory, is: beside this
    /// one, in the system's directory, or in `PATH`. Windows itself would
    /// look in the current directory before `PATH`, and run a file left
    /// there by whoever made the directory. Zero-ended; `None` when there
    /// is none.
    fn found(name: &[u8]) -> Option<Wide> {
        const ROOM: usize = 32768;
        let mut buf = [0u16; ROOM];
        let mut path = Wide::new();
        let mut add = |units: &[u16]| {
            // An empty entry would be the current directory.
            for entry in units.split(|u| *u == u16::from(b';')).filter(|e| !e.is_empty()) {
                for u in entry {
                    path.push_unit(*u);
                }
                path.push_unit(u16::from(b';'));
            }
        };
        let mut variable = Wide::new();
        variable.push_utf8(b"PATH\0");
        // SAFETY: `buf` has room for `ROOM` units; a call that needs more
        // says so by a larger result, which is left out.
        unsafe {
            let n = GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), ROOM as u32) as usize;
            if n < ROOM
                && let Some(dir) = buf[..n].iter().rposition(|u| *u == u16::from(b'\\'))
            {
                add(&buf[..dir]);
            }
            let n = GetSystemDirectoryW(buf.as_mut_ptr(), ROOM as u32) as usize;
            if n < ROOM {
                add(&buf[..n]);
            }
            let n = GetEnvironmentVariableW(variable.p, buf.as_mut_ptr(), ROOM as u32) as usize;
            if n < ROOM {
                add(&buf[..n]);
            }
        }
        path.push_unit(0);
        let mut file = Wide::new();
        file.push_utf8(name);
        file.push_unit(0);
        let mut exe = Wide::new();
        exe.push_utf8(b".exe\0");
        // SAFETY: the strings are zero-ended and `buf` has room for `ROOM`
        // units.
        let n = unsafe { SearchPathW(path.p, file.p, exe.p, ROOM as u32, buf.as_mut_ptr(), core::ptr::null_mut()) }
            as usize;
        if n == 0 || n >= ROOM {
            return None;
        }
        let mut out = Wide::new();
        for u in &buf[..n] {
            out.push_unit(*u);
        }
        out.push_unit(0);
        Some(out)
    }

    /// What a pipe thread does: drain a handle into a buffer, or write the
    /// input to one and close it.
    struct Pump {
        handle: Handle,
        buf: Buf,
        input: *const u8,
        input_len: usize,
    }

    extern "system" fn drain(arg: *mut c_void) -> u32 {
        // SAFETY: the pump outlives the thread, which is waited for.
        let p = unsafe { &mut *arg.cast::<Pump>() };
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            // SAFETY: `chunk` is writable for its length.
            let ok =
                unsafe { ReadFile(p.handle, chunk.as_mut_ptr(), chunk.len() as u32, &mut n, core::ptr::null_mut()) };
            if ok == 0 || n == 0 {
                return 0;
            }
            p.buf.push(&chunk[..n as usize]);
        }
    }

    extern "system" fn feed(arg: *mut c_void) -> u32 {
        // SAFETY: the pump outlives the thread, which is waited for.
        let p = unsafe { &mut *arg.cast::<Pump>() };
        let mut at = 0usize;
        while at < p.input_len {
            let mut n = 0u32;
            let len = (p.input_len - at).min(1 << 20) as u32;
            // SAFETY: the input is readable for its length.
            let ok = unsafe { WriteFile(p.handle, p.input.add(at), len, &mut n, core::ptr::null_mut()) };
            if ok == 0 {
                break;
            }
            at += n as usize;
        }
        // SAFETY: the write end is the thread's to close.
        unsafe { CloseHandle(p.handle) };
        0
    }

    /// Start the program with its three streams as the request says: its
    /// process, and this side's end of each stream that is a pipe (null
    /// for the others). The error is the job's status.
    fn spawn(request: &Request<'_>) -> Result<(ProcessInformation, [Handle; 3], Handle), i64> {
        // The command line: the program, then the arguments.
        let mut cmd = Wide::new();
        let application = if request.program.iter().any(|b| matches!(b, b'\\' | b'/' | b':')) {
            None
        } else {
            Some(found(request.program).ok_or(failed(2))?)
        };
        let batch = is_batch(request.program);
        if batch {
            // Quoted whole, by its full name when it was looked for:
            // `cmd.exe` would look in the current directory again.
            if request.program.contains(&b'"') {
                return Err(INVALID_DATA * 10000);
            }
            cmd.push_unit(u16::from(b'"'));
            match &application {
                // SAFETY: `len` units, the last one zero.
                Some(a) => {
                    for u in unsafe { core::slice::from_raw_parts(a.p, a.len - 1) } {
                        cmd.push_unit(*u);
                    }
                }
                None => cmd.push_utf8(request.program),
            }
            cmd.push_unit(u16::from(b'"'));
        } else {
            push_arg(&mut cmd, request.program);
        }
        for a in request.args.iter() {
            cmd.push_unit(u16::from(b' '));
            if !batch {
                push_arg(&mut cmd, a);
            } else if !push_batch_arg(&mut cmd, a) {
                return Err(INVALID_DATA * 10000);
            }
        }
        cmd.push_unit(0);
        let mut dir = Wide::new();
        if !request.dir.is_empty() {
            dir.push_utf8(request.dir);
            dir.push_unit(0);
        }
        // The environment block: `NAME=VALUE` entries, each ended by a
        // zero, and a zero after the last.
        let mut env = Wide::new();
        let changed = request.clear_env || request.env.count > 0;
        if changed {
            if !request.clear_env {
                // SAFETY: a block of zero-ended entries, ended by a zero.
                unsafe {
                    let block = GetEnvironmentStringsW();
                    let mut at = 0usize;
                    while !block.is_null() && *block.add(at) != 0 {
                        let start = at;
                        while *block.add(at) != 0 {
                            at += 1;
                        }
                        let entry = core::slice::from_raw_parts(block.add(start), at - start);
                        // Names compare without case, as Windows does; a
                        // name may start with `=` (`=C:`, the drive's
                        // directory).
                        let eq =
                            entry.iter().skip(1).position(|u| *u == u16::from(b'=')).map_or(entry.len(), |p| p + 1);
                        let name = &entry[..eq];
                        let replaced = request.env.iter().any(|c| {
                            let n = name_of(c);
                            n.len() == name.len()
                                && n.iter().zip(name).all(|(a, b)| *b < 128 && a.eq_ignore_ascii_case(&(*b as u8)))
                        });
                        if !replaced {
                            for u in entry {
                                env.push_unit(*u);
                            }
                            env.push_unit(0);
                        }
                        at += 1;
                    }
                    if !block.is_null() {
                        FreeEnvironmentStringsW(block);
                    }
                }
            }
            for (k, c) in request.env.iter().enumerate() {
                let later = request.env.iter().skip(k + 1).any(|d| name_of(d).eq_ignore_ascii_case(name_of(c)));
                if c.contains(&b'=') && !later {
                    env.push_utf8(c);
                    env.push_unit(0);
                }
            }
            if env.len == 0 {
                env.push_unit(0);
            }
            env.push_unit(0);
        }
        let attrs = SecurityAttributes {
            length: core::mem::size_of::<SecurityAttributes>() as u32,
            descriptor: core::ptr::null_mut(),
            inherit: 1,
        };
        let mut theirs = [core::ptr::null_mut::<c_void>(); 3];
        let mut ours = [core::ptr::null_mut::<c_void>(); 3];
        // Every inheritable handle goes to every program started while it
        // is open: the child's ends exist only inside this lock, so a
        // program another thread starts cannot hold them and keep a pipe
        // from ending.
        let _held = SpawnLock::take();
        // SAFETY: the handles are written by the calls.
        unsafe {
            let me = GetCurrentProcess();
            let file = |path: &[u8], access: u32, creation: u32| {
                let mut name = Wide::new();
                name.push_utf8(path);
                name.push_unit(0);
                // Others may read a file while the program writes it.
                let h = CreateFileW(
                    name.p,
                    access,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    &attrs,
                    creation,
                    FILE_ATTRIBUTE_NORMAL,
                    core::ptr::null_mut(),
                );
                if h as isize == -1 { Err(GetLastError()) } else { Ok(h) }
            };
            let nothing = || file(b"NUL", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING);
            for (k, to) in [request.input, request.out, request.err].into_iter().enumerate() {
                let made = match to {
                    To::Collect => {
                        let (mut r, mut w) = (core::ptr::null_mut(), core::ptr::null_mut());
                        if CreatePipe(&mut r, &mut w, &attrs, 0) == 0 {
                            Err(GetLastError())
                        } else {
                            // The program reads its input and writes the
                            // others; this side's end stays out of it.
                            let (child, mine) = if k == 0 { (r, w) } else { (w, r) };
                            SetHandleInformation(mine, HANDLE_FLAG_INHERIT, 0);
                            ours[k] = mine;
                            Ok(child)
                        }
                    }
                    To::Inherit => {
                        // An inheritable copy of this process's own
                        // stream; nothing when it has none.
                        let std = GetStdHandle([STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE][k]);
                        let mut copy: Handle = core::ptr::null_mut();
                        if !std.is_null()
                            && std as isize != -1
                            && DuplicateHandle(me, std, me, &mut copy, 0, 1, DUPLICATE_SAME_ACCESS) != 0
                        {
                            Ok(copy)
                        } else {
                            nothing()
                        }
                    }
                    // A file: read as the input, made or emptied as an
                    // output.
                    To::File(path) if k == 0 => file(path, GENERIC_READ, OPEN_EXISTING),
                    To::File(path) => file(path, GENERIC_WRITE, CREATE_ALWAYS),
                    To::Null => nothing(),
                };
                match made {
                    Ok(h) => theirs[k] = h,
                    Err(e) => {
                        for x in theirs.iter().chain(&ours).filter(|x| !x.is_null()) {
                            CloseHandle(*x);
                        }
                        return Err(failed(e));
                    }
                }
            }
        }
        let startup = StartupInfo {
            cb: core::mem::size_of::<StartupInfo>() as u32,
            reserved: core::ptr::null_mut(),
            desktop: core::ptr::null_mut(),
            title: core::ptr::null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_chars: 0,
            y_chars: 0,
            fill: 0,
            flags: STARTF_USESTDHANDLES,
            show: 0,
            reserved2: 0,
            reserved3: core::ptr::null_mut(),
            stdin: theirs[0],
            stdout: theirs[1],
            stderr: theirs[2],
        };
        let mut info = ProcessInformation {
            process: core::ptr::null_mut(),
            thread: core::ptr::null_mut(),
            process_id: 0,
            thread_id: 0,
        };
        // SAFETY: the strings are zero-ended and live through the call.
        let ok = unsafe {
            CreateProcessW(
                application.as_ref().filter(|_| !batch).map_or(core::ptr::null(), |a| a.p.cast_const()),
                cmd.p,
                core::ptr::null(),
                core::ptr::null(),
                1,
                CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW | if request.group { CREATE_SUSPENDED } else { 0 },
                if changed { env.p.cast() } else { core::ptr::null() },
                if dir.len > 0 { dir.p } else { core::ptr::null() },
                &startup,
                &mut info,
            )
        };
        let error = if ok == 0 { unsafe { GetLastError() } } else { 0 };
        // SAFETY: the child's ends, now its own.
        unsafe {
            for x in theirs {
                CloseHandle(x);
            }
        }
        drop(_held);
        if ok == 0 {
            // SAFETY: this side's ends.
            unsafe {
                for x in ours.iter().filter(|x| !x.is_null()) {
                    CloseHandle(*x);
                }
            }
            return Err(failed(error));
        }
        // A group of its own is a job: the program is put in it before
        // its first instruction, so every program it starts is in it too.
        let mut job: Handle = core::ptr::null_mut();
        if request.group {
            // SAFETY: the process and its first thread are ours.
            unsafe {
                job = CreateJobObjectW(core::ptr::null(), core::ptr::null());
                if !job.is_null() && AssignProcessToJobObject(job, info.process) == 0 {
                    CloseHandle(job);
                    job = core::ptr::null_mut();
                }
                ResumeThread(info.thread);
            }
        }
        Ok((info, ours, job))
    }

    pub fn run(job: &mut Job, request: &Request<'_>, input: &[u8]) {
        let (info, h, group) = match spawn(request) {
            Ok(started) => started,
            Err(status) => {
                job.status = status;
                return;
            }
        };
        let mut pumps = [
            Pump { handle: h[0], buf: Buf::new(), input: input.as_ptr(), input_len: input.len() },
            Pump { handle: h[1], buf: Buf::new(), input: core::ptr::null(), input_len: 0 },
            Pump { handle: h[2], buf: Buf::new(), input: core::ptr::null(), input_len: 0 },
        ];
        let mut threads = [core::ptr::null_mut::<c_void>(); 3];
        // SAFETY: each pump outlives its thread, which is waited for below.
        unsafe {
            threads[0] = CreateThread(core::ptr::null(), 0, feed, (&raw mut pumps[0]).cast(), 0, core::ptr::null_mut());
            if threads[0].is_null() {
                CloseHandle(h[0]);
            }
            // Only a collected stream is read.
            for k in 1..3 {
                if !h[k].is_null() {
                    threads[k] =
                        CreateThread(core::ptr::null(), 0, drain, (&raw mut pumps[k]).cast(), 0, core::ptr::null_mut());
                }
            }
        }
        let deadline = (request.deadline_ms >= 0).then(|| sys::now() + request.deadline_ms as u64 * 1_000_000);
        let mut timed_out = false;
        // SAFETY: the process handle is ours.
        unsafe {
            let wait = match left_ms(deadline) {
                -1 => INFINITE,
                ms => ms as u32,
            };
            if WaitForSingleObject(info.process, wait) == WAIT_TIMEOUT {
                if group.is_null() {
                    TerminateProcess(info.process, 1);
                } else {
                    TerminateJobObject(group, 1);
                }
                timed_out = true;
                WaitForSingleObject(info.process, INFINITE);
            }
            if timed_out {
                // Output still comes until whatever else holds the pipes
                // lets go, up to the grace; then the reads are cancelled.
                let until = sys::now() + GRACE_NS;
                for t in threads.iter().filter(|t| !t.is_null()) {
                    while WaitForSingleObject(*t, left_ms(Some(until)).max(10) as u32) == WAIT_TIMEOUT {
                        CancelSynchronousIo(*t);
                    }
                }
            } else {
                for t in threads.iter().filter(|t| !t.is_null()) {
                    WaitForSingleObject(*t, INFINITE);
                }
            }
        }
        let mut code = 0u32;
        // SAFETY: the process and the threads have ended; the handles are
        // ours.
        unsafe {
            GetExitCodeProcess(info.process, &mut code);
            CloseHandle(info.process);
            CloseHandle(info.thread);
            if !group.is_null() {
                CloseHandle(group);
            }
            for t in threads.iter().filter(|t| !t.is_null()) {
                CloseHandle(*t);
            }
            for x in h[1..].iter().filter(|x| !x.is_null()) {
                CloseHandle(*x);
            }
        }
        // An exit code is unsigned on Windows: 0xC0000005 stays positive.
        finish(job, i64::from(code), timed_out, &pumps[1].buf, &pumps[2].buf);
    }

    /// Whether `wait` exists: `pause` itself returns when the process
    /// ends.
    pub const WAITS: bool = false;
    /// The longest wait between two looks at a process, in nanoseconds.
    pub const LONGEST_PAUSE: u64 = 1_000_000_000;

    /// `os.start`: the process's handle, its number, and this side's pipe
    /// ends.
    pub fn start(job: &mut Job, request: &Request<'_>) -> Option<(isize, i64, [isize; 3], isize)> {
        match spawn(request) {
            Ok((info, ends, group)) => {
                // SAFETY: the first thread's handle is not used.
                unsafe { CloseHandle(info.thread) };
                let ends = ends.map(|e| if e.is_null() { -1 } else { e as isize });
                Some((info.process as isize, i64::from(info.process_id), ends, group as isize))
            }
            Err(status) => {
                job.status = status;
                None
            }
        }
    }

    /// What has arrived on a pipe, up to the buffer's size; 0 at its end.
    pub fn read_end(end: isize, buf: &mut [u8]) -> Result<usize, i64> {
        let mut n = 0u32;
        // SAFETY: `buf` is writable for its length.
        let ok = unsafe { ReadFile(end as Handle, buf.as_mut_ptr(), buf.len() as u32, &mut n, core::ptr::null_mut()) };
        if ok != 0 {
            return Ok(n as usize);
        }
        // SAFETY: the calling thread's last error.
        match unsafe { GetLastError() } {
            // The program closed its end, or has ended.
            ERROR_BROKEN_PIPE => Ok(0),
            e => Err(failed(e)),
        }
    }

    /// All of `bytes` written to a pipe.
    pub fn write_end(end: isize, mut bytes: &[u8]) -> Result<(), i64> {
        while !bytes.is_empty() {
            let mut n = 0u32;
            let len = bytes.len().min(1 << 20) as u32;
            // SAFETY: `bytes` is readable for its length.
            if unsafe { WriteFile(end as Handle, bytes.as_ptr(), len, &mut n, core::ptr::null_mut()) } == 0 {
                // SAFETY: the calling thread's last error.
                return Err(match unsafe { GetLastError() } {
                    e @ (ERROR_BROKEN_PIPE | ERROR_NO_DATA) => BROKEN_PIPE * 10000 + i64::from(e),
                    e => failed(e),
                });
            }
            bytes = &bytes[n as usize..];
        }
        Ok(())
    }

    pub fn close_end(end: isize) {
        // SAFETY: a handle of the table's, closed once.
        unsafe { CloseHandle(end as Handle) };
    }

    /// The status of the process if it has ended, without waiting.
    pub fn exited(process: isize) -> Option<i64> {
        let mut code = 0u32;
        // SAFETY: the process's handle is the table's, still open.
        unsafe {
            if WaitForSingleObject(process as Handle, 0) == WAIT_TIMEOUT {
                return None;
            }
            GetExitCodeProcess(process as Handle, &mut code);
        }
        // An exit code is unsigned on Windows: 0xC0000005 stays positive.
        Some(i64::from(code))
    }

    pub fn wait(process: isize) -> i64 {
        // SAFETY: the process's handle is the table's, still open.
        unsafe { WaitForSingleObject(process as Handle, INFINITE) };
        exited(process).unwrap_or(0)
    }

    /// Wait for the process to end, for `nanos` at most.
    pub fn pause(process: isize, nanos: u64) {
        let ms = nanos.div_ceil(1_000_000).clamp(1, 60_000) as u32;
        // SAFETY: the process's handle is the table's, still open.
        unsafe { WaitForSingleObject(process as Handle, ms) };
    }

    /// End the process, or every process of its job when it has one:
    /// Windows has no other signal.
    pub fn signal(process: isize, group: isize, number: i64) -> Result<(), i64> {
        if number != 0 {
            return Err(UNSUPPORTED * 10000);
        }
        // SAFETY: the handles are the table's, still open.
        unsafe {
            if group != 0 && TerminateJobObject(group as Handle, 1) != 0 {
                return Ok(());
            }
            // A process that has ended refuses: no failure.
            if TerminateProcess(process as Handle, 1) == 0 && WaitForSingleObject(process as Handle, 0) == WAIT_TIMEOUT
            {
                return Err(failed(GetLastError()));
            }
        }
        Ok(())
    }

    /// The process is no longer in the table.
    pub fn forget(process: isize, group: isize, _waited: bool) {
        // SAFETY: the table's handles, closed once. A job that is closed
        // lets its programs run on.
        unsafe {
            CloseHandle(process as Handle);
            if group != 0 {
                CloseHandle(group as Handle);
            }
        }
    }

    pub fn reap_orphans() {}
}
