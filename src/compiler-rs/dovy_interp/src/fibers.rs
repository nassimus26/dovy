// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fibers in the interpreter, under a deterministic scheduler.
//!
//! A call in the program is a call of the interpreter, so each fiber needs
//! a stack of its own: it runs on a thread of its own. Only one of them
//! runs at a time. They pass a baton, and a fiber runs only while it holds
//! the baton. Which fiber runs next is decided here, at the points where
//! the runtime decides it: start, `await`, `sleep`, locks, `waitUntil`,
//! `lazy let`, and the preemption polls. So the same program always runs
//! the same way. A seed picks the next fiber at random instead, and makes
//! polls yield at random, so tests can try many interleavings, each of
//! them repeatable.
//!
//! Time is virtual: it advances with the statements run, and jumps
//! forward when every fiber sleeps. Timeouts are therefore exact.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

use dovy_mir::MTy;

use crate::{Error, FAILURE_STATUS, Frame, Machine, Raise, fault};

/// Why a fiber is cancelled: a timer's number, or this.
pub(crate) const CANCELLED: u64 = u64::MAX;
/// A task cancelled because a sibling failed (chapter 11.3).
pub(crate) const SIBLING_FAILED: u64 = u64::MAX - 1;
/// A fiber one of whose tasks failed: it fails with that failure.
pub(crate) const TASK_FAILED: u64 = u64::MAX - 2;
/// Fiber handles, as the program holds them: never dereferenced.
const FIBER_BLOCKS: u64 = 0xE000_0000;
/// The `lazy let` of the prelude that holds the root scope.
const ROOT_SCOPE_NAME: &[u8] = b"__rootScope";
/// The virtual nanoseconds one statement takes.
const NANOS_PER_STEP: u64 = 10;
/// How long a test clock waits for fibers that go on running, in virtual
/// nanoseconds.
const SETTLE_NANOS: u64 = 1_000_000_000;
/// Polls between preemptions when the order is fixed.
const SLICE: u64 = 1000;
/// Polls between preemptions on average, with a seed.
const GAP: u64 = 128;
/// The stack of each fiber's thread: reserved, not touched.
const FIBER_STACK: usize = 256 << 20;
/// The most fibers alive at once. Each has a thread of its own, and an
/// operating system takes only so many in one process: macOS stops at
/// 6144, and its kernel can panic well before that when they all wait.
const MAX_FIBERS: usize = 2048;
/// Fibers wait on one of these condition variables, chosen by their
/// number, so that passing the baton wakes a few threads, not all.
const WAKE_GROUPS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Park {
    None,
    Sleep(u64),
    Wait(usize),
    /// Waiting for a task at the end of the block holding it (11.3).
    Join(usize),
    Condition(u64),
    /// Waiting for a lock, or a `lazy let`: not cancellable there.
    Lock,
}

#[derive(Default)]
pub(crate) struct Fiber {
    pub done: bool,
    waiter: Option<usize>,
    parked: Option<Park>,
    cancel: u64,
    /// As in the runtime: a cancellation that came while `cancel` held a
    /// timeout's, which follows when that timeout ends; 0 if none.
    queued_cancel: u64,
    /// As in the runtime: how many `close()` calls of dying objects, and
    /// of `use` bindings of failing blocks, it is inside, the first timer
    /// armed inside the outermost, and the cancellation from outside that
    /// waits for its end (chapter 11.4), with the one that follows it, as
    /// `cancel` and `queued_cancel`; 0 if none.
    shield: u32,
    shield_from: u64,
    held: (u64, u64),
    /// The lock depth to restore when it gets a lock back.
    depth: u64,
    /// How many locks it holds, each counted once, with the `lazy let`s it
    /// computes.
    pub locks: u64,
    /// The words it retired while it held one.
    pub later: Vec<u64>,
    /// Its state while another fiber runs.
    stack: Vec<Frame>,
    dying: Vec<u64>,
    dying_busy: bool,
    closing: u32,
    cycles: crate::Cycles,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Its context values (chapter 11.9): a counted frame, or 0.
    pub context: u64,
    /// Its scope of `Fiber` components (chapter 24.4), or 0.
    pub scope: u64,
    /// As in the runtime (chapter 11.3): the fiber whose call started it
    /// as a task and that one's catch region then; its own catch region
    /// and the count of them; the first failure of its tasks and that
    /// task's region.
    owner: Option<usize>,
    owner_region: u64,
    region: u64,
    regions: u64,
    /// Its owner started it inside a `close()`: its failure is that
    /// cleanup's own, as in the runtime.
    in_cleanup: bool,
    /// A handler lets go of a value that may hold tasks.
    failing: bool,
    /// At 1, that of the tasks started inside a `close()`.
    pub task_failure: [u64; 2],
    task_failure_region: [u64; 2],
    /// Its error return trace (chapter 9.3), as in the runtime: the
    /// addresses of the sites kept, and how many there were.
    pub err_sites: Vec<u64>,
    pub err_count: usize,
    /// It waits for every other fiber to wait (`clock_settle`).
    settles: bool,
}

#[derive(Default)]
pub(crate) struct Monitor {
    owner: Option<usize>,
    depth: u64,
    queue: VecDeque<usize>,
    waiting: Vec<usize>,
}

