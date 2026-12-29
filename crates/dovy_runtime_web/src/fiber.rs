// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fibers in a page (chapters 11 and 23.5), with the meaning they have in
//! the native runtime (`dovy_runtime`: `fiber.rs`), on the page's one
//! thread.
//!
//! A fiber runs until it parks. WebAssembly has no way to leave a call and
//! come back to it by itself: the engine's JavaScript Promise Integration
//! does it, so `park` calls a function of the page that gives a promise,
//! and the engine goes on with the fiber when the promise is kept. Each
//! fiber has its own stack in linear memory for what its frames keep
//! there.
//!
//! Under WASI the compiler rewrites a program that starts tasks, so that its
//! functions can be left and entered again (`turns.rs`), and `wasi.rs` runs
//! the fibers in turn.
//!
//! In an engine without JavaScript Promise Integration, and inside a
//! function that C code or a host called, a fiber cannot leave the stack.
//! One that has to wait runs the tasks that did not start yet on top of
//! itself, each until it is done or waits in turn, and under WASI stops the
//! program until the next sleep is over. That serves an `await`, a producer
//! that fills a channel, a lock and `sleep`; two fibers that take turns are
//! out of its reach, and the wait fails with a message that says so.

use crate::{W, fail, heap, host, rc};
use alloc::boxed::Box;
#[cfg(target_arch = "wasm32")]
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::ptr::null_mut;

/// Why a fiber is cancelled: a timeout's number, or one of these.
pub const CANCELLED: u64 = u64::MAX;
pub const SIBLING_FAILED: u64 = u64::MAX - 1;
pub const TASK_FAILED: u64 = u64::MAX - 2;

/// The bytes of a task's stack in linear memory, and of the stack of
/// `main` and of what the page calls. Only what a frame gives the address
/// of is there; the calls themselves are on the engine's stack.
#[cfg(target_arch = "wasm32")]
const TASK_STACK: usize = 256 << 10;
#[cfg(target_arch = "wasm32")]
const CALL_STACK: usize = 1 << 20;
// On a microcontroller the calls are there too; `main` has the stack the
// linker's script gives.
#[cfg(not(target_arch = "wasm32"))]
unsafe extern "C" {
    /// The bytes of a task's stack, as the address of a symbol: a multiple
    /// of 2 KB, `task-stack` of `dovy.toml` (chapter 23.8).
    static __task_stack: u8;
}
/// The stacks kept for the next tasks.
const SPARES: usize = if cfg!(target_arch = "wasm32") { 8 } else { 2 };
/// What the lowest word of a stack holds while nothing overflowed it.
const CANARY: u64 = 0x5afe_57ac_c0de_d00d;

#[derive(Clone, Copy, PartialEq)]
enum Park {
    None,
    Sleep(u64),
    /// Until the fiber is done; `true` for the wait at the end of a block,
    /// which a cancellation does not end.
    Wait(*mut Fiber, bool),
    /// In `waitUntil` on an object.
    Condition(*mut Monitor),
    /// For the lock of an object, or a `lazy let`.
    Lock,
    /// For an interrupt line of a microcontroller.
    #[cfg(not(target_arch = "wasm32"))]
    Line,
    /// For what the host of a component says is ready.
    #[cfg(target_os = "wasi")]
    Host,
}

pub struct Fiber {
    entry: Option<extern "C" fn(W)>,
    arg: W,
    stack: usize,
    stack_size: usize,
    /// Its stack pointer while it is parked, on a microcontroller and
    /// under WASI.
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    saved: usize,
    /// Under WASI, whether it left the stack, and where the locals of the
    /// functions it left end.
    #[cfg(target_os = "wasi")]
    left: bool,
    #[cfg(target_os = "wasi")]
    frames: usize,
    started: bool,
    done: bool,
    /// How many times it waited for the lock it waits for now.
    lost: u32,
    parked: Park,
    waiter: *mut Fiber,
    /// Blocks being destroyed (chapter 10.12).
    pub dying: Vec<W>,
    pub destroying: bool,
    pub closing: u32,
    context: W,
    scope: W,
    /// The cancellation it fails with at its next parking point, one that
    /// follows when a timeout's is over, and those held back while it
    /// closes an object.
    cancel: u64,
    queued: u64,
    /// Both are a reason and the one that follows it.
    held: (u64, u64),
    /// How many locks it holds, each counted once, with the `lazy let`s
    /// it computes.
    locks: u32,
    /// How many C functions it is inside of.
    in_c: u32,
    /// What a lock-free collection let go of while it held one.
    later: Vec<W>,
    shield: u32,
    shield_from: u64,
    /// As in the native runtime: `shield` plus 1 while a handler lets go
    /// of a value that may hold tasks, else 0.
    failing: i64,
    /// The fiber whose call started this one as a task, in which catch
    /// region, and the tasks it started itself.
    owner: *mut Fiber,
    owner_region: u64,
    /// As in the native runtime: started by a `close()` its owner was in.
    in_cleanup: bool,
    tasks: Vec<*mut Fiber>,
    /// At 1, that of the tasks started inside a `close()`.
    task_failure: [W; 2],
    task_failure_region: [u64; 2],
    region: u64,
    regions: u64,
    pub c_strings: Vec<W>,
    pub fs_status: i64,
    pub err_sites: Vec<W>,
}

impl Fiber {
    const fn new() -> Fiber {
        Fiber {
            entry: None,
            arg: 0,
            stack: 0,
            stack_size: 0,
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            saved: 0,
            #[cfg(target_os = "wasi")]
            left: false,
            #[cfg(target_os = "wasi")]
            frames: 0,
            started: true,
            done: false,
            lost: 0,
            parked: Park::None,
            waiter: null_mut(),
            dying: Vec::new(),
            destroying: false,
            closing: 0,
            context: 0,
            scope: 0,
            cancel: 0,
            queued: 0,
            held: (0, 0),
            locks: 0,
            in_c: 0,
            later: Vec::new(),
            shield: 0,
            shield_from: 0,
            failing: 0,
            owner: null_mut(),
            owner_region: 0,
            in_cleanup: false,
            tasks: Vec::new(),
            task_failure: [0; 2],
            task_failure_region: [0; 2],
            region: 0,
            regions: 0,
            c_strings: Vec::new(),
            fs_status: 0,
            err_sites: Vec::new(),
        }
    }
}

/// What runs outside any fiber: code the page calls that does not park.
#[cfg(target_arch = "wasm32")]
static mut PAGE: Fiber = Fiber::new();
/// Zeros until `ready`: what it starts with would be 200 bytes of the flash.
#[cfg(not(target_arch = "wasm32"))]
static mut PAGE: core::mem::MaybeUninit<Fiber> = core::mem::MaybeUninit::zeroed();

