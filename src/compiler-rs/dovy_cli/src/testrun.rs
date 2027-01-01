// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The process the tests run in, watched from outside (chapter 19.12).
//!
//! The runner says when each test starts and how it ended. A test's own
//! `timeout` asks it to stop at its limit; one that spins without a
//! cancellation point never answers. So this side keeps the time too: when
//! a test still runs at the end of its grace period, the process is ended.
//!
//! - The results it had given are kept, and the tests whose own limit had
//!   passed have failed.
//! - The others that ran there were stopped before their limit: they run
//!   again, with those not started yet, in a new process.

use std::collections::BTreeMap;
use std::io::BufRead as _;
use std::process::{Child, ExitStatus};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crate::test::MARK;

/// The tests a new process leaves out, by number, with spaces between.
pub const DONE: &str = "DOVY_TEST_DONE";

/// Has a process end by itself once it wrote the stacks it was asked for.
pub const QUIT_ENDS: &str = "DOVY_QUIT_ENDS";
/// How it exits then.
const QUIT: i32 = 131;

/// How long the stacks of a process about to be ended may take. Only one
/// that cannot answer takes as long.
const STACKS: Duration = Duration::from_secs(10);

pub struct Watch<'a> {
    /// The limit of each test.
    pub limit: &'a dyn Fn(usize) -> Duration,
    pub grace: Duration,
    /// Whether the process itself is this machine's, not one that a
    /// runner program such as qemu starts.
    pub direct: bool,
    /// Whether tests may run again in a new process: not after a failure
    /// with `--fail-fast`.
    pub again: bool,
}

pub struct Ran {
    pub stdout: String,
    /// How the last process ended; `None` when it was ended from here.
    pub status: Option<ExitStatus>,
    /// How many processes ran.
    pub turns: usize,
}

/// Runs `to_run` in as many processes as it takes. `start` starts one,
/// told its number from 0 and the tests to leave out; `line` gets each line
/// as it comes.
pub fn run(
    to_run: &[usize],
    watch: &Watch<'_>,
    start: &mut dyn FnMut(usize, &[usize]) -> Result<Child, String>,
    line: &mut dyn FnMut(&str),
) -> Result<Ran, String> {
    let mut state = State { stdout: String::new(), running: BTreeMap::new(), done: Vec::new(), open: false, line };
    let mut turns = 0;
    loop {
        let before = state.done.len();
        let status = once(start(turns, &state.done)?, watch, &mut state)?;
        turns += 1;
        let left = to_run.iter().filter(|k| !state.done.contains(k)).count();
        // A runner program that does not pass its environment on would run
        // the same tests for ever.
        if status.is_some() || left == 0 || !watch.again || state.done.len() == before {
            return Ok(Ran { stdout: state.stdout, status, turns });
        }
        let tests = if left == 1 { "test is" } else { "tests are" };
        eprintln!("a test did not stop, so its process was ended; {left} {tests} left for a new one");
    }
}

struct State<'a> {
    stdout: String,
    /// The tests that started and have not ended, with when they started.
    running: BTreeMap<usize, Instant>,
    /// Those with a result.
    done: Vec<usize>,
    /// In the message of a failure, before its last line.
    open: bool,
    line: &'a mut dyn FnMut(&str),
}