struct Timer {
    fiber: usize,
    at: u64,
    id: u64,
}

/// How the program ended, for the main fiber to report.
pub(crate) enum End {
    Exit(i32),
    Error(Error),
}

pub(crate) struct Baton {
    run: Mutex<usize>,
    cvs: Vec<Condvar>,
}

impl Fiber {
    /// The first failure of its tasks: of those of the `close()` it is in,
    /// if one failed.
    fn first_failure(&self) -> u64 {
        let [outside, inside] = self.task_failure;
        if inside == 0 { outside } else { inside }
    }
}

impl Default for Baton {
    fn default() -> Baton {
        Baton { run: Mutex::new(0), cvs: (0..WAKE_GROUPS).map(|_| Condvar::new()).collect() }
    }
}

/// The scheduler's state, kept in the machine.
pub(crate) struct Sched {
    pub fibers: Vec<Fiber>,
    pub cur: usize,
    ready: VecDeque<usize>,
    timers: Vec<Timer>,
    next_timer: u64,
    skip: u64,
    monitors: HashMap<u64, Monitor>,
    /// `lazy let` cells being computed: by whom, and who waits.
    onces: HashMap<u64, (usize, Vec<usize>)>,
    rng: Option<u64>,
    polls: u64,
    /// The schedules and clocks of the simulations entered, to go back
    /// to (19.9).
    outer: Vec<(Option<u64>, u64, Option<u64>)>,
    /// In a simulation, the time skipped to timers when it started. Its
    /// clock, as the runtime's, starts at 0 and moves only to the next
    /// timer when every fiber waits: the statements run take no time, so
    /// work done once per process (a `lazy let`) does not shift a replay.
    sim_skip: Option<u64>,
    pub end: Option<End>,
    pub stopping: bool,
    baton: Arc<Baton>,
    /// Fibers started and not done, the main one aside.
    live: usize,
    /// Done fibers whose threads are not joined yet.
    ended: Vec<usize>,
}

impl Sched {
    /// Whether a task has not ended.
    pub(crate) fn tasks_live(&self) -> bool {
        self.live > 0
    }

    /// Fibers started and finished, the main one aside, and those ready.
    pub fn counts(&self) -> (u64, u64, u64) {
        let started = self.fibers.len() - 1;
        (started as u64, (started - self.live) as u64, self.ready.len() as u64)
    }