/// On a microcontroller, before anything else runs.
#[cfg(not(target_arch = "wasm32"))]
pub fn ready() {
    // SAFETY: nothing else runs yet.
    unsafe { (&raw mut PAGE).cast::<Fiber>().write(Fiber::new()) };
}

static mut CURRENT: *mut Fiber = null_mut();
/// Fibers asleep, and timeouts: the fiber, when, and the number.
static mut SLEEPERS: Vec<*mut Fiber> = Vec::new();
static mut TIMERS: Vec<(*mut Fiber, u64, u64)> = Vec::new();
static mut NEXT_TIMER: u64 = 1;
static mut SPARE: [usize; SPARES] = [0; SPARES];

fn me() -> *mut Fiber {
    // SAFETY: one thread.
    unsafe { if CURRENT.is_null() { (&raw mut PAGE).cast() } else { CURRENT } }
}

/// Where the stack pointer of the fiber `f` is kept while it is parked.
#[cfg(not(target_arch = "wasm32"))]
pub unsafe fn saved(f: usize) -> *mut usize {
    // SAFETY: guaranteed by the caller: a live fiber.
    unsafe { &raw mut (*(f as *mut Fiber)).saved }
}

/// The start of the stack of the fiber `f`, 0 for the linker's.
#[cfg(not(target_arch = "wasm32"))]
pub unsafe fn stack_of(f: usize) -> usize {
    // SAFETY: as above.
    unsafe { (*(f as *const Fiber)).stack }
}

/// The fiber of `main`, which has the linker's stack.
#[cfg(target_os = "wasi")]
pub fn main_fiber() -> *mut Fiber {
    // SAFETY: one thread, before anything else runs.
    unsafe {
        CURRENT = &raw mut PAGE;
        SINCE = host::now();
        CURRENT
    }
}

/// What the fiber `f` runs: a task's entry, or nothing for `main`.
#[cfg(target_os = "wasi")]
pub fn entry_of(f: *mut Fiber) -> Option<extern "C" fn(*mut Fiber)> {
    // SAFETY: a live fiber.
    unsafe { (*f).entry }.map(|_| dovy_web_run as extern "C" fn(*mut Fiber))
}

/// Where the fiber `f` goes on, if it left the stack: its stack pointer,
/// and where the locals of its functions end. It is on the stack again.
#[cfg(target_os = "wasi")]
pub unsafe fn back_at(f: *mut Fiber) -> Option<(usize, usize)> {
    // SAFETY: guaranteed by the caller: a live fiber.
    let f = unsafe { &mut *f };
    core::mem::take(&mut f.left).then_some((f.saved, f.frames))
}

/// The stack pointer the new fiber `f` starts with, 0 for the one there
/// is, and where the locals of its functions will be: after the word that
/// says its stack did not overflow.
#[cfg(target_os = "wasi")]
pub unsafe fn fresh_at(f: *mut Fiber) -> (usize, usize) {
    // SAFETY: as above.
    let f = unsafe { &*f };
    if f.stack == 0 { (0, 16) } else { (f.stack + f.stack_size, f.stack + 16) }
}

/// The fiber `f` left the stack, with this stack pointer, the locals of its
/// functions ending at `frames`.
#[cfg(target_os = "wasi")]
pub unsafe fn left_at(f: *mut Fiber, saved: usize, frames: usize) {
    if frames > saved {
        overflow();
    }
    // SAFETY: as above.
    let f = unsafe { &mut *f };
    (f.left, f.saved, f.frames) = (true, saved, frames);
}

#[cfg(target_os = "wasi")]
pub fn is_left(f: *const Fiber) -> bool {
    // SAFETY: the callers' fiber lives.
    unsafe { (*f).left }
}

/// Whether the running fiber can leave the stack: not inside C code, whose
/// functions cannot, and not in a function its host calls by itself.
#[cfg(target_os = "wasi")]
pub fn may_leave() -> bool {
    // SAFETY: one thread.
    unsafe { !CURRENT.is_null() && (*CURRENT).in_c == 0 }
}

/// The running fiber.
pub fn current() -> &'static mut Fiber {
    // SAFETY: the running fiber lives until it is done.
    unsafe { &mut *me() }
}

fn sleepers() -> &'static mut Vec<*mut Fiber> {
    // SAFETY: one thread, and never held across a call that uses it.
    unsafe { &mut *(&raw mut SLEEPERS) }
}

fn timers() -> &'static mut Vec<(*mut Fiber, u64, u64)> {
    // SAFETY: as above.
    unsafe { &mut *(&raw mut TIMERS) }
}

// ----------------------------------------------------------------- parking

#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
const NO_PARK: &[u8] = b"this browser cannot wait inside a WebAssembly program: it needs JavaScript Promise Integration (Chrome 137 or Safari 27, or later)";
#[cfg(target_os = "wasi")]
const NO_PARK: &[u8] =
    b"a wait inside a function that C code or the host called: what it waits for is below it on the stack";
pub const DEADLOCK: &[u8] = b"deadlock: every fiber is waiting, and nothing can wake one";
#[cfg(not(target_arch = "wasm32"))]
const NO_PARK: &[u8] = b"a task cannot wait here";

/// Stop the running fiber until [`wake`]; the caller said in `parked`
/// what it waits for.
fn park() {
    let f = me();
    check_stack(f);
    if !host::can_park() {
        if !nest(f) {
            fail::fail_plain(NO_PARK);
        }
        return;
    }
    // SAFETY: `f` lives while it is parked.
    unsafe {
        while (*f).parked != Park::None {
            host::park(f as usize);
            resumed(f);
        }
    }
}

/// Where `f` cannot leave the stack: run the others on top of it until it
/// is woken; false when nothing here can wake it.
fn nest(f: *mut Fiber) -> bool {
    // SAFETY: `f` is the running fiber, and lives below what it runs.
    unsafe {
        while (*f).parked != Park::None {
            dovy_web_tick();
            if (*f).parked == Park::None {
                break;
            }
            if let Some(&next) = fresh().iter().next() {
                run_here(next);
                continue;
            }
            // Those that left the stack go on from here; the time of `f`
            // itself may come as they do.
            #[cfg(target_os = "wasi")]
            if host::turn() || (*f).parked == Park::None || host::wait_host(next_due()) {
                continue;
            }
            match next_due() {
                Some(at) if host::SLEEPS => host::sleep_until(at),
                // Woken, but below `f` on the stack: it waits for `f`.
                _ if READY > 0 || !host::SLEEPS => return false,
                _ => fail::fail_plain(DEADLOCK),
            }
        }
    }
    #[cfg(target_os = "wasi")]
    host::forget(f as usize);
    resumed(f);
    true
}