impl State<'_> {
    fn take(&mut self, text: &str) {
        self.stdout.push_str(text);
        (self.line)(text);
        let Some(rest) = text.trim_end_matches(['\n', '\r']).strip_prefix(MARK) else { return };
        let mut parts = rest.split(' ');
        let (kind, k) = (parts.next(), parts.next().and_then(|k| k.parse::<usize>().ok()));
        match (kind, k) {
            (Some("begin"), Some(k)) => {
                self.running.insert(k, Instant::now());
            }
            (Some(end @ ("pass" | "fail")), Some(k)) => {
                self.open = end == "fail";
                self.running.remove(&k);
                if !self.done.contains(&k) {
                    self.done.push(k);
                }
            }
            (Some("end"), None) => self.open = false,
            _ => {}
        }
    }

    /// Whether a test still runs at the end of its grace period.
    fn stuck(&self, watch: &Watch<'_>) -> bool {
        self.running.iter().any(|(k, t)| t.elapsed() >= (watch.limit)(*k).saturating_add(watch.grace))
    }

    /// How long until one may be.
    fn wait(&self, watch: &Watch<'_>) -> Option<Duration> {
        self.running
            .iter()
            .map(|(k, t)| (watch.limit)(*k).saturating_add(watch.grace).saturating_sub(t.elapsed()))
            .min()
    }

    /// The process was to end at `at`: the tests past their limit failed.
    fn ended(&mut self, watch: &Watch<'_>, at: Instant) {
        // What it was writing then has no end of its own.
        if !self.stdout.is_empty() && !self.stdout.ends_with('\n') {
            self.take("\n");
        }
        if self.open {
            self.take(&format!("{MARK}end\n"));
        }
        for (k, started) in std::mem::take(&mut self.running) {
            let (limit, ran) = ((watch.limit)(k), at.saturating_duration_since(started));
            if ran < limit {
                continue;
            }
            let why = if ran >= limit.saturating_add(watch.grace) {
                format!(
                    "it did not stop in the {} ms it had for that, so its process was ended",
                    watch.grace.as_millis()
                )
            } else {
                "it was still stopping when its process was ended for another test".to_string()
            };
            self.take(&format!("{MARK}fail {k} {}\n", ran.as_millis()));
            self.take(&format!("timed out after {} ms: {why}\n", limit.as_millis()));
            self.take(&format!("{MARK}end\n"));
        }
    }
}

/// One process, to its end: how it ended, or `None` when it was ended for
/// a test that did not stop.
fn once(mut child: Child, watch: &Watch<'_>, state: &mut State<'_>) -> Result<Option<ExitStatus>, String> {
    let pipe = child.stdout.take().expect("piped stdout");
    let (tx, lines) = channel();
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(pipe);
        loop {
            let mut line = Vec::new();
            let read = reader.read_until(b'\n', &mut line).map(|n| n > 0);
            let more = matches!(read, Ok(true));
            if (read.is_err() || more) && tx.send(read.map(|_| line)).is_err() || !more {
                return;
            }
        }
    });
    // When the process is ended, once its stacks were asked for.
    let mut end: Option<Instant> = None;
    // When they were: the tests past their limit then are the ones to fail.
    let mut asked_at = None;
    loop {
        if state.stuck(watch) {
            let at = *end.get_or_insert_with(|| {
                let asked = watch.direct && ask_stacks(&child);
                asked_at = Some(Instant::now());
                Instant::now() + if asked { STACKS } else { Duration::ZERO }
            });
            if Instant::now() >= at {
                break;
            }
        } else {
            end = None;
        }
        let wait = match end {
            Some(at) => Some(at.saturating_duration_since(Instant::now())),
            None => state.wait(watch),
        };
        match next(&lines, wait) {
            Ok(line) => {
                let line = line.map_err(|e| format!("cannot read the test runner: {e}"))?;
                state.take(&String::from_utf8_lossy(&line));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                let status = child.wait().map_err(|e| format!("cannot run the tests: {e}"))?;
                if let Some(at) = asked_at.filter(|_| status.code() == Some(QUIT)) {
                    state.ended(watch, at);
                    return Ok(None);
                }
                state.running.clear();
                return Ok(Some(status));
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    // What it had written is still in the pipe. A program that a test
    // started may hold the other end: nothing waits for that one.
    while let Ok(Ok(line)) = lines.recv_timeout(Duration::from_secs(1)) {
        state.take(&String::from_utf8_lossy(&line));
    }
    state.ended(watch, asked_at.unwrap_or_else(Instant::now));
    Ok(None)
}

type Line = std::io::Result<Vec<u8>>;

fn next(lines: &Receiver<Line>, wait: Option<Duration>) -> Result<Line, RecvTimeoutError> {
    match wait {
        // More than any clock counts is no limit.
        Some(d) => lines.recv_timeout(d.min(Duration::from_secs(1 << 30))),
        None => lines.recv().map_err(|_| RecvTimeoutError::Disconnected),
    }
}

/// Asks the process for the stack of every fiber, which it writes to its
/// standard error (20.6).
#[cfg(unix)]
fn ask_stacks(child: &Child) -> bool {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    const SIGQUIT: i32 = 3;
    // SAFETY: a process this one started and has not waited for.
    unsafe { kill(child.id() as i32, SIGQUIT) == 0 }
}

#[cfg(not(unix))]
fn ask_stacks(_: &Child) -> bool {
    false
}