    pub fn new(seed: Option<u64>) -> Sched {
        Sched {
            fibers: vec![Fiber::default()],
            cur: 0,
            ready: VecDeque::new(),
            timers: Vec::new(),
            next_timer: 1,
            skip: 0,
            monitors: HashMap::new(),
            onces: HashMap::new(),
            rng: seed.map(|s| s.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            polls: if seed.is_some() { 0 } else { SLICE - 1 },
            outer: Vec::new(),
            sim_skip: None,
            end: None,
            stopping: false,
            baton: Arc::new(Baton::default()),
            live: 0,
            ended: Vec::new(),
        }
    }

    /// Enter a deterministic simulation (19.9): its seed picks the
    /// schedule with `shuffle`, else fibers run in order.
    pub fn sim_enter(&mut self, seed: u64, shuffle: bool) {
        self.outer.push((self.rng, self.polls, self.sim_skip));
        self.sim_skip = Some(self.skip);
        self.rng = shuffle.then(|| seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        self.polls = if shuffle { 0 } else { SLICE - 1 };
    }

    /// Leave the simulation, back to the schedule from before it.
    pub fn sim_leave(&mut self) {
        if let Some((rng, polls, sim_skip)) = self.outer.pop() {
            self.rng = rng;
            self.polls = polls;
            self.sim_skip = sim_skip;
        }
    }

    fn random(&mut self, n: usize) -> Option<usize> {
        let s = self.rng.as_mut()?;
        *s ^= *s >> 12;
        *s ^= *s << 25;
        *s ^= *s >> 27;
        Some((s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as usize % n.max(1))
    }
}

/// The machine, for a fiber's thread. Only the thread holding the baton
/// uses it.
struct Shared(*mut Machine<'static>);
// SAFETY: the baton makes every use exclusive, and the mutex orders them.
unsafe impl Send for Shared {}

/// Pass the baton to fiber `to`. `m` is the machine: it escapes here, so
/// that the compiler keeps no part of it in registers across the hand-off
/// (another thread changes it meanwhile).
fn give(baton: &Baton, to: usize, m: *mut ()) {
    std::hint::black_box(m);
    *baton.run.lock().unwrap() = to;
    baton.cvs[to % WAKE_GROUPS].notify_all();
}

/// Wait until fiber `me` holds the baton; the machine may have changed.
fn wait_for(baton: &Baton, me: usize, m: *mut ()) {
    std::hint::black_box(m);
    let mut run = baton.run.lock().unwrap();
    while *run != me {
        run = baton.cvs[me % WAKE_GROUPS].wait(run).unwrap();
    }
    drop(run);
    std::hint::black_box(m);
}

fn handle(id: usize) -> u64 {
    (FIBER_BLOCKS + id as u64) << 32
}

/// Whether cancellation `a` goes further than `b` (0: none). As in the
/// runtime: a scope's or a task's goes further than a timeout's, and an
/// outer timeout's (a smaller number) than an inner one's.
fn outranks(a: u64, b: u64) -> bool {
    let rank = |r: u64| {
        if r == 0 {
            0
        } else if r >= TASK_FAILED {
            r
        } else {
            (1 << 62) - r.min(1 << 61)
        }
    };
    rank(a) > rank(b)
}

/// Add `reason` to a cancellation: the reason a fiber has, and the one that
/// follows when that one, a timeout's, ends.
fn add_reason(at: &mut (u64, u64), reason: u64) {
    if at.0 == 0 {
        at.0 = reason;
    } else if at.0 < TASK_FAILED && outranks(reason, at.0) && outranks(reason, at.1) {
        at.1 = reason;
    }
}

impl Machine<'_> {
    pub(crate) fn now(&self) -> u64 {
        match self.sched.sim_skip {
            Some(start) => self.sched.skip.saturating_sub(start),
            None => self.steps.saturating_mul(NANOS_PER_STEP).saturating_add(self.sched.skip),
        }
    }

    fn fiber_of(&self, h: u64) -> Result<usize, Raise> {
        let id = (h >> 32).wrapping_sub(FIBER_BLOCKS) as usize;
        if h & 0xFFFF_FFFF != 0 || id == 0 || id >= self.sched.fibers.len() {
            return fault(format!("{h:#x} is not a fiber"));
        }
        Ok(id)
    }

    fn make_ready(&mut self, f: usize) {
        self.sched.fibers[f].parked = None;
        self.sched.ready.push_back(f);
    }

    fn pop_ready(&mut self) -> Option<usize> {
        let n = self.sched.ready.len();
        if n == 0 {
            return None;
        }
        match self.sched.random(n) {
            Some(i) => self.sched.ready.remove(i),
            None => self.sched.ready.pop_front(),
        }
    }

    /// Wake the sleepers whose time came, and fire the timers due.
    fn wake_due(&mut self) {
        let now = self.now();
        for f in 0..self.sched.fibers.len() {
            if let Some(Park::Sleep(at)) = self.sched.fibers[f].parked
                && at <= now
            {
                self.make_ready(f);
            }
        }
        let mut k = 0;
        while k < self.sched.timers.len() {
            if self.sched.timers[k].at <= now {
                let t = self.sched.timers.remove(k);
                self.cancel_fiber(t.fiber, t.id);
            } else {
                k += 1;
            }
        }
    }

    /// The next time something is due, if anything waits for one.
    fn next_due(&self) -> Option<u64> {
        let sleeps = self.sched.fibers.iter().filter_map(|f| match f.parked {
            Some(Park::Sleep(at)) => Some(at),
            _ => None,
        });
        sleeps.chain(self.sched.timers.iter().map(|t| t.at)).min()
    }

    fn cancel_fiber(&mut self, f: usize, reason: u64) {
        let outside = reason == CANCELLED || reason == SIBLING_FAILED || reason < self.sched.fibers[f].shield_from;
        self.cancel_from(f, reason, outside);
    }

    /// Cancel `f`; from `outside` it waits while `f` is shielded.
    fn cancel_from(&mut self, f: usize, reason: u64, outside: bool) {
        let fb = &mut self.sched.fibers[f];
        if fb.done {
            return;
        }
        if fb.shield > 0 && outside {
            add_reason(&mut fb.held, reason);
            return;
        }
        let mut seen = (fb.cancel, fb.queued_cancel);
        add_reason(&mut seen, reason);
        (fb.cancel, fb.queued_cancel) = seen;
        match fb.parked {
            None | Some(Park::None) | Some(Park::Lock) => {}
            Some(Park::Sleep(_)) => self.make_ready(f),
            Some(Park::Wait(target)) => {
                self.sched.fibers[target].waiter = None;
                self.make_ready(f);
            }
            Some(Park::Join(target)) => self.cancel_fiber(target, CANCELLED),
            Some(Park::Condition(obj)) => {
                // Back to waiting for the lock: it fails once it holds it.
                // A fiber that a change already moved to the lock's queue,
                // or that holds the lock, is there already: queueing it
                // twice would hand it the lock a second time later.
                self.sched.fibers[f].parked = Some(Park::Lock);
                let m = self.sched.monitors.entry(obj).or_default();
                if m.waiting.contains(&f) {
                    m.waiting.retain(|&w| w != f);
                    m.queue.push_back(f);
                    if m.owner.is_none() {
                        self.hand_over(obj);
                    }
                }
            }
        }
    }

    /// The current fiber's cancellation, as a failure, if it is cancelled.
    fn cancelled(&mut self) -> Result<Option<u64>, Raise> {
        self.wake_due();
        let reason = self.sched.fibers[self.sched.cur].cancel;
        if reason == 0 {
            return Ok(None);
        }
        if reason == TASK_FAILED {
            // Raised once, like any failure (chapter 11.3).
            self.sched.fibers[self.sched.cur].cancel = 0;
            let f = self.sched.fibers[self.sched.cur].first_failure();
            if f != 0 {
                self.retain(f)?;
                return Ok(Some(f));
            }
        }
        let message: &[u8] = if reason >= TASK_FAILED { b"cancelled" } else { b"timed out" };
        let f = self.new_failure(message, None)?;
        self.store(f + 40, MTy::I64, reason)?;
        Ok(Some(f))
    }

    fn fail_if_cancelled(&mut self) -> Result<(), Raise> {
        match self.cancelled()? {
            Some(f) => Err(Raise::Failure(f)),
            None => Ok(()),
        }
    }

    /// Stop the current fiber, which something else makes ready again,
    /// and run the next one; returns once this fiber runs again.
    fn park(&mut self) -> Result<(), Raise> {
        loop {
            self.wake_due();
            if let Some(n) = self.pop_ready() {
                return self.switch_to(n);
            }
            if let Some(t) = self.next_due() {
                let now = self.now();
                self.sched.skip += t.saturating_sub(now);
                continue;
            }
            return self.deadlock();
        }
    }

    fn deadlock<T>(&mut self) -> Result<T, Raise> {
        self.out.stderr.extend_from_slice(b"failure: deadlock: every fiber is waiting, and nothing can wake one\n");
        Err(Raise::Exit(FAILURE_STATUS))
    }

    fn save(&mut self, me: usize) {
        let f = &mut self.sched.fibers[me];
        f.stack = std::mem::take(&mut self.stack);
        f.dying = std::mem::take(&mut self.dying);
        f.dying_busy = self.dying_busy;
        f.closing = self.closing;
        f.cycles = std::mem::take(&mut self.cycles);
    }

    fn restore(&mut self, me: usize) {
        self.sched.cur = me;
        let f = &mut self.sched.fibers[me];
        self.stack = std::mem::take(&mut f.stack);
        self.dying = std::mem::take(&mut f.dying);
        self.dying_busy = f.dying_busy;
        self.closing = f.closing;
        self.cycles = std::mem::take(&mut f.cycles);
    }

    fn switch_to(&mut self, n: usize) -> Result<(), Raise> {
        let me = self.sched.cur;
        if n == me {
            return Ok(());
        }
        self.counted.switches += 1;
        self.save(me);
        let baton = self.sched.baton.clone();
        give(&baton, n, (self as *mut Self).cast());
        wait_for(&baton, me, (self as *mut Self).cast());
        self.restore(me);
        self.after_resume(me)
    }

    fn after_resume(&mut self, me: usize) -> Result<(), Raise> {
        if self.sched.stopping {
            return Err(Raise::Stop);
        }
        if me == 0 {
            match self.sched.end.take() {
                Some(End::Exit(s)) => return Err(Raise::Exit(s)),
                Some(End::Error(e)) => return Err(Raise::Error(e)),
                None => {}
            }
        }
        Ok(())
    }

    // ------------------------------------------------------- operations

    pub(crate) fn fiber_start(&mut self, entry: u64, arg: u64, owned: bool) -> Result<u64, Raise> {
        self.join_ended();
        if self.sched.live >= MAX_FIBERS {
            return Err(Raise::Error(Error::Unsupported(format!(
                "more than {MAX_FIBERS} fibers at once: the interpreter gives each fiber a thread of its own; \
                 build the program to run more"
            ))));
        }
        if let Some(n) = self.script.as_ref().map(|s| s.tasks)
            && n > 0
            && self.sched.live >= n
        {
            return Err(Raise::Error(Error::Limit("tasks")));
        }
        let id = self.sched.fibers.len();
        let me = self.sched.cur;
        let context = self.sched.fibers[me].context;
        self.retain(context)?;
        let (owner, owner_region) = if owned { (Some(me), self.sched.fibers[me].region) } else { (None, 0) };
        let in_cleanup = self.sched.fibers[me].shield > 0;
        self.sched.fibers.push(Fiber { context, owner, owner_region, in_cleanup, ..Fiber::default() });
        let shared = Shared((self as *mut Machine<'_>).cast::<Machine<'static>>());
        let thread = std::thread::Builder::new()
            .name(format!("dovy-fiber-{id}"))
            .stack_size(FIBER_STACK)
            .spawn(move || {
                let shared = shared;
                // SAFETY: the machine outlives every fiber thread (they are
                // joined before it goes), and is used only with the baton.
                let m = unsafe { &mut *shared.0 };
                fiber_main(m, id, entry, arg);
            })
            .map_err(|e| Raise::Error(Error::Unsupported(format!("a thread for a fiber: {e}"))))?;
        self.sched.fibers[id].thread = Some(thread);
        self.sched.live += 1;
        self.make_ready(id);
        Ok(handle(id))
    }

    /// `await` (cancellable) and joins: wait until fiber `f` has finished.
    pub(crate) fn fiber_wait(&mut self, h: u64, cancellable: bool) -> Result<(), Raise> {
        if cancellable {
            self.fail_if_cancelled()?;
        }
        let f = self.fiber_of(h)?;
        let me = self.sched.cur;
        if !self.sched.fibers[f].done {
            self.counted.task_waits += 1;
            self.sched.fibers[f].waiter = Some(me);
            self.sched.fibers[me].parked = Some(if cancellable { Park::Wait(f) } else { Park::None });
            self.park()?;
        }
        self.adopt(f)?;
        if cancellable {
            self.fail_if_cancelled()?;
        }
        Ok(())
    }

    /// Take over the candidates of the cycle collector of `f`, when it has
    /// finished: its objects belong to the current fiber now, which waits
    /// for a task here, where any code may run.
    fn adopt(&mut self, f: usize) -> Result<(), Raise> {
        if f == self.sched.cur || !self.sched.fibers[f].done {
            return Ok(());
        }
        let from = std::mem::take(&mut self.sched.fibers[f].cycles);
        self.cycles.roots.extend(from.roots);
        self.cycles.waiting |= from.waiting;
        if self.cycles.waiting || self.cycles.roots.len() >= self.cycles.limit {
            self.collect(true)?;
        }
        Ok(())
    }

    /// At the end of the program: the candidates that finished fibers
    /// left and no fiber took over.
    pub(crate) fn adopt_ended(&mut self) {
        for f in self.sched.fibers.iter_mut().filter(|f| f.done) {
            self.cycles.roots.append(&mut f.cycles.roots);
        }
    }

    /// The wait for a task at the end of the block holding it: as in the
    /// runtime's `task_end_wait`.
    pub(crate) fn task_end_wait(&mut self, h: u64) -> Result<(), Raise> {
        let me = self.sched.cur;
        let before = self.sched.fibers[me].cancel;
        if h != 0 {
            let f = self.fiber_of(h)?;
            if !self.sched.fibers[f].done {
                self.counted.task_waits += 1;
                self.sched.fibers[f].waiter = Some(me);
                self.sched.fibers[me].parked = Some(Park::Join(f));
                if before != 0 {
                    self.cancel_fiber(f, CANCELLED);
                }
                self.park()?;
            }
            self.adopt(f)?;
        }
        let now = self.sched.fibers[me].cancel;
        if now == TASK_FAILED || (now != 0 && before == 0) {
            return self.fail_if_cancelled();
        }
        Ok(())
    }

    pub(crate) fn fiber_join(&mut self, h: u64) -> Result<(), Raise> {
        if h == 0 {
            return Ok(());
        }
        let me = &self.sched.fibers[self.sched.cur];
        if me.failing {
            let f = self.fiber_of(h)?;
            self.cancel_fiber(f, CANCELLED);
        }
        self.fiber_wait(h, false)?;
        let f = self.fiber_of(h)?;
        if let Some(t) = self.sched.fibers[f].thread.take() {
            // It gave the baton away as its last step.
            t.join().map_err(|_| Raise::Error(Error::Fault("a fiber's thread panicked".into())))?;
        }
        Ok(())
    }

    pub(crate) fn sleep(&mut self, nanos: i64) -> Result<(), Raise> {
        self.fail_if_cancelled()?;
        let me = self.sched.cur;
        if nanos <= 0 {
            self.make_ready(me);
        } else {
            self.sched.fibers[me].parked = Some(Park::Sleep(self.now().saturating_add(nanos as u64)));
        }
        self.park()?;
        self.fail_if_cancelled()
    }

    /// Before a test clock moves (chapter 19.7): let the other fibers run
    /// until each of them waits. The runtime looks at the clock's own
    /// fibers; here one program or test runs at a time.
    pub(crate) fn clock_settle(&mut self) -> Result<(), Raise> {
        let me = self.sched.cur;
        let until = self.now().saturating_add(SETTLE_NANOS);
        self.sched.fibers[me].settles = true;
        while self.sched.ready.iter().any(|&f| !self.sched.fibers[f].settles) && self.now() < until {
            self.make_ready(me);
            self.park()?;
        }
        self.sched.fibers[me].settles = false;
        Ok(())
    }

    pub(crate) fn check_cancelled(&mut self) -> Result<(), Raise> {
        self.fail_if_cancelled()
    }

    /// A preemption poll: in the fixed order, yield every `SLICE` polls;
    /// with a seed, after a random number of polls, `GAP` on average.
    /// Inside `deterministic { }` polls do not yield, as on the runtime's
    /// simulation carrier: fibers switch where they wait, so the work done
    /// once per process does not change the schedule of a replay.
    pub(crate) fn poll(&mut self) -> Result<(), Raise> {
        if self.sched.sim_skip.is_some() {
            return Ok(());
        }
        if self.sched.polls > 0 {
            self.sched.polls -= 1;
            return Ok(());
        }
        self.sched.polls = match self.sched.random(2 * GAP as usize) {
            Some(r) => r as u64,
            None => SLICE - 1,
        };
        self.wake_due();
        if !self.sched.ready.is_empty() {
            let me = self.sched.cur;
            self.make_ready(me);
            self.park()?;
        }
        Ok(())
    }

    /// A task's function failed with `f` (borrowed): as in the runtime.
    pub(crate) fn task_failed(&mut self, f: u64) -> Result<(), Raise> {
        if self.load(f + 40, MTy::I64)? != 0 {
            return Ok(());
        }
        let me = self.sched.cur;
        let Some(o) = self.sched.fibers[me].owner else { return Ok(()) };
        let in_cleanup = self.sched.fibers[me].in_cleanup;
        let inside = usize::from(in_cleanup);
        let first = self.sched.fibers[o].task_failure[inside];
        if first != 0 {
            if first != f {
                self.attach_failure(first, f)?;
            }
            return Ok(());
        }
        self.retain(f)?;
        self.owned_failures.insert(f);
        let region = self.sched.fibers[me].owner_region;
        self.sched.fibers[o].task_failure[inside] = f;
        self.sched.fibers[o].task_failure_region[inside] = region;
        for t in 0..self.sched.fibers.len() {
            let fb = &self.sched.fibers[t];
            let same = fb.owner == Some(o) && fb.in_cleanup == in_cleanup;
            if t != me && same && !fb.done && fb.owner_region >= region {
                self.cancel_fiber(t, SIBLING_FAILED);
            }
        }
        self.cancel_from(o, TASK_FAILED, !in_cleanup);
        Ok(())
    }

    /// What `await` gives for a task's failure `f` (owned): the first
    /// failure of the current fiber's tasks if a sibling's failure
    /// cancelled this one.
    pub(crate) fn seen_by_owner(&mut self, f: u64) -> Result<u64, Raise> {
        if f == 0 {
            return Ok(f);
        }
        let me = self.sched.cur;
        let first = self.sched.fibers[me].first_failure();
        let sibling = self.load(f + 40, MTy::I64)? == SIBLING_FAILED;
        if first != 0 && (f == first || sibling) && self.sched.fibers[me].cancel == TASK_FAILED {
            self.sched.fibers[me].cancel = 0;
        }
        if !sibling || first == 0 {
            return Ok(f);
        }
        self.retain(first)?;
        self.release(f)?;
        Ok(first)
    }

    /// The current fiber's function returned: the first failure of its
    /// tasks, kept for their later failures to attach to, goes (as the
    /// runtime's `drop_task_failure`).
    pub(crate) fn drop_task_failure(&mut self) -> Result<(), Raise> {
        for f in std::mem::take(&mut self.sched.fibers[self.sched.cur].task_failure) {
            if f != 0 {
                self.release(f)?;
            }
        }
        Ok(())
    }

    /// As the runtime's `dovy_rt_tasks_failing`: whether the tasks let go
    /// of are cancelled, from now on; what it was.
    pub(crate) fn tasks_failing(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.sched.fibers[self.sched.cur].failing, on)
    }

    /// As the runtime's `shield`: enter or leave a `close()` that a
    /// cancellation from outside waits for.
    pub(crate) fn shield(&mut self, on: bool) -> Result<(), Raise> {
        let from = self.sched.next_timer;
        let me = self.sched.cur;
        if !on && self.sched.fibers[me].shield == 1 {
            self.end_cleanup(me)?;
        }
        let fb = &mut self.sched.fibers[me];
        if on {
            if fb.shield == 0 {
                fb.held = (std::mem::take(&mut fb.cancel), std::mem::take(&mut fb.queued_cancel));
                fb.shield_from = from;
            }
            fb.shield += 1;
        } else if fb.shield > 0 {
            fb.shield -= 1;
            if fb.shield == 0 {
                // Those held back come first, then what came inside.
                let mut all = std::mem::take(&mut fb.held);
                add_reason(&mut all, fb.cancel);
                add_reason(&mut all, fb.queued_cancel);
                (fb.cancel, fb.queued_cancel) = all;
            }
        }
        Ok(())
    }

    /// The outermost `close()` ends: the failure of its tasks goes, or is
    /// the surrounding block's when the cleanup did not see it.
    fn end_cleanup(&mut self, me: usize) -> Result<(), Raise> {
        let fb = &mut self.sched.fibers[me];
        let f = std::mem::take(&mut fb.task_failure[1]);
        if f == 0 {
            return Ok(());
        }
        if fb.cancel == TASK_FAILED {
            let first = fb.task_failure[0];
            if first == 0 {
                fb.task_failure[0] = f;
                fb.task_failure_region[0] = fb.task_failure_region[1];
                return Ok(());
            }
            fb.cancel = std::mem::take(&mut fb.queued_cancel);
            self.attach_failure(first, f)?;
        }
        self.release(f)?;
        Ok(())
    }

    pub(crate) fn catch_enter(&mut self) -> u64 {
        let fb = &mut self.sched.fibers[self.sched.cur];
        let outer = fb.region;
        fb.regions += 1;
        fb.region = fb.regions;
        outer
    }

    pub(crate) fn catch_leave(&mut self, outer: u64) -> Result<(), Raise> {
        let fb = &mut self.sched.fibers[self.sched.cur];
        let inner = fb.region;
        fb.region = outer;
        let at = usize::from(fb.shield > 0);
        let f = fb.task_failure[at];
        if f != 0 && fb.task_failure_region[at] >= inner {
            fb.task_failure[at] = 0;
            if fb.cancel == TASK_FAILED {
                fb.cancel = 0;
            }
            self.release(f)?;
        }
        Ok(())
    }

    pub(crate) fn task_cancel(&mut self, task: u64, at: u64) -> Result<(), Raise> {
        if task == 0 {
            return Ok(());
        }
        let h = self.load(task + at, MTy::Ptr)?;
        if h == 0 {
            return Ok(());
        }
        let f = self.fiber_of(h)?;
        self.cancel_fiber(f, CANCELLED);
        Ok(())
    }

    pub(crate) fn timeout_arm(&mut self, nanos: i64) -> u64 {
        let id = self.sched.next_timer;
        self.sched.next_timer += 1;
        let at = self.now().saturating_add(nanos.max(0) as u64);
        let fiber = self.sched.cur;
        self.sched.timers.push(Timer { fiber, at, id });
        id
    }

    /// Fire the timeout `id` now, whichever fiber armed it.
    pub(crate) fn timeout_fire(&mut self, id: u64) {
        if let Some(k) = self.sched.timers.iter().position(|t| t.id == id) {
            let t = self.sched.timers.remove(k);
            self.cancel_fiber(t.fiber, t.id);
        }
    }

    pub(crate) fn timeout_disarm(&mut self, id: u64) {
        self.sched.timers.retain(|t| t.id != id);
        let me = self.sched.cur;
        let fb = &mut self.sched.fibers[me];
        if fb.cancel == id {
            fb.cancel = std::mem::take(&mut fb.queued_cancel);
        } else if fb.queued_cancel == id {
            fb.queued_cancel = 0;
        }
    }

    // ------------------------------------------------------------ locks

    fn hand_over(&mut self, obj: u64) {
        let m = self.sched.monitors.entry(obj).or_default();
        match m.queue.pop_front() {
            Some(f) => {
                m.owner = Some(f);
                m.depth = self.sched.fibers[f].depth;
                self.make_ready(f);
            }
            None => {
                m.owner = None;
                m.depth = 0;
            }
        }
    }

    pub(crate) fn monitor_enter(&mut self, obj: u64) -> Result<(), Raise> {
        let me = self.sched.cur;
        let m = self.sched.monitors.entry(obj).or_default();
        match m.owner {
            None => {
                m.owner = Some(me);
                m.depth = 1;
            }
            Some(o) if o == me => {
                m.depth += 1;
                return Ok(());
            }
            Some(_) => {
                m.queue.push_back(me);
                self.sched.fibers[me].depth = 1;
                self.sched.fibers[me].parked = Some(Park::Lock);
                // `hand_over` makes this fiber the owner before it runs.
                self.park()?;
            }
        }
        self.sched.fibers[me].locks += 1;
        Ok(())
    }

    pub(crate) fn monitor_exit(&mut self, obj: u64) -> Result<(), Raise> {
        let me = self.sched.cur;
        let m = self.sched.monitors.entry(obj).or_default();
        if m.owner != Some(me) || m.depth == 0 {
            return fault(format!("giving back the lock of {obj:#x}, which this fiber does not hold"));
        }
        m.depth -= 1;
        if m.depth == 0 {
            let waiting = std::mem::take(&mut m.waiting);
            m.queue.extend(waiting);
            self.hand_over(obj);
            self.unlocked()?;
        }
        Ok(())
    }

    /// Whether the object at `obj` is a channel, by its drop function's
    /// name, as the runtime tells.
    fn is_channel(&self, obj: u64) -> Result<bool, Raise> {
        let info = self.info(obj)?;
        if info == 0 {
            return Ok(false);
        }
        let drop = self.load(info, MTy::Ptr)?;
        Ok(drop != 0 && self.p.functions[self.func_of(drop)?.0 as usize].name.starts_with("drop ChannelWaits<"))
    }

    pub(crate) fn monitor_wait(&mut self, obj: u64, again: bool) -> Result<(), Raise> {
        self.fail_if_cancelled()?;
        let me = self.sched.cur;
        let m = self.sched.monitors.entry(obj).or_default();
        if m.owner != Some(me) {
            return fault(format!("`waitUntil` on {obj:#x} without its lock"));
        }
        self.sched.fibers[me].depth = m.depth;
        // The fibers already waiting check their conditions again, as
        // when a method returns: this one may have changed the object,
        // unless it only checked its condition again.
        if !again {
            let waiting = std::mem::take(&mut m.waiting);
            m.queue.extend(waiting);
        }
        m.waiting.push(me);
        self.sched.fibers[me].parked = Some(Park::Condition(obj));
        if self.is_channel(obj)? {
            self.counted.channel_waits += 1;
        } else {
            self.counted.other_waits += 1;
        }
        self.hand_over(obj);
        self.park()?;
        self.fail_if_cancelled()
    }

    // -------------------------------------------------------- lazy let

    /// Whether the text at `at`, which ends with a zero, is `want`.
    fn named(&self, at: u64, want: &[u8]) -> Result<bool, Raise> {
        for (i, w) in want.iter().chain(&[0]).enumerate() {
            if self.load(at + i as u64, MTy::I8)? as u8 != *w {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the caller computes the cell; parks while another fiber
    /// does.
    pub(crate) fn once_begin(&mut self, cell: u64, name: u64) -> Result<bool, Raise> {
        // A name that starts with a 1 is of a value that may hold a task.
        let holds = self.load(name, MTy::I8)? as u8 == 1;
        let name = name + u64::from(holds);
        loop {
            match self.load(cell, MTy::I64)? {
                0 => {
                    if holds {
                        self.once_tasks.insert(cell);
                    }
                    if self.named(name, ROOT_SCOPE_NAME)? {
                        self.root_scope = Some(cell);
                    }
                    self.store(cell, MTy::I64, 1)?;
                    self.sched.onces.insert(cell, (self.sched.cur, Vec::new()));
                    self.onces.push(cell);
                    let me = self.sched.cur;
                    self.sched.fibers[me].locks += 1;
                    return Ok(true);
                }
                1 => {
                    let me = self.sched.cur;
                    let owner = self.sched.onces.get(&cell).map_or(me, |e| e.0);
                    if owner == me {
                        let mut text = b"failure: `".to_vec();
                        let mut at = name;
                        loop {
                            let b = self.load(at, MTy::I8)? as u8;
                            if b == 0 {
                                break;
                            }
                            text.push(b);
                            at += 1;
                        }
                        text.extend_from_slice(
                            b"` is read while its `lazy let` is computed: its initializer depends on itself\n",
                        );
                        self.out.stderr.extend_from_slice(&text);
                        return Err(Raise::Exit(FAILURE_STATUS));
                    }
                    self.sched.onces.entry(cell).or_insert((owner, Vec::new())).1.push(me);
                    self.sched.fibers[me].parked = Some(Park::Lock);
                    self.park()?;
                }
                _ => return Ok(false),
            }
        }
    }

    pub(crate) fn once_finish(&mut self, cell: u64) -> Result<(), Raise> {
        if let Some((_, waiting)) = self.sched.onces.remove(&cell) {
            for f in waiting {
                self.make_ready(f);
            }
        }
        self.unlocked()
    }

    /// The fiber has given back a lock.
    fn unlocked(&mut self) -> Result<(), Raise> {
        let f = &mut self.sched.fibers[self.sched.cur];
        f.locks -= 1;
        if f.locks > 0 {
            return Ok(());
        }
        let later = std::mem::take(&mut f.later);
        self.retired.extend(later);
        self.flush_retired()
    }

    /// Join the threads of done fibers that have finished, so that their
    /// stacks go.
    fn join_ended(&mut self) {
        let mut i = 0;
        while i < self.sched.ended.len() {
            let id = self.sched.ended[i];
            let finished = self.sched.fibers[id].thread.as_ref().is_none_or(|t| t.is_finished());
            if finished {
                if let Some(t) = self.sched.fibers[id].thread.take() {
                    let _ = t.join();
                }
                self.sched.ended.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    // --------------------------------------------------------- the end

    /// After `main`: stop every fiber still running, one at a time, and
    /// join their threads.
    pub(crate) fn stop_fibers(&mut self) {
        self.sched.stopping = true;
        let baton = self.sched.baton.clone();
        self.save(0);
        for id in 1..self.sched.fibers.len() {
            let Some(t) = self.sched.fibers[id].thread.take() else { continue };
            if !t.is_finished() && !self.sched.fibers[id].done {
                give(&baton, id, (self as *mut Self).cast());
                wait_for(&baton, 0, (self as *mut Self).cast());
            }
            let _ = t.join();
        }
        self.restore(0);
    }
}

/// A fiber's thread: wait for the baton, run the entry, and hand the
/// baton on for good.
fn fiber_main(m: &mut Machine<'static>, id: usize, entry: u64, arg: u64) {
    let baton = m.sched.baton.clone();
    wait_for(&baton, id, (m as *mut Machine<'static>).cast());
    m.restore(id);
    let result = if m.sched.stopping {
        Err(Raise::Stop)
    } else {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.call_addr_c(entry, &[arg])?;
            m.drop_task_failure()?;
            let context = std::mem::take(&mut m.sched.fibers[id].context);
            m.release(context)?;
            let scope = std::mem::take(&mut m.sched.fibers[id].scope);
            m.release(scope)
        }))
        .unwrap_or_else(|_| Err(Raise::Error(Error::Fault("the interpreter panicked in a fiber".into()))))
    };
    let end = match result {
        Ok(_) => None,
        Err(Raise::Stop) => {
            give(&baton, 0, (m as *mut Machine<'static>).cast());
            return;
        }
        Err(Raise::Exit(s)) => Some(End::Exit(s)),
        Err(Raise::Error(e)) => Some(End::Error(e)),
        Err(Raise::Failure(_)) => Some(End::Error(Error::Fault("a failure left a fiber's entry".into()))),
    };
    m.sched.fibers[id].done = true;
    m.sched.fibers[id].parked = None;
    m.sched.live -= 1;
    m.sched.ended.push(id);
    if let Some(w) = m.sched.fibers[id].waiter.take() {
        m.make_ready(w);
    }
    m.save(id);
    if let Some(end) = end {
        m.sched.end = Some(end);
        give(&baton, 0, (m as *mut Machine<'static>).cast());
        return;
    }
    loop {
        m.wake_due();
        if let Some(n) = m.pop_ready() {
            m.sched.cur = n;
            give(&baton, n, (m as *mut Machine<'static>).cast());
            return;
        }
        if let Some(t) = m.next_due() {
            let now = m.now();
            m.sched.skip += t.saturating_sub(now);
            continue;
        }
        let _ = m.deadlock::<()>();
        m.sched.end = Some(End::Exit(FAILURE_STATUS));
        give(&baton, 0, (m as *mut Machine<'static>).cast());
        return;
    }
}