/// The fibers that wait for what the host says is ready, a `pollable` each.
#[cfg(target_os = "wasi")]
pub fn waited_for() -> &'static mut Vec<(i32, *mut Fiber)> {
    static mut WAITED: Vec<(i32, *mut Fiber)> = Vec::new();
    // SAFETY: one thread, and never held across a call that uses it.
    unsafe { &mut *(&raw mut WAITED) }
}

/// Wait until the host says that `pollable` is ready; false when a
/// cancellation ended the wait.
#[cfg(target_os = "wasi")]
pub fn wait_for(pollable: i32) -> bool {
    let f = me();
    if current().cancel != 0 {
        return false;
    }
    waited_for().push((pollable, f));
    current().parked = Park::Host;
    park();
    current().cancel == 0
}

/// `pollable` is ready.
#[cfg(target_os = "wasi")]
pub fn ready(pollable: i32) {
    let Some(i) = waited_for().iter().position(|w| w.0 == pollable) else { return };
    let (_, f) = waited_for().remove(i);
    wake(f);
}

/// `f` goes on.
fn resumed(f: *mut Fiber) {
    // SAFETY: one thread.
    unsafe {
        CURRENT = f;
        READY -= 1;
        SINCE = host::now();
    }
}

// ---------------------------------------------------------------- giving way

/// Whether another fiber may be waiting to run: compiled loops read it and
/// call [`dovy_rt_preempt_poll`], as on every target (chapter 21.8).
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static mut dovy_rt_preempt: u8 = 0;

/// Fibers woken that did not go on yet; since when the running one runs;
/// polls until it looks at the clock; and operations that no other fiber
/// may come in the middle of.
static mut READY: usize = 0;
static mut SINCE: u64 = 0;
static mut POLLS: u32 = 0;
static mut HELD: u32 = 0;
/// Fibers that wait for all the others to wait ([`dovy_rt_clock_group`]).
static mut SETTLING: usize = 0;
/// How long they wait for fibers that go on running.
const SETTLE_NANOS: u64 = 10_000_000_000;

/// How long a fiber runs while others wait.
const TURN: u64 = 2_000_000;
/// And one that holds a lock, about the time of a frame: every task that
/// starts meanwhile and wants the lock waits with a stack of its own, and
/// thousands may.
const LOCKED_TURN: u64 = 8 * TURN;

fn others_wait() {
    // SAFETY: one thread.
    unsafe { dovy_rt_preempt = 1 };
}

pub fn hold(on: bool) {
    // SAFETY: one thread.
    unsafe { HELD = if on { HELD + 1 } else { HELD - 1 } };
    if !on {
        release_retired();
    }
}

/// The blocks a lock-free collection let go of, not released yet.
static mut RETIRED: Vec<W> = Vec::new();

/// Let go of `block`, once the fiber holds no lock and is inside no
/// operation of a lock-free collection: what it holds may take any lock in
/// its `close()`.
pub fn retire(block: W) {
    if current().locks > 0 {
        current().later.push(block);
        return;
    }
    // SAFETY: one thread.
    unsafe { (*(&raw mut RETIRED)).push(block) };
    release_retired();
}

fn release_retired() {
    // SAFETY: one thread; a release may retire more.
    unsafe {
        while HELD == 0 && (CURRENT.is_null() || (*CURRENT).locks == 0) {
            let Some(block) = (*(&raw mut RETIRED)).pop() else { return };
            crate::rc::dovy_rt_release(block);
        }
    }
}

/// The running fiber has given back a lock.
fn unlocked() {
    current().locks -= 1;
    if current().locks == 0 && !current().later.is_empty() {
        // SAFETY: one thread.
        unsafe { (*(&raw mut RETIRED)).append(&mut current().later) };
        release_retired();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_preempt_poll() {
    #[cfg(not(target_arch = "wasm32"))]
    if !crate::host::may_wait() {
        return;
    }
    // SAFETY: one thread.
    unsafe {
        POLLS = POLLS.wrapping_add(1);
        if !POLLS.is_multiple_of(1024) || HELD > 0 || CURRENT.is_null() || (*CURRENT).in_c > 0 {
            return;
        }
        if !host::can_park() || host::now() < SINCE + if (*CURRENT).locks > 0 { LOCKED_TURN } else { TURN } {
            return;
        }
        // While a task runs the page waits as well: its events may call the
        // program, or end it, and no fiber stands for them here.
        let page = cfg!(target_arch = "wasm32") && (*CURRENT).entry.is_some();
        if !page && READY == 0 && fresh().is_empty() && sleepers().is_empty() && timers().is_empty() {
            dovy_rt_preempt = 0;
            return;
        }
    }
    give_way();
}

/// Let the others run, and the page handle its events.
fn give_way() {
    let f = me();
    check_stack(f);
    // SAFETY: one thread.
    unsafe { READY += 1 };
    host::wake(f as usize, true);
    host::park(f as usize);
    resumed(f);
}

/// Let `f` go on.
fn wake(f: *mut Fiber) {
    // SAFETY: a parked fiber lives.
    unsafe {
        (*f).parked = Park::None;
        READY += 1;
    }
    others_wait();
    host::wake(f as usize, false);
}

/// The running fiber calls C (`true`) or is back from it: Dovy code that C
/// calls meanwhile does not give way, for the C function may hold a lock.
pub fn in_c(on: bool) {
    // SAFETY: one thread.
    unsafe {
        if CURRENT.is_null() {
            return;
        }
        if on {
            (*CURRENT).in_c += 1;
        } else {
            (*CURRENT).in_c -= 1;
            check_stack(CURRENT);
        }
    }
}

fn check_stack(f: *mut Fiber) {
    // SAFETY: a live fiber; its stack starts with the word written when it
    // was made.
    unsafe {
        if (*f).stack != 0 && *((*f).stack as *const u64) != CANARY {
            overflow();
        }
    }
}

pub fn overflow() -> ! {
    host::write(2, b"failure: stack overflow\n");
    host::exit(crate::FAILURE_STATUS)
}

/// The failure of a sleep that cannot be made here, or 0.
fn unable() -> W {
    if host::can_park() || host::SLEEPS { 0 } else { fail::new_failure(NO_PARK) }
}

/// The failure of the running fiber if it is cancelled, or 0.
fn cancelled() -> W {
    let f = current();
    if f.cancel == 0 && !timers().is_empty() {
        // A fiber that does not park has its timeouts fire here.
        dovy_web_tick();
    }
    let reason = f.cancel;
    if reason == 0 {
        return 0;
    }
    if reason == TASK_FAILED {
        f.cancel = 0;
        let first = first_failure(f);
        if first != 0 {
            rc::dovy_rt_retain(first);
            return first;
        }
    }
    fail::cancellation(reason)
}

/// Whether cancellation `a` goes further than `b` (0: none): a scope's or
/// a task's over a timeout's, and an outer timeout over an inner one.
fn outranks(a: u64, b: u64) -> bool {
    let rank = |r: u64| match r {
        0 => 0,
        r if r >= TASK_FAILED => r,
        r => (1 << 62) - r.min(1 << 61),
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

fn cancel(at: *mut Fiber, reason: u64) {
    // SAFETY: a live fiber.
    let from = unsafe { (*at).shield_from };
    cancel_from(at, reason, reason == CANCELLED || reason == SIBLING_FAILED || reason < from);
}

/// Cancel a fiber; from `outside` it waits while the fiber is shielded.
fn cancel_from(at: *mut Fiber, reason: u64, outside: bool) {
    // SAFETY: a live fiber.
    let f = unsafe { &mut *at };
    if f.done {
        return;
    }
    if f.shield > 0 && outside {
        add_reason(&mut f.held, reason);
        return;
    }
    let mut seen = (f.cancel, f.queued);
    add_reason(&mut seen, reason);
    (f.cancel, f.queued) = seen;
    match f.parked {
        Park::None | Park::Lock => {}
        Park::Sleep(_) => {
            sleepers().retain(|&s| s != at);
            wake(at);
        }
        // Cancelling a block cancels its tasks; it still waits for them.
        Park::Wait(target, true) => cancel(target, CANCELLED),
        Park::Wait(target, false) => {
            // SAFETY: a fiber waited for lives.
            unsafe { (*target).waiter = null_mut() };
            wake(at);
        }
        Park::Condition(m) => {
            // SAFETY: the object whose method waits lives.
            unsafe { unlink(&raw mut (*m).waiting, at) };
            wake(at);
        }
        #[cfg(not(target_arch = "wasm32"))]
        Park::Line => {
            lines().retain(|l| l.1 != at);
            wake(at);
        }
        #[cfg(target_os = "wasi")]
        Park::Host => {
            waited_for().retain(|w| w.1 != at);
            wake(at);
        }
    }
}

/// While an object closes, cancellations from outside it are held back.
pub fn shield(on: bool) {
    let f = current();
    if on {
        if f.shield == 0 {
            f.held = (core::mem::take(&mut f.cancel), core::mem::take(&mut f.queued));
            // SAFETY: one thread.
            f.shield_from = unsafe { NEXT_TIMER };
        }
        f.shield += 1;
    } else if f.shield > 0 {
        f.shield -= 1;
        if f.shield == 0 {
            end_cleanup(f);
            // Those held back come first, then what came inside.
            let mut all = core::mem::take(&mut f.held);
            add_reason(&mut all, f.cancel);
            add_reason(&mut all, f.queued);
            (f.cancel, f.queued) = all;
        }
    }
}

/// The interrupt lines waited for, and by which fiber.
#[cfg(not(target_arch = "wasm32"))]
static mut LINES: Vec<(usize, *mut Fiber)> = Vec::new();

#[cfg(not(target_arch = "wasm32"))]
fn lines() -> &'static mut Vec<(usize, *mut Fiber)> {
    // SAFETY: one thread, and no handler uses it.
    unsafe { &mut *(&raw mut LINES) }
}

/// The running fiber is about to wait for the line `n`; false when another
/// one does.
#[cfg(not(target_arch = "wasm32"))]
pub fn listen(n: usize) -> bool {
    if lines().iter().any(|l| l.0 == n) {
        return false;
    }
    lines().push((n, me()));
    true
}

/// Wait for the line given to [`listen`].
#[cfg(not(target_arch = "wasm32"))]
pub fn park_listening() {
    current().parked = Park::Line;
    park();
}

/// The line `n` asked: whether a fiber waited for it.
#[cfg(not(target_arch = "wasm32"))]
pub fn heard(n: usize) -> bool {
    let at = lines().iter().position(|l| l.0 == n);
    if let Some(i) = at {
        wake(lines().swap_remove(i).1);
    }
    at.is_some()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn listening() -> bool {
    !lines().is_empty()
}

// ----------------------------------------------------------------- the page

/// Wake the fibers whose sleep is over, fire the timeouts that are due,
/// and ask to be called when the next one is.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_tick() {
    let now = host::now();
    // The earliest first, and those of one time in the order they came.
    loop {
        let mut next: Option<(usize, u64)> = None;
        for (i, &f) in sleepers().iter().enumerate() {
            // SAFETY: a sleeping fiber lives.
            if let Park::Sleep(at) = unsafe { (*f).parked }
                && at <= now
                && next.is_none_or(|n| at < n.1)
            {
                next = Some((i, at));
            }
        }
        let Some((i, _)) = next else { break };
        wake(sleepers().remove(i));
    }
    let mut fired = Vec::new();
    timers().retain(|t| {
        let over = t.1 <= now;
        if over {
            fired.push(*t);
        }
        !over
    });
    for (f, _, id) in fired {
        cancel(f, id);
    }
    alarm();
}

/// When the next sleep is over or the next timeout is due.
fn next_due() -> Option<u64> {
    let asleep = sleepers().iter().filter_map(|&f| match unsafe { (*f).parked } {
        Park::Sleep(at) => Some(at),
        _ => None,
    });
    asleep.chain(timers().iter().map(|t| t.1)).min()
}

fn alarm() {
    host::alarm(next_due());
}

pub fn stack(size: usize) -> usize {
    // SAFETY: one thread.
    let spare = unsafe { &mut *(&raw mut SPARE) };
    let s = match spare.iter_mut().find(|s| **s != 0 && heap::room(**s) == size) {
        Some(s) => core::mem::take(s),
        None => heap::alloc(size),
    };
    if s == 0 {
        crate::out_of_memory();
    }
    // SAFETY: a block of `size` bytes.
    unsafe { *(s as *mut u64) = CANARY };
    s
}

/// A fiber for a call of the page (`main`, an exported function), and its
/// stack.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_fiber() -> usize {
    #[allow(unused_mut)]
    let mut f = Box::new(Fiber::new());
    #[cfg(target_arch = "wasm32")]
    {
        f.stack = stack(CALL_STACK);
        f.stack_size = CALL_STACK;
    }
    Box::into_raw(f) as usize
}

/// What runs next is `f` (0: no fiber); the stack pointer it starts with.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_enter(f: *mut Fiber) -> usize {
    // SAFETY: one thread; `f` is null or a live fiber.
    unsafe {
        CURRENT = f;
        SINCE = host::now();
        if f.is_null() { 0 } else { (*f).stack + (*f).stack_size }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_current() -> usize {
    // SAFETY: one thread.
    unsafe { CURRENT as usize }
}

/// The call of `f` is over. `f` is null where fibers cannot park: the
/// calls of the page share one fiber there, which stays for the next.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_leave(f: *mut Fiber) {
    // SAFETY: made by `dovy_web_fiber`, and no code of it runs any more.
    let back = unsafe { (&raw mut CURRENT).replace(f) };
    drop_task_failure();
    release_scope();
    // SAFETY: as above.
    unsafe {
        CURRENT = if back == f { null_mut() } else { back };
        if !f.is_null() {
            free(f);
        }
    }
}

/// Run the task `f`, started by [`dovy_rt_fiber_start`].
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_run(f: *mut Fiber) {
    // SAFETY: a live fiber the page was given once.
    unsafe {
        if let Some(entry) = (*f).entry {
            entry((*f).arg);
        }
        check_stack(f);
        finish(f);
        // Its stack is over with this call, and nothing takes it before: the
        // program may keep the task much longer, for its result.
        #[cfg(target_arch = "wasm32")]
        put_back(core::mem::take(&mut (*f).stack));
    }
}

/// Whether the task `f` still has to be run by the page, and the stack
/// pointer it starts with then; it may have run at its `await`, or be
/// gone.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_begin(f: *mut Fiber) -> usize {
    let fresh = fresh();
    let Some(i) = fresh.iter().position(|&x| x == f) else { return 0 };
    fresh.remove(i);
    #[cfg(target_arch = "wasm32")]
    let size = TASK_STACK;
    #[cfg(not(target_arch = "wasm32"))]
    let size = &raw const __task_stack as usize;
    // SAFETY: a fresh fiber lives until it ran.
    unsafe {
        (*f).started = true;
        (*f).stack = stack(size);
        (*f).stack_size = size;
    }
    dovy_web_enter(f)
}

/// Tasks in turn. A microcontroller has few, and the code of a `Vec` is a
/// third of a `VecDeque`'s.
#[cfg(target_arch = "wasm32")]
type Queue = VecDeque<*mut Fiber>;
#[cfg(not(target_arch = "wasm32"))]
type Queue = Vec<*mut Fiber>;

/// Tasks that did not start yet.
static mut FRESH: Queue = Queue::new();

fn fresh() -> &'static mut Queue {
    // SAFETY: one thread, and never held across a call that uses it.
    unsafe { &mut *(&raw mut FRESH) }
}

unsafe fn finish(f: *mut Fiber) {
    check_stack(f);
    drop_task_failure();
    // SAFETY: `f` is the running fiber.
    unsafe {
        rc::dovy_rt_release(core::mem::take(&mut (*f).context));
        release_scope();
        (*f).done = true;
        TASKS_LIVE -= 1;
        let w = core::mem::replace(&mut (*f).waiter, null_mut());
        if !w.is_null() {
            wake(w);
        }
    }
}

/// Give the heap the stacks kept for the next tasks, since the memory is
/// full: whether there was one.
pub fn free_spares() -> bool {
    let mut any = false;
    // SAFETY: one thread; a spare stack is in use by no fiber.
    for s in unsafe { &mut *(&raw mut SPARE) } {
        if *s != 0 {
            heap::free(core::mem::take(s));
            any = true;
        }
    }
    any
}

unsafe fn free(f: *mut Fiber) {
    // SAFETY: guaranteed by the caller: made by `Box`, and done.
    unsafe {
        put_back((*f).stack);
        drop(Box::from_raw(f));
    }
}

/// Keep a stack no fiber uses any more for the next task, or free it.
pub fn put_back(stack: usize) {
    if stack != 0 {
        // SAFETY: one thread.
        match unsafe { &mut *(&raw mut SPARE) }.iter_mut().find(|s| **s == 0) {
            Some(s) => *s = stack,
            None => heap::free(stack),
        }
    }
}

/// The stack of the task that ended last, which it runs on until the next
/// one does.
#[cfg(not(target_arch = "wasm32"))]
static mut LEFT: usize = 0;

/// The task `f` is done, and its stack is over at the next change of
/// stack: the program may keep the task much longer, for its result.
#[cfg(not(target_arch = "wasm32"))]
pub fn leave_stack(f: usize) {
    // SAFETY: a task that is done lives until another fiber lets it go.
    unsafe { LEFT = core::mem::take(&mut (*(f as *mut Fiber)).stack) };
}

/// After a change of stack: nothing runs on the one that was left.
#[cfg(not(target_arch = "wasm32"))]
pub fn stack_left() {
    // SAFETY: one thread.
    put_back(unsafe { (&raw mut LEFT).replace(0) });
}

/// Release what the running fiber's scope holds (chapter 24.4).
pub fn release_scope() {
    rc::dovy_rt_release(core::mem::take(&mut current().scope));
}

// ------------------------------------------------------------------- tasks

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_start(entry: W, arg: W, owned: W) -> W {
    let mut f = Box::new(Fiber::new());
    // SAFETY: the compiler passes a function of one block.
    f.entry = Some(unsafe { core::mem::transmute::<usize, extern "C" fn(W)>(entry as usize) });
    f.arg = arg;
    f.started = false;
    f.context = current().context;
    rc::dovy_rt_retain(f.context);
    let f = if owned != 0 {
        f.owner = me();
        f.owner_region = current().region;
        f.in_cleanup = current().shield > 0;
        let f = Box::into_raw(f);
        current().tasks.push(f);
        f
    } else {
        Box::into_raw(f)
    };
    #[cfg(target_arch = "wasm32")]
    fresh().push_back(f);
    #[cfg(not(target_arch = "wasm32"))]
    fresh().push(f);
    // SAFETY: one thread.
    unsafe { TASKS_LIVE += 1 };
    others_wait();
    host::start(f as usize);
    f as usize as W
}

/// In an engine where a fiber cannot park: run the task `f`, whole, on the
/// stack of the one that waits for it.
fn run_here(f: *mut Fiber) {
    // SAFETY: a live fiber; the running one comes back after it.
    unsafe {
        let fresh = fresh();
        let Some(i) = fresh.iter().position(|&x| x == f) else { return };
        fresh.remove(i);
        (*f).started = true;
        // On top of a function that cannot be left, it cannot leave either.
        (*f).in_c = 1;
        let back = (&raw mut CURRENT).replace(f);
        dovy_web_run(f);
        CURRENT = back;
    }
}

/// Wait until `f` is done, or for a cancellation when `held` is false.
fn wait(f: *mut Fiber, held: bool) {
    // SAFETY: `f` lives until it is joined.
    unsafe {
        if !(*f).done && !(*f).started && !host::can_park() {
            run_here(f);
        }
        if (*f).done {
            return;
        }
        (*f).waiter = me();
        current().parked = Park::Wait(f, held);
        park();
    }
}

/// `await`: the failure of a cancellation, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_wait_value(f: W) -> W {
    let c = cancelled();
    if c != 0 {
        return c;
    }
    if f != 0 {
        wait(f as usize as *mut Fiber, false);
    }
    cancelled()
}

/// The wait for a task at the end of the block holding it (chapter 11.3).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_task_wait_value(task: W, fiber_at: W) -> W {
    let before = current().cancel;
    // A task something else also holds is waited for when that lets go.
    if task != 0 && rc::head(task).count & rc::STRONG <= 1 {
        let f = task_fiber(task, fiber_at);
        if !f.is_null() {
            // Cancelled before it came here: the task that ran then is
            // cancelled too, as it is when that happens during the wait.
            // SAFETY: a task not joined yet.
            if before != 0 {
                cancel(f, CANCELLED);
            }
            wait(f, true);
        }
    }
    let now = current().cancel;
    if now == TASK_FAILED || (now != 0 && before == 0) { cancelled() } else { 0 }
}

fn task_fiber(task: W, fiber_at: W) -> *mut Fiber {
    // SAFETY: the compiler passes a task's block and where its fiber is.
    unsafe { *((task + fiber_at) as usize as *const u64) as usize as *mut Fiber }
}

/// Wait until the fiber has finished, then free it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_join(f: W) {
    let f = f as usize as *mut Fiber;
    if f.is_null() {
        return;
    }
    let me = current();
    if me.failing == i64::from(me.shield) + 1 {
        cancel(f, CANCELLED);
    }
    wait(f, true);
    // SAFETY: done, and nothing else names it but its owner.
    unsafe {
        let o = (*f).owner;
        if !o.is_null() {
            (*o).tasks.retain(|&t| t != f);
        }
        free(f);
    }
    // The program waits for a task here: any code may run.
    rc::close_waiting();
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_task_cancel(task: W, fiber_at: W) {
    if task != 0 {
        let f = task_fiber(task, fiber_at);
        if !f.is_null() {
            cancel(f, CANCELLED);
        }
    }
}

/// A task's function failed (borrowed), on the task's fiber: the first
/// failure cancels the others of its call's region and fails the owner.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_task_failed(failure: W) {
    if fail::cancel_reason(failure) != 0 {
        return;
    }
    let f = current();
    if f.owner.is_null() {
        return;
    }
    // SAFETY: the owner outlives its tasks, which it joins.
    let o = unsafe { &mut *f.owner };
    let inside = usize::from(f.in_cleanup);
    let first = o.task_failure[inside];
    if first != 0 {
        if first != failure {
            fail::attach(first, failure);
        }
        return;
    }
    rc::dovy_rt_retain(failure);
    fail::mark_owned(failure);
    o.task_failure[inside] = failure;
    o.task_failure_region[inside] = f.owner_region;
    for t in o.tasks.clone() {
        // SAFETY: tasks are taken off the list before they are freed.
        if t != me() && unsafe { (*t).in_cleanup == f.in_cleanup && (*t).owner_region >= f.owner_region } {
            cancel(t, SIBLING_FAILED);
        }
    }
    cancel_from(f.owner, TASK_FAILED, !f.in_cleanup);
}

/// What an owner sees when it awaits a task that failed with `failure`
/// (owned): the first failure of its tasks when that one cancelled this.
pub fn seen_by_owner(failure: W) -> W {
    if failure == 0 {
        return 0;
    }
    let f = current();
    let first = first_failure(f);
    let sibling = fail::cancel_reason(failure) == SIBLING_FAILED;
    if first != 0 && (failure == first || sibling) && f.cancel == TASK_FAILED {
        f.cancel = 0;
    }
    if !sibling || first == 0 {
        return failure;
    }
    rc::dovy_rt_retain(first);
    rc::dovy_rt_release(failure);
    first
}

/// The first failure of the tasks of `f`: of those of the `close()` it is
/// in, if one failed.
fn first_failure(f: &Fiber) -> W {
    let [outside, inside] = f.task_failure;
    if inside == 0 { outside } else { inside }
}

/// The outermost `close()` ends: the failure of its tasks goes, or is the
/// surrounding block's when the cleanup did not see it.
fn end_cleanup(f: &mut Fiber) {
    let mut failure = core::mem::take(&mut f.task_failure[1]);
    if failure != 0 && f.cancel == TASK_FAILED {
        let first = f.task_failure[0];
        if first == 0 {
            f.task_failure[0] = core::mem::take(&mut failure);
            f.task_failure_region[0] = f.task_failure_region[1];
        } else {
            f.cancel = core::mem::take(&mut f.queued);
            fail::attach(first, failure);
        }
    }
    rc::dovy_rt_release(failure);
}

pub fn drop_task_failure() {
    for f in core::mem::take(&mut current().task_failure) {
        rc::dovy_rt_release(f);
    }
}

/// As the native runtime's.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_tasks_failing(v: i64) -> i64 {
    let f = current();
    let v = if v < 0 { i64::from(f.shield) + 1 } else { v };
    core::mem::replace(&mut f.failing, v)
}

/// As the native runtime's.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_shield(by: i64) {
    shield(by > 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_catch_enter() -> i64 {
    let f = current();
    f.regions += 1;
    core::mem::replace(&mut f.region, f.regions) as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_catch_leave(outer: i64) {
    let f = current();
    let inner = core::mem::replace(&mut f.region, outer as u64);
    let at = usize::from(f.shield > 0);
    if f.task_failure[at] != 0 && f.task_failure_region[at] >= inner {
        if f.cancel == TASK_FAILED {
            f.cancel = 0;
        }
        rc::dovy_rt_release(core::mem::take(&mut f.task_failure[at]));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_context_get() -> W {
    rc::dovy_rt_retain(current().context);
    current().context
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_context_swap(frame: W) -> W {
    rc::dovy_rt_retain(frame);
    core::mem::replace(&mut current().context, frame)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_scope_get() -> W {
    rc::dovy_rt_retain(current().scope);
    current().scope
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_scope_swap(scope: W) -> W {
    rc::dovy_rt_retain(scope);
    core::mem::replace(&mut current().scope, scope)
}

/// On one thread no count needs an atomic step.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hand_over(_root: W) {}

// -------------------------------------------------------------------- time

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sleep_value(nanos: i64) -> W {
    let c = cancelled();
    if c != 0 {
        return c;
    }
    if nanos <= 0 {
        if host::can_park() {
            give_way();
        } else if let Some(&next) = fresh().iter().next() {
            run_here(next);
        }
        return cancelled();
    }
    let u = unable();
    if u != 0 {
        return u;
    }
    current().parked = Park::Sleep(host::now().saturating_add(nanos as u64));
    sleepers().push(me());
    others_wait();
    alarm();
    park();
    cancelled()
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_check_cancelled_value() -> W {
    cancelled()
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_now() -> i64 {
    host::now() as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_cpu_now() -> i64 {
    host::now() as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_wall_now() -> i64 {
    host::wall_now()
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_timeout_arm(nanos: i64) -> i64 {
    // SAFETY: one thread.
    let id = unsafe {
        NEXT_TIMER += 1;
        NEXT_TIMER - 1
    };
    timers().push((me(), host::now().saturating_add(nanos.max(0) as u64), id));
    others_wait();
    alarm();
    id as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_timeout_disarm(id: i64) {
    timers().retain(|t| t.2 != id as u64);
    alarm();
    let f = current();
    if f.cancel == id as u64 {
        f.cancel = core::mem::take(&mut f.queued);
    } else if f.queued == id as u64 {
        f.queued = 0;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_timeout_fire(id: i64) {
    if let Some(i) = timers().iter().position(|t| t.2 == id as u64) {
        let (f, _, id) = timers().remove(i);
        cancel(f, id);
    }
}

/// The prelude's `__clockGroup`: before a test clock moves (chapter 19.7),
/// let the other fibers run until each of them waits. There is one thread,
/// so all of them are looked at, and there are no groups to keep.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_clock_group(op: i64, _group: i64) -> i64 {
    if op < 2 || !host::can_park() {
        return 0;
    }
    let until = host::now().saturating_add(SETTLE_NANOS);
    // SAFETY: one thread.
    unsafe {
        SETTLING += 1;
        while READY + fresh().len() >= SETTLING && host::now() < until {
            give_way();
        }
        SETTLING -= 1;
    }
    0
}

// ------------------------------------------------------------------- locks

/// The lock of a `shared class` instance, the first bytes of its fields
/// (chapter 11.6). On one thread it is taken only while its holder is
/// parked in the middle of a method.
#[repr(C)]
pub struct Monitor {
    owner: u64,
    depth: u64,
    queue: u64,
    waiting: u64,
}

/// The lists of a monitor are one block each: a boxed `Vec`, or 0.
unsafe fn link(list: *mut u64, f: *mut Fiber) {
    // SAFETY: guaranteed by the caller: 0 or what this made.
    unsafe {
        if *list == 0 {
            *list = Box::into_raw(Box::new(Vec::<*mut Fiber>::new())) as usize as u64;
        }
        (*(*list as usize as *mut Vec<*mut Fiber>)).push(f);
    }
}

unsafe fn take_all(list: *mut u64) -> Vec<*mut Fiber> {
    // SAFETY: as for `link`.
    unsafe {
        match core::mem::take(&mut *list) {
            0 => Vec::new(),
            v => *Box::from_raw(v as usize as *mut Vec<*mut Fiber>),
        }
    }
}

unsafe fn unlink(list: *mut u64, f: *mut Fiber) {
    // SAFETY: as for `link`.
    unsafe {
        for other in take_all(list) {
            if other != f {
                link(list, other);
            }
        }
    }
}

fn monitor(obj: W) -> *mut Monitor {
    (obj + 16) as usize as *mut Monitor
}

/// How many times a fiber waits for a lock and finds it taken again before
/// the lock is handed to it, as in the native runtime.
const LOST_TURNS: u32 = 4;

unsafe fn acquire(m: *mut Monitor, depth: u64) {
    // SAFETY: guaranteed by the caller: the lock of a live object.
    unsafe {
        let own = me() as usize as u64;
        current().lost = 0;
        while (*m).owner != 0 && (*m).owner != own {
            link(&raw mut (*m).queue, me());
            current().parked = Park::Lock;
            park();
            current().lost += 1;
        }
        (*m).owner = own;
        (*m).depth = depth;
    }
}

unsafe fn give_back(m: *mut Monitor, changed: bool) {
    // SAFETY: as for `acquire`.
    unsafe {
        (*m).owner = 0;
        if changed && (*m).waiting != 0 {
            // They check their conditions again, each under the lock.
            take_all(&raw mut (*m).waiting).into_iter().for_each(wake);
        }
        if (*m).queue != 0 {
            let queue = take_all(&raw mut (*m).queue);
            // Not where a fiber cannot leave the stack: the one that waits
            // is below this one, and goes on after it.
            let heir = queue.iter().position(|&f| (*f).lost >= LOST_TURNS && host::can_park());
            match heir {
                None => queue.into_iter().for_each(wake),
                Some(i) => {
                    (*m).owner = queue[i] as usize as u64;
                    for (n, f) in queue.into_iter().enumerate() {
                        if n == i { wake(f) } else { link(&raw mut (*m).queue, f) }
                    }
                }
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_enter(obj: W) {
    let m = monitor(obj);
    // SAFETY: the compiler passes an instance of a `shared class`.
    unsafe {
        if (*m).owner == me() as usize as u64 {
            (*m).depth += 1;
        } else {
            acquire(m, 1);
            current().locks += 1;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_exit(obj: W) {
    let m = monitor(obj);
    // SAFETY: as above; the running fiber holds the lock.
    unsafe {
        (*m).depth -= 1;
        if (*m).depth == 0 {
            give_back(m, true);
            unlocked();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_enter_pair(a: W, b: W) {
    dovy_rt_monitor_enter(a.min(b));
    if a != b {
        dovy_rt_monitor_enter(a.max(b));
    }
}

/// `locked(a, b)` of two classes, in the order the compiler chose.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_enter_order(first: W, second: W) {
    dovy_rt_monitor_enter(first);
    dovy_rt_monitor_enter(second);
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_exit_pair(a: W, b: W) {
    if a != b {
        dovy_rt_monitor_exit(a.max(b));
    }
    dovy_rt_monitor_exit(a.min(b));
}

fn monitor_wait(obj: W, again: bool) -> W {
    let c = cancelled();
    if c != 0 {
        return c;
    }
    let m = monitor(obj);
    // SAFETY: the running fiber holds the lock of a live object.
    unsafe {
        let depth = (*m).depth;
        // A fiber that only checked its condition again changed nothing.
        give_back(m, !again);
        link(&raw mut (*m).waiting, me());
        current().parked = Park::Condition(m);
        if host::can_park() {
            park();
        } else if !nest(me()) {
            current().parked = Park::None;
            unlink(&raw mut (*m).waiting, me());
            acquire(m, depth);
            return fail::new_failure(NO_PARK);
        }
        acquire(m, depth);
    }
    cancelled()
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_wait_value(obj: W, _key: i64) -> W {
    monitor_wait(obj, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_monitor_rewait_value(obj: W, _key: i64) -> W {
    monitor_wait(obj, true)
}

// ---------------------------------------------------------------- lazy let

/// The cell of a `lazy let` (`dovy_mir::GLOBAL_BYTES`). `state` is 0:
/// never read; 1: being computed; 2: computed; 3: failed; 4: computed, and
/// the value may hold a task (`value` is 1 while such a one is computed).
#[repr(C)]
pub struct Once {
    state: u64,
    owner: u64,
    queue: u64,
    value: W,
    next: u64,
}

static mut ONCES: Vec<*mut Once> = Vec::new();

/// Those left of a pass of the end of the program over them, while tasks
/// still run, and how many times later ones joined it: see [`next_once`].
static mut PASS: Vec<*mut Once> = Vec::new();
static mut JOINS: u32 = 0;

/// The tasks that have not ended.
static mut TASKS_LIVE: usize = 0;

/// The cell of the program's root scope, once it is computed, and its name
/// in the prelude: see `release_onces`.
static mut ROOT_SCOPE: *mut Once = core::ptr::null_mut();
const ROOT_SCOPE_NAME: &[u8] = b"__rootScope";
/// How many root scopes the end of the program closes in a row, and how
/// many it has: more are tasks that never stop starting others.
const ROOT_SCOPES: u32 = 100;
static mut ROOT_ENDS: u32 = 0;

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_once_begin(o: W, name: W) -> u8 {
    let o = o as usize as *mut Once;
    // SAFETY: the compiler passes a cell of static memory and a C string.
    unsafe {
        // A name that starts with a 1 is of a value that may hold a task.
        let holds = *(name as usize as *const u8) == 1;
        let name = name + W::from(holds);
        loop {
            match (*o).state {
                0 => {
                    if core::ffi::CStr::from_ptr(name as usize as *const _).to_bytes() == ROOT_SCOPE_NAME {
                        ROOT_SCOPE = o;
                    }
                    (*o).state = 1;
                    (*o).value = W::from(holds);
                    (*o).owner = me() as usize as u64;
                    current().locks += 1;
                    return 1;
                }
                1 if (*o).owner == me() as usize as u64 => {
                    let name = core::ffi::CStr::from_ptr(name as usize as *const _).to_bytes();
                    host::write(2, b"failure: `");
                    host::write(2, name);
                    host::write(2, b"` is read while its `lazy let` is computed: its initializer depends on itself\n");
                    host::exit(crate::FAILURE_STATUS);
                }
                1 => {
                    link(&raw mut (*o).queue, me());
                    current().parked = Park::Lock;
                    park();
                }
                _ => return 0,
            }
        }
    }
}

fn once_finish(o: W, value: W, state: u64) {
    let o = o as usize as *mut Once;
    // SAFETY: as in `dovy_rt_once_begin`; the running fiber computes it.
    unsafe {
        let holds = state == 2 && (*o).value == 1;
        (*o).value = value;
        (*o).owner = 0;
        (*o).state = if holds { 4 } else { state };
        (*(&raw mut ONCES)).push(o);
        take_all(&raw mut (*o).queue).into_iter().for_each(wake);
    }
    unlocked();
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_once_done(o: W, value: W) {
    once_finish(o, value, 2)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_once_fail(o: W, failure: W) {
    once_finish(o, failure, 3)
}

fn once(o: W) -> &'static Once {
    // SAFETY: as in `dovy_rt_once_begin`.
    unsafe { &*(o as usize as *const Once) }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_once_failed(o: W) -> u8 {
    u8::from(once(o).state == 3)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_once_failure(o: W) -> W {
    rc::dovy_rt_retain(once(o).value);
    crate::fail::seal(once(o).value);
    once(o).value
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_once_value(o: W) -> W {
    once(o).value
}

/// Release every `lazy let`, the root scope first, whose tasks read the
/// others, then the most recent; whether there was one.
fn release_onces() -> bool {
    let mut any = false;
    while release_once(false) {
        any = true;
    }
    any
}

/// The next cell to release: the most recent, but while tasks still run
/// those that may hold tasks go first, and each cell once before those
/// computed meanwhile. As the native runtime's `next_once`.
fn next_once() -> Option<*mut Once> {
    // SAFETY: one thread, and nothing here runs code of the program.
    unsafe {
        let (all, pass) = (&mut *(&raw mut ONCES), &mut *(&raw mut PASS));
        let shared = TASKS_LIVE > 0;
        let holding = |cells: &[*mut Once]| cells.iter().rposition(|&o| (*o).state == 4);
        let more = pass.is_empty() || JOINS < ROOT_SCOPES && holding(all).is_some();
        if !shared || holding(pass).is_none() && more {
            JOINS += u32::from(shared && !pass.is_empty());
            pass.append(all);
        }
        match holding(pass).filter(|_| shared) {
            Some(at) => Some(pass.remove(at)),
            None => pass.pop(),
        }
    }
}

/// Release the next `lazy let`, or the root scope alone; whether there was
/// one.
fn release_once(root_alone: bool) -> bool {
    // SAFETY: one thread; the list is not held across the release, which
    // may compute a `lazy let` again.
    let next = unsafe {
        let all = &mut *(&raw mut ONCES);
        match all.iter().position(|o| *o == ROOT_SCOPE) {
            Some(at) => {
                ROOT_ENDS += 1;
                if ROOT_ENDS > ROOT_SCOPES {
                    fail::fail_plain(
                        b"the root scope does not end: a task that is cancelled starts another one each time",
                    );
                }
                Some(all.remove(at))
            }
            None if root_alone => None,
            None => {
                ROOT_ENDS = 0;
                next_once()
            }
        }
    };
    let Some(o) = next else { return false };
    // SAFETY: a cell of static memory.
    let v = unsafe {
        (*o).state = 0;
        core::mem::take(&mut (*o).value)
    };
    rc::dovy_rt_release(v);
    true
}

/// End the program: release what it still holds, and give the number of
/// blocks nothing freed, which is 0 for a program without a leak. The
/// tests call it; a page is simply closed.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_web_end() -> i32 {
    // The tasks that still run read what is released below.
    while release_once(true) {}
    // As the native runtime: a `close()` may leave new cycles, and one that
    // always makes another object to close does not keep the program.
    let mut rounds = 0;
    loop {
        rc::collect_if_linked();
        let onces = release_onces();
        rounds += 1;
        if !onces && (!rc::left() || rounds >= rc::LAST_ROUNDS) {
            break;
        }
    }
    // SAFETY: one thread.
    unsafe { rc::LIVE as i32 }
}
