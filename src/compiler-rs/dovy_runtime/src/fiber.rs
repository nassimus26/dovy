// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fibers and their scheduler (chapter 11.1).
//!
//! A fiber is a stack of its own and the registers saved when it last
//! stopped. Switching fibers saves the callee-saved registers on the
//! current stack, stores the stack pointer, and loads the other fiber's.
//!
//! Fibers run on a pool of worker threads, one per core (`DOVY_THREADS`
//! sets another number); the thread running `main` is the first. The pool
//! starts with the first `async`, so a program without one never starts a
//! thread. Each fiber stays on the worker it was placed on, round robin:
//! the objects of a plain class belong to one fiber (chapter 11.5), so
//! they are only ever touched by one thread, and their reference counts
//! and their cycle collection need no synchronization.
//!
//! A worker runs a fiber until it parks (awaiting a task, sleeping,
//! waiting for a lock), then its next ready fiber. With none, it sleeps
//! until a fiber is made ready or its first timer is due. One lock, `LOCK`,
//! guards the scheduler's state: which carriers sleep, the timers, the
//! fibers that wait for another fiber or for a descriptor. Two kinds of
//! queue have short locks of their own, taken after `LOCK` when both are
//! held: a carrier's ready queue ([`qlock`]) and the fibers that wait for
//! an object's lock or on a condition of it ([`mlock`]). A carrier of the
//! pool goes through those alone when a fiber waits for an object or
//! wakes another, and takes `LOCK` when it has nothing to run.

use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::counters::C;
use crate::records::{self, Batches, Shelf};
use crate::stats::{self, Stat};
use crate::sys;

/// Whether compiled code checks the stack at the start of each function
/// (chapter 9.6): where it does, every stack it runs on is [`STACK_SIZE`]
/// bytes at a multiple of [`STACK_SIZE`], so that the bytes left are the
/// low bits of an address inside it, and a stack needs no page that
/// faults, which would cost it a mapping of its own.
pub(crate) const CHECKED: bool = cfg!(all(not(windows), any(target_arch = "x86_64", target_arch = "aarch64")));

/// The bytes of a fiber's stack. Where stacks are checked, these are
/// addresses: a stack takes memory page by page, as deep as its fiber
/// goes, and compiled code leaves the lowest 64 KB to the runtime's own
/// functions, which check nothing (`STACK_ROOM` in `dovy_codegen`).
/// On Windows they are addresses too, which the system gives memory as the
/// fiber goes deeper, as it does for a thread's stack ([`sys::stack_reserve`]).
/// Elsewhere it is a mapping with a guard page.
pub(crate) const STACK_SIZE: usize = if CHECKED || cfg!(windows) { 8 * 1024 * 1024 } else { 256 * 1024 };

/// This many stacks of finished fibers stay kept as they are for the next
/// ones (of memory, the pages their fibers touched).
const KEPT_STACKS: usize = 256;

/// On Windows, where a kept stack keeps the memory it was given, one that
/// went deeper than this is not kept.
#[cfg(windows)]
const KEPT_DEPTH: usize = 512 * 1024;

/// Checked stacks beyond those are kept too, for a while: a program whose
/// fibers park by the thousand and then finish (senders on a full
/// channel) uses the same stacks again within microseconds, and giving
/// the memory of each back to the system and faulting it in again cost
/// twenty times the fiber's work. Their fibers held that memory until
/// they finished, so keeping it adds nothing to the most a program
/// takes; the stacks no fiber took for a second go back
/// ([`stacks_trim`]), this many at most between two looks at the
/// carriers.
const TRIM_AT_ONCE: usize = 2048;

/// How often the kept stacks that went unused go back, in nanoseconds.
const TRIM_EVERY: u64 = 1_000_000_000;

/// Checked stacks are reserved this many at a time: one mapping.
const SLAB_STACKS: usize = 64;

/// The first checked stacks also end in a page that faults, in case code
/// that checks nothing (the runtime, C code called back) goes too deep;
/// each costs a mapping more, and the system limits how many a process
/// has (65,530 on Linux), so the ones after have none.
const GUARDED_STACKS: usize = 16 * 1024;

/// The stacks kept: the newest, which holds the address of the one
/// before it in its last word, and how many there are. `KEPT_LOCK`
/// guards both, and the stacks below, for the few instructions of a push
/// or a pop.
static KEPT_LOCK: Apart<AtomicBool> = Apart(AtomicBool::new(false));
static mut KEPT_TOP: *mut u8 = null_mut();
static mut KEPT_COUNT: usize = 0;
/// The fewest stacks kept since the last [`stacks_trim`]: those were of
/// no use meanwhile.
static mut KEPT_LOW: usize = 0;

/// Checked stacks whose memory went back to the system: their addresses,
/// in a block of `IDLE_ROOM` words that grows.
static mut IDLE: *mut *mut u8 = null_mut();
static mut IDLE_COUNT: usize = 0;
static mut IDLE_ROOM: usize = 0;

/// The checked stacks reserved and not used yet, and how many were ever
/// handed out.
static mut SLAB_NEXT: *mut u8 = null_mut();
static mut SLAB_LEFT: usize = 0;
static mut SLAB_USED: usize = 0;

/// A carrier keeps up to this many stacks of finished fibers to itself, and
/// gives or takes half of them at a time: with one list for all, carriers
/// that ran short tasks spent a fifth of their time waiting for `KEPT_LOCK`.
const OWN_STACKS: usize = 32;

/// The word of a stack that no fiber uses which holds the next one kept.
///
/// # Safety
/// `stack` must be a stack of `STACK_SIZE` bytes that nothing runs on.
unsafe fn kept_next(stack: *mut u8) -> *mut *mut u8 {
    // SAFETY: guaranteed by the caller; the last word of the stack.
    unsafe { stack.add(STACK_SIZE - core::mem::size_of::<*mut u8>()).cast() }
}

/// The carrier whose own stacks this thread may use: a carrier of the pool,
/// or null.
fn stack_keeper() -> *mut Worker {
    let w = worker();
    // SAFETY: this thread's worker, if it is one; only its thread writes the
    // two fields.
    if !CHECKED || w.is_null() || unsafe { (*w).pinned || (*w).spare } { null_mut() } else { w }
}

/// A stack this carrier kept to itself, or half of [`OWN_STACKS`] from the
/// stacks kept for all when it has none; null when there is none either.
///
/// # Safety
/// `w` is this thread's worker ([`stack_keeper`]).
unsafe fn own_take(w: *mut Worker) -> *mut u8 {
    // SAFETY: only this thread touches its worker's stacks; the others are
    // guarded by `KEPT_LOCK`, and a kept stack is no one's.
    unsafe {
        if (*w).stacks.is_null() {
            if core::ptr::read_volatile(&raw const KEPT_TOP).is_null() {
                return null_mut();
            }
            kept_lock();
            let first = KEPT_TOP;
            let (mut last, mut n) = (first, 0);
            if !first.is_null() {
                n = 1;
                while n < OWN_STACKS / 2 && !kept_next(last).read().is_null() {
                    last = kept_next(last).read();
                    n += 1;
                }
                KEPT_TOP = kept_next(last).read();
                KEPT_COUNT -= n;
                KEPT_LOW = KEPT_LOW.min(KEPT_COUNT);
                kept_next(last).write(null_mut());
            }
            KEPT_LOCK.store(false, Ordering::Release);
            (*w).stacks = first;
            (*w).stacks_kept = n;
        }
        let top = (*w).stacks;
        if !top.is_null() {
            (*w).stacks = kept_next(top).read();
            (*w).stacks_kept -= 1;
        }
        top
    }
}

/// Keep `stack` for this carrier's next fiber; with [`OWN_STACKS`] of them,
/// half go to all carriers first.
///
/// # Safety
/// As for [`own_take`]; `stack` as for [`stack_give`].
unsafe fn own_give(w: *mut Worker, stack: *mut u8) {
    // SAFETY: as in `own_take`.
    unsafe {
        if (*w).stacks_kept >= OWN_STACKS {
            let first = (*w).stacks;
            let mut last = first;
            for _ in 1..OWN_STACKS / 2 {
                last = kept_next(last).read();
            }
            (*w).stacks = kept_next(last).read();
            (*w).stacks_kept -= OWN_STACKS / 2;
            kept_lock();
            kept_next(last).write(KEPT_TOP);
            KEPT_TOP = first;
            KEPT_COUNT += OWN_STACKS / 2;
            KEPT_LOCK.store(false, Ordering::Release);
        }
        kept_next(stack).write((*w).stacks);
        (*w).stacks = stack;
        (*w).stacks_kept += 1;
    }
}

fn kept_lock() {
    let mut looks = 0;
    while KEPT_LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        // It is held for a few instructions. When it is held for longer, its
        // holder has lost its processor: with more work than processors,
        // the others would look for it for the whole of their time.
        looks += 1;
        if looks < KEPT_LOOKS {
            core::hint::spin_loop();
        } else {
            sys::yield_thread();
        }
    }
}

/// How often `kept_lock` looks before it lets another thread run.
const KEPT_LOOKS: u32 = 100;

/// A stack of `STACK_SIZE` bytes for a new fiber, null when there is no
/// memory for one: the last one a finished fiber gave back, or a new
/// one. A service that starts a fiber for each request reuses the same
/// few stacks, whose pages are already there.
fn stack_take() -> *mut u8 {
    let w = stack_keeper();
    if !w.is_null() {
        // SAFETY: this thread's worker.
        let own = unsafe { own_take(w) };
        if !own.is_null() {
            return own;
        }
    }
    kept_lock();
    // SAFETY: `KEPT_LOCK` is held; a kept stack is one that nothing else
    // uses, with the next one's address in its last word.
    let kept = unsafe {
        let top = KEPT_TOP;
        if !top.is_null() {
            KEPT_TOP = kept_next(top).read();
            KEPT_COUNT -= 1;
        }
        KEPT_LOW = KEPT_LOW.min(KEPT_COUNT);
        top
    };
    if !kept.is_null() || !CHECKED {
        KEPT_LOCK.store(false, Ordering::Release);
        if kept.is_null() {
            stats::count(Stat::StackNew);
            #[cfg(windows)]
            return sys::stack_reserve(STACK_SIZE);
            #[cfg(not(windows))]
            return sys::stack_alloc(STACK_SIZE);
        }
        return kept;
    }
    // SAFETY: `KEPT_LOCK` is held.
    let (stack, guard) = unsafe { checked_take() };
    KEPT_LOCK.store(false, Ordering::Release);
    #[cfg(windows)]
    let _ = guard;
    #[cfg(not(windows))]
    if guard {
        // SAFETY: the stack is this function's alone.
        unsafe { sys::stack_guard(stack) };
    }
    stack
}

/// A checked stack: one whose memory went back, or the next reserved; and
/// whether it is still to get its guard page, which needs no lock.
///
/// # Safety
/// `KEPT_LOCK` must be held.
#[cfg(not(windows))]
unsafe fn checked_take() -> (*mut u8, bool) {
    // SAFETY: the lock guards these; an idle stack is no one's.
    unsafe {
        if IDLE_COUNT > 0 {
            IDLE_COUNT -= 1;
            return (IDLE.add(IDLE_COUNT).read(), false);
        }
        if SLAB_LEFT == 0 {
            let slab = sys::stacks_reserve(STACK_SIZE, SLAB_STACKS);
            if slab.is_null() {
                return (null_mut(), false);
            }
            SLAB_NEXT = slab;
            SLAB_LEFT = SLAB_STACKS;
        }
        stats::count(Stat::StackNew);
        let stack = SLAB_NEXT;
        SLAB_NEXT = stack.add(STACK_SIZE);
        SLAB_LEFT -= 1;
        SLAB_USED += 1;
        (stack, SLAB_USED <= GUARDED_STACKS)
    }
}

#[cfg(windows)]
unsafe fn checked_take() -> (*mut u8, bool) {
    (null_mut(), false)
}

/// A stack of `STACK_SIZE` bytes that is not a fiber's and is never given
/// back: a carrier's stack for C calls, the stack of `main`. Null when
/// there is no memory for one.
pub(crate) fn stack_forever() -> *mut u8 {
    if !CHECKED {
        return sys::stack_alloc(STACK_SIZE);
    }
    kept_lock();
    // SAFETY: `KEPT_LOCK` is held.
    let (stack, guard) = unsafe { checked_take() };
    KEPT_LOCK.store(false, Ordering::Release);
    #[cfg(windows)]
    let _ = guard;
    #[cfg(not(windows))]
    if guard {
        // SAFETY: the stack is this function's alone.
        unsafe { sys::stack_guard(stack) };
    }
    stack
}

/// Give back the stack of a fiber that has finished.
///
/// # Safety
/// `stack` must come from `stack_take`, and nothing may run on it or
/// point into it any more.
unsafe fn stack_give(stack: *mut u8) {
    let w = stack_keeper();
    if !w.is_null() {
        // SAFETY: this thread's worker; the stack is the caller's alone.
        unsafe { own_give(w, stack) };
        return;
    }
    kept_lock();
    // SAFETY: `KEPT_LOCK` is held, and the stack is the caller's alone.
    let keep = unsafe {
        let keep = CHECKED || KEPT_COUNT < KEPT_STACKS;
        // One that a deep fiber gave much memory goes back.
        #[cfg(windows)]
        let keep = keep && arch::limit_of(stack, stack.add(STACK_SIZE)) >= stack as usize + STACK_SIZE - KEPT_DEPTH;
        if keep {
            kept_next(stack).write(KEPT_TOP);
            KEPT_TOP = stack;
            KEPT_COUNT += 1;
        }
        keep
    };
    if keep {
        KEPT_LOCK.store(false, Ordering::Release);
        return;
    }
    KEPT_LOCK.store(false, Ordering::Release);
    if !CHECKED {
        // SAFETY: guaranteed by the caller.
        unsafe { sys::stack_free(stack, STACK_SIZE) };
        return;
    }
    // SAFETY: the stack is the caller's alone, and a checked one.
    unsafe { stack_idle(stack) }
}

/// Give the memory of a checked stack back to the system before anyone
/// can take it again; its addresses stay, for another fiber. A guard
/// page, when it has one, stays as it is.
///
/// # Safety
/// `stack` must be a checked stack that nothing uses and no list holds.
unsafe fn stack_idle(stack: *mut u8) {
    // SAFETY: guaranteed by the caller.
    #[cfg(not(windows))]
    unsafe {
        sys::stack_discard(stack, sys::GUARD, STACK_SIZE)
    };
    kept_lock();
    // SAFETY: `KEPT_LOCK` is held; the list is this function's and
    // `checked_take`'s.
    unsafe {
        if IDLE_COUNT == IDLE_ROOM {
            let room = (IDLE_ROOM * 2).max(1024);
            let list = sys::alloc(room * core::mem::size_of::<*mut u8>()).cast::<*mut u8>();
            if list.is_null() {
                KEPT_LOCK.store(false, Ordering::Release);
                crate::fail_plain(b"out of memory");
            }
            if !IDLE.is_null() {
                core::ptr::copy_nonoverlapping(IDLE, list, IDLE_COUNT);
                sys::dealloc(IDLE.cast());
            }
            IDLE = list;
            IDLE_ROOM = room;
        }
        IDLE.add(IDLE_COUNT).write(stack);
        IDLE_COUNT += 1;
    }
    KEPT_LOCK.store(false, Ordering::Release);
}

/// The kept stacks that no fiber took since the last call, beyond the
/// [`KEPT_STACKS`] that stay: how many may go back. Called by the ticker.
fn stacks_unused() -> usize {
    kept_lock();
    // SAFETY: `KEPT_LOCK` is held.
    let unused = unsafe {
        let low = KEPT_LOW;
        KEPT_LOW = KEPT_COUNT;
        low.saturating_sub(KEPT_STACKS)
    };
    KEPT_LOCK.store(false, Ordering::Release);
    unused
}

/// Give back the memory of up to `most` kept stacks, the newest first,
/// leaving [`KEPT_STACKS`]. Called by the ticker, without `LOCK`.
fn stacks_trim(most: usize) {
    for _ in 0..most {
        kept_lock();
        // SAFETY: `KEPT_LOCK` is held; a kept stack is no one's.
        let top = unsafe {
            if KEPT_COUNT <= KEPT_STACKS {
                null_mut()
            } else {
                let top = KEPT_TOP;
                KEPT_TOP = kept_next(top).read();
                KEPT_COUNT -= 1;
                KEPT_LOW = KEPT_LOW.min(KEPT_COUNT);
                top
            }
        };
        KEPT_LOCK.store(false, Ordering::Release);
        if top.is_null() {
            break;
        }
        // SAFETY: taken out of the kept stacks, which only hold checked
        // ones beyond `KEPT_STACKS`.
        unsafe { stack_idle(top) };
    }
}

pub struct Fiber {
    /// The stack pointer saved when the fiber last stopped; of one that has
    /// not run yet, the number of the fiber that started it.
    sp: *mut u8,
    /// The stack, null for a thread's own.
    stack: *mut u8,
    /// What the fiber runs, and its argument.
    entry: extern "C" fn(*mut u8),
    arg: *mut u8,
    done: bool,
    /// The fiber waiting for this one to finish.
    waiter: *mut Fiber,
    /// The next fiber in a ready queue, among the sleepers, or waiting for
    /// a lock.
    next: *mut Fiber,
    /// The worker it runs on.
    worker: *mut Worker,
    /// Finished, and switched away from for good: its stack can go.
    exited: AtomicBool,
    /// Why the fiber is cancelled (a timer's number, or `CANCELLED`), or
    /// 0. It fails at its next parking point, and at each one after that
    /// until a `timeout` handles its own cancellation.
    cancel: u64,
    /// What the fiber is parked on, for cancelling it there.
    parked: Park,
    /// The lock it waits on a condition of (`waitUntil`), or null: set
    /// and cleared under that lock's queue lock ([`mlock`]), and read by
    /// whoever cancels the fiber.
    cond: AtomicPtr<Monitor>,
    /// The fiber it waits for the end of, where a cancellation ends the
    /// wait (`await`), or null: set before this fiber is that one's
    /// [`waiter`], cleared by whoever takes it out of there, and read by
    /// whoever cancels this one.
    awaited: AtomicPtr<Fiber>,
    /// It is in a list of the socket that `parked` names. Set by the fiber
    /// before it looks at `cancel` a last time, cleared by whoever takes it
    /// out of the list, both under the lock of the socket's state
    /// ([`FdWait::busy`]).
    on_fd: AtomicBool,
    /// How many `close()` calls of dying objects, and of `use` bindings of
    /// failing blocks, this fiber is inside: a
    /// cancellation from outside them waits until they end, so that a
    /// cleanup that waits (for its tasks, its connections) finishes
    /// instead of failing at its first wait and leaving work running on a
    /// dying object. Timeouts armed inside still fire.
    shield: u32,
    /// Someone writes `cancel` or `held_cancel`, by whether the fiber is in
    /// a `close()`: set before looking at `shield`, which the fiber writes
    /// before it looks here. One of the two sees the other ([`shield`]).
    cancelling: AtomicBool,
    /// A cancellation that came while `cancel` held a timeout's: the
    /// `timeout` that fired takes its own failure as handled, and this
    /// one follows when it disarms, so that its scope closing or an outer
    /// timeout is never lost. 0 if none.
    queued_cancel: u64,
    /// Off its carrier's stack: a fiber in a ready queue may be stolen by
    /// another carrier only once the one it last ran on has switched away
    /// from it.
    off_cpu: bool,
    /// When it was last made ready, on `sys::now`'s clock.
    ready_at: u64,
    /// The same while waits are recorded, for the time until it runs; 0
    /// otherwise. (`ready_at` may be that of the fiber it passed.)
    woken_at: u64,
    /// Its context values (chapter 11.9): the innermost frame of the
    /// prelude's `ContextFrame`, a counted object, or null. A new fiber
    /// starts with its creator's.
    context: *mut u8,
    /// Its number, from 1, and its neighbours in the list of live fibers
    /// that debuggers read (`dovy_debug_fibers`, chapter 20.3).
    id: u64,
    listed_next: *mut Fiber,
    listed_prev: *mut Fiber,
    /// Since when it waits for a lock (`sys::now`); 0 when it does not.
    lock_since: AtomicU64,
    /// The fiber that started this one as a task of its call (chapter
    /// 11.3), or null for a scope's task and a thread's own fiber; the
    /// catch region of the owner it was started in; and its neighbours
    /// among the owner's tasks that are not joined yet.
    owner: *mut Fiber,
    owner_region: u64,
    /// Started by a `close()` its owner was inside ([`shield`]): its
    /// failure is that cleanup's own.
    in_cleanup: bool,
    sibling_next: *mut Fiber,
    sibling_prev: *mut Fiber,
    /// Its own tasks that are not joined yet, newest first.
    tasks: *mut Fiber,
    /// Not run yet: it has no stack, and takes one when a carrier first
    /// runs it (`first_run`), so that a fiber waiting to start costs its
    /// record only and a fiber that starts takes the stack, still warm,
    /// that the last one to finish gave back.
    fresh: bool,
    /// Made ready at the front of its carrier's queue by the fiber that
    /// woke it (`make_ready_here`): it runs in what is left of that
    /// fiber's time slice.
    handed: bool,
    /// The test clock it belongs to (chapter 19.7), or null, see
    /// [`ClockGroup`]; the one it runs for until it next waits, because a
    /// fiber of that clock woke it, and the same from when it is woken
    /// until it runs; and whether it waits, while its thread looks for
    /// another fiber on its stack.
    group: *mut ClockGroup,
    lent: *mut ClockGroup,
    lent_next: *mut ClockGroup,
    waits: bool,
    /// It waits for a clock's fibers to wait ([`dovy_rt_clock_group`]).
    settles: bool,
    /// Its number in a recorded run (chapter 33.4): 0 for `main`, then
    /// the order in which the recording started the fibers.
    number: u64,
    /// What only a fiber that has started needs, null before that and once
    /// it has finished ([`rest_give`]).
    rest: *mut Rest,
    /// It ended with blocks that may be in cycles, which the fiber that
    /// waits for it takes over: then its [`Rest`] stays until that.
    leaves: bool,
}

/// The part of a fiber that it needs from its first instruction to its last.
/// It is apart so that a task that waits to run, or that has ended and waits
/// to be awaited, takes less memory: a program may have a million of these.
struct Rest {
    /// The number of the fiber that started this one, for the tree of
    /// tasks; 0 for `main` and a thread.
    parent: usize,
    /// When a sleeping fiber wakes, on `sys::now`'s clock; its place
    /// among its worker's sleepers, and the order it went to sleep in.
    wake_at: u64,
    wake_slot: usize,
    /// The next of the fibers asleep until the program is asked to end
    /// ([`sleep_until_asked`]).
    asked_next: *mut Fiber,
    /// In `waitUntil`: the key of its condition (see [`monitor_wait`]),
    /// and its neighbours in the ring of the fibers waiting with that
    /// key, itself when alone. Only the first of a ring is in the lock's
    /// `waiting` list.
    same_key: u64,
    /// On the first fiber of a ring: how many fibers of the ring were
    /// woken to check the condition and have not checked it yet
    /// ([`requeue_waiting`]). It moves with the first place.
    ring_out: u32,
    /// On the first fiber of a ring: the last fiber woken from it found
    /// the condition false, so one at a time is woken until one finds it
    /// true. It moves with the first place.
    ring_tight: bool,
    /// The lock and the key of the ring this fiber was woken from, until
    /// it has checked the condition (it waits again, or its method
    /// returns): null when it owes no such count.
    woke_m: *mut Monitor,
    woke_key: u64,
    same_next: *mut Fiber,
    same_prev: *mut Fiber,
    wake_turn: u64,
    /// Objects this fiber destroys: their last reference went while it
    /// was destroying another, so they wait here instead of recursing
    /// (chapter 10.12). `destroying` says a destruction runs.
    dying: crate::cycles::Blocks,
    destroying: bool,
    /// How many `close()` calls of dying objects run now, one inside the
    /// other.
    closing: u32,
    /// The cycle collector of the blocks this fiber owns (chapter 10.12).
    cycles: crate::cycles::State,
    /// The C strings `toC()` made in its `unsafe` blocks, newest first
    /// (see `ffi`).
    c_strings: *mut u8,
    /// The status of its last file operation (see `fs`).
    fs_status: i64,
    /// The bytes the allocator took while this fiber ran: pages for small
    /// blocks and large blocks, counted where the allocator leaves its
    /// fast path (`memory.stats()`, chapter 17.10).
    taken: u64,
    /// The worker it left for the dedicated thread, which it goes back to.
    home: *mut Worker,
    /// Its scope of `Fiber` components (chapter 24.4): the prelude's
    /// `ComponentScope`, a counted object, or null. A new fiber starts
    /// without one, and the fiber's end releases it, which closes it.
    scope: *mut u8,
    /// Up to when that wait was laid to the fibers that held the lock.
    held_until: AtomicU64,
    /// For the first fiber waiting for a lock: the last one waiting for
    /// it, so that a fiber joins the queue without walking it.
    queue_last: *mut Fiber,
    /// Its error return trace (chapter 9.3): the site of the `Err` it
    /// made last, then of each `?` that passed it on, the first
    /// `ERR_SITES` of them; `err_count` counts them all.
    err_sites: [*const u8; ERR_SITES],
    err_count: u32,
    /// In a recorded run: how many operations of a lock-free collection
    /// the fiber is inside (a replay counts them by fiber, where a fiber
    /// waits for its turn inside one), and how many releases of retired
    /// blocks it is inside ([`depth`]).
    depths: [u32; 2],
    /// The words it retired under a lock ([`retire_later`]).
    later: crate::cycles::Blocks,
    /// The timeouts it armed, the newest first.
    timers: *mut Timer,
    /// The first timer armed inside the outermost such `close()`.
    shield_from: u64,
    /// A cancellation held back until the `close()` calls end, or 0.
    held_cancel: u64,
    /// The one that waits behind `held_cancel`, as `queued_cancel` behind
    /// `cancel`: a timeout that ends inside the `close()` leaves it alone.
    held_queued: u64,
    /// While a handler lets go of a value that may hold tasks: `shield`
    /// then, plus 1, so that what a `close()` it runs lets go of is not
    /// meant; else 0. The tasks that go are cancelled first.
    failing: i64,
    /// Dovy functions C called on this fiber that have not returned: their
    /// frames are under C frames on this carrier's stacks, so the fiber
    /// stays on its carrier (chapter 15.8).
    pins: usize,
    /// Foreign calls of this fiber that have not returned. Dovy code that
    /// runs meanwhile is a callback's: it is not preempted (see
    /// `dovy_rt_preempt_poll`).
    foreign: usize,
    /// The worker it moves to once it is off its carrier: set by
    /// `dovy_rt_dedicated_enter` and `_leave` (chapter 15.3).
    moving: *mut Worker,
    /// The worker it goes on on once it has waited
    /// ([`dovy_rt_own_thread_join`]).
    joins: *mut Worker,
    /// The catch region it runs in: 0 outside every `runCaught`, else
    /// the number its innermost one got from `regions`.
    region: u64,
    regions: u64,
    /// The first failure of one of its tasks, a counted failure, or null,
    /// and the catch region that task was started in. It fails at its
    /// next cancellation point with this failure, until it leaves that
    /// region (chapter 11.3). At 1, those of the tasks started inside a
    /// `close()` ([`shield`]): that cleanup fails with them, whatever else
    /// failed around it, and they end with it.
    task_failure: [*mut u8; 2],
    task_failure_region: [u64; 2],
    /// How many locks it holds, each counted once, with the `lazy let`s it
    /// computes; changed only by the fiber itself.
    held: u32,
    /// Whether one of them is a short lock ([`dovy_rt_short_enter`]): the
    /// fiber then keeps its carrier.
    short: bool,
    /// How many times in a row it was woken for the lock it waits for and
    /// another fiber had taken it: see [`LOST_TURNS`].
    lost: u32,
}

// A program may have a million tasks that wait to run or to be awaited: what
// only a running fiber needs goes to `Rest`.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Fiber>() <= 256);

/// How many sites an error return trace keeps.
pub(crate) const ERR_SITES: usize = 16;

/// What a debugger reads to show parked fibers as threads (chapter 20.3):
/// the live fibers made by `dovy_rt_fiber_start` and calls from C, and
/// where their fields are. `dovy dap` loads an lldb plugin that walks the
/// list when the program stops, and gives each fiber that is not on a
/// carrier the registers its last switch saved on its stack.
#[repr(C)]
pub struct DebugFibers {
    /// The layout's version: 1.
    version: u32,
    off_sp: u32,
    off_stack: u32,
    off_done: u32,
    off_off_cpu: u32,
    off_id: u32,
    off_next: u32,
    off_parked: u32,
    stack_size: u64,
    /// The newest live fiber, changed only with the list's lock held.
    head: *mut Fiber,
}

#[unsafe(no_mangle)]
#[used]
pub static mut dovy_debug_fibers: DebugFibers = DebugFibers {
    version: 1,
    off_sp: core::mem::offset_of!(Fiber, sp) as u32,
    off_stack: core::mem::offset_of!(Fiber, stack) as u32,
    off_done: core::mem::offset_of!(Fiber, done) as u32,
    off_off_cpu: core::mem::offset_of!(Fiber, off_cpu) as u32,
    off_id: core::mem::offset_of!(Fiber, id) as u32,
    off_next: core::mem::offset_of!(Fiber, listed_next) as u32,
    off_parked: core::mem::offset_of!(Fiber, parked) as u32,
    stack_size: STACK_SIZE as u64,
    head: null_mut(),
};

/// The number the next listed fiber gets.
static mut NEXT_FIBER_ID: Apart<u64> = Apart(1);

/// `f.off_cpu`, which carriers read under `LOCK` and the carrier that
/// switched away from `f` sets without it.
///
/// # Safety
/// `f` must be a live fiber.
unsafe fn off_cpu(f: *mut Fiber) -> &'static AtomicBool {
    // SAFETY: guaranteed by the caller; a `bool` in place.
    unsafe { AtomicBool::from_ptr(&raw mut (*f).off_cpu) }
}

/// `f.done`, set once under `LOCK` and read without it by a fiber that
/// awaits `f`.
///
/// # Safety
/// `f` must be a live fiber.
unsafe fn done(f: *mut Fiber) -> &'static AtomicBool {
    // SAFETY: guaranteed by the caller; a `bool` in place.
    unsafe { AtomicBool::from_ptr(&raw mut (*f).done) }
}

/// `f.waiter`: the fiber that waits for the end of `f`, null, or [`FIBER_ENDED`].
/// It changes by one atomic step each time, so a fiber that ends and the
/// fiber that comes to wait for it never miss each other, with no lock:
/// the one of a fixed set that every task took as it ended was a line of
/// memory passed between the carriers for each task (70 ms of processor
/// time for 500,000 tasks on three carriers).
///
/// # Safety
/// `f` is the record of a fiber; one given back and used again is fine,
/// as records keep their type.
unsafe fn waiter(f: *mut Fiber) -> &'static AtomicPtr<Fiber> {
    // SAFETY: guaranteed by the caller; a pointer in place.
    unsafe { AtomicPtr::from_ptr(&raw mut (*f).waiter) }
}

/// What [`waiter`] holds once the fiber has ended: nobody waits for it any
/// more.
const FIBER_ENDED: *mut Fiber = 1 as *mut Fiber;

/// The fiber `me` says that it waits for the end of `f`, unless `f` has
/// ended; whether it said so, and `f` wakes it at its end.
///
/// # Safety
/// As for [`waiter`]; `me` is the running fiber, and what a fiber that
/// wakes it reads of it (`parked`, `awaited`) is written.
unsafe fn waits_for(f: *mut Fiber, me: *mut Fiber) -> bool {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let mut seen = waiter(f).load(Ordering::SeqCst);
        loop {
            if seen == FIBER_ENDED {
                return false;
            }
            match waiter(f).compare_exchange(seen, me, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return true,
                Err(now) => seen = now,
            }
        }
    }
}

/// Ask the processor for the record `f`, or null, which this carrier reads
/// soon.
#[inline]
fn soon(f: *mut Fiber) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: a prefetch reads nothing and never fails, whatever the address.
    unsafe {
        use core::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
        for line in 0..core::mem::size_of::<Fiber>().div_ceil(64) {
            _mm_prefetch::<_MM_HINT_T0>(f.cast::<i8>().wrapping_add(line * 64));
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = f;
}

/// Put `f` in the debuggers' list. `LISTED_BUSY` held.
unsafe fn list_fiber(f: *mut Fiber) {
    // SAFETY: `f` is a fresh fiber, and the list's lock is held.
    unsafe {
        (*f).id = NEXT_FIBER_ID.0;
        NEXT_FIBER_ID.0 += 1;
        let head = dovy_debug_fibers.head;
        (*f).listed_next = head;
        (*f).listed_prev = null_mut();
        if !head.is_null() {
            (*head).listed_prev = f;
        }
        dovy_debug_fibers.head = f;
    }
}

/// Take `f` out of the debuggers' list, before it is freed. `LISTED_BUSY`
/// held.
unsafe fn unlist_fiber(f: *mut Fiber) {
    // SAFETY: `f` is listed, and the list's lock is held.
    unsafe {
        let (prev, next) = ((*f).listed_prev, (*f).listed_next);
        if prev.is_null() {
            dovy_debug_fibers.head = next;
        } else {
            (*prev).listed_next = next;
        }
        if !next.is_null() {
            (*next).listed_prev = prev;
        }
    }
}

/// Where a fiber is parked, as far as cancelling it is concerned.
#[derive(Clone, Copy, PartialEq)]
enum Park {
    /// Running, ready, or waiting for something it cannot leave, such as
    /// a lock.
    None,
    Sleep,
    /// Waiting for this fiber to finish.
    Wait(*mut Fiber),
    /// Waiting for this task to finish at the end of the block holding
    /// it: a cancellation goes on to the task, and the wait goes on.
    Join(*mut Fiber),
    /// In `waitUntil` on this lock.
    Condition(*mut Monitor),
    /// Waiting for a descriptor to be readable (`false`) or writable
    /// (`true`), see [`wait_fd`].
    Io(usize, bool),
}

/// The reason of a fiber cancelled by its scope (chapter 11.3).
pub const CANCELLED: u64 = u64::MAX;
/// The reason of a task cancelled because a sibling failed: `await` on
/// it gives that sibling's failure (chapter 11.3).
pub const SIBLING_FAILED: u64 = u64::MAX - 1;
/// The reason of a fiber one of whose tasks failed: it fails with that
/// task's failure (`Fiber::task_failure`) at its next cancellation point.
pub const TASK_FAILED: u64 = u64::MAX - 2;

/// A `timeout` running on a fiber.
struct Timer {
    fiber: *mut Fiber,
    at: u64,
    id: u64,
    /// Where it is in its worker's `timers`.
    slot: usize,
    /// The order it was armed in, among all timers and sleeps.
    turn: u64,
    /// The worker that holds it, and the next timeout its fiber armed.
    worker: *mut Worker,
    next: *mut Timer,
    /// In a replay (chapter 33.4), the next of the timeouts armed: no
    /// worker holds them, since they fire when the recording says so.
    replayed_next: *mut Timer,
}

/// The timeouts armed in a replay, newest first. Changed under `LOCK`.
static mut REPLAYED_TIMERS: *mut Timer = null_mut();

/// Take the timeout `id` out of the timeouts of a replay; null when it is
/// not there.
///
/// # Safety
/// `LOCK` held.
unsafe fn replayed_timer(id: u64) -> *mut Timer {
    // SAFETY: guaranteed by the caller; the list holds live timers.
    unsafe {
        let mut link = &raw mut REPLAYED_TIMERS;
        while !(*link).is_null() && (**link).id != id {
            link = &raw mut (**link).replayed_next;
        }
        let t = *link;
        if !t.is_null() {
            *link = (*t).replayed_next;
        }
        t
    }
}

/// In a replay, the timeout `id` fires now: the recording holds it here.
/// `LOCK` held.
pub(crate) fn fire_replayed(id: u64) {
    // SAFETY: `LOCK` is held; a timeout of the list is live, and so is
    // its fiber.
    unsafe {
        let t = replayed_timer(id);
        if !t.is_null() {
            forget_timer(t);
            cancel_locked((*t).fiber, (*t).id);
            crate::raw_free(t.cast());
        }
    }
}

/// What waits for a time in a [`Due`]: a sleeping fiber, a timeout.
trait Timed {
    /// When its time comes, then the order it started waiting in.
    fn due(&self) -> (u64, u64);
    fn set_slot(&mut self, slot: usize);
    fn slot(&self) -> usize;
}

impl Timed for Timer {
    fn due(&self) -> (u64, u64) {
        (self.at, self.turn)
    }
    fn set_slot(&mut self, slot: usize) {
        self.slot = slot;
    }
    fn slot(&self) -> usize {
        self.slot
    }
}

impl Timed for Fiber {
    fn due(&self) -> (u64, u64) {
        // SAFETY: a fiber among the sleepers has started and not finished.
        unsafe { ((*self.rest).wake_at, (*self.rest).wake_turn) }
    }
    fn set_slot(&mut self, slot: usize) {
        // SAFETY: as in `due`.
        unsafe { (*self.rest).wake_slot = slot }
    }
    fn slot(&self) -> usize {
        // SAFETY: as in `due`.
        unsafe { (*self.rest).wake_slot }
    }
}

/// Things waiting for their time, the earliest first (a binary heap): a
/// worker may hold a million sleeping fibers, and looks at the earliest
/// each time it schedules. Each thing knows its place, so one that stops
/// waiting early leaves without a search. `LOCK` guards it.
struct Due<T: Timed> {
    items: *mut *mut T,
    len: usize,
    room: usize,
}

impl<T: Timed> Due<T> {
    const fn new() -> Due<T> {
        Due { items: null_mut(), len: 0, room: 0 }
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// When the earliest is due.
    fn first(&self) -> Option<u64> {
        // SAFETY: the first `len` items are live.
        (self.len > 0).then(|| unsafe { (**self.items).due().0 })
    }

    /// # Safety
    /// `at` and `x` are below `len`; the items are live.
    unsafe fn put(&mut self, at: usize, x: *mut T) {
        // SAFETY: guaranteed by the caller.
        unsafe {
            self.items.add(at).write(x);
            (*x).set_slot(at);
        }
    }

    /// # Safety
    /// `at` is below `len`; the items are live.
    unsafe fn up(&mut self, mut at: usize) {
        // SAFETY: guaranteed by the caller; a parent is below its child.
        unsafe {
            let x = self.items.add(at).read();
            while at > 0 {
                let parent = (at - 1) / 2;
                let p = self.items.add(parent).read();
                if (*p).due() <= (*x).due() {
                    break;
                }
                self.put(at, p);
                at = parent;
            }
            self.put(at, x);
        }
    }

    /// # Safety
    /// `at` is below `len`; the items are live.
    unsafe fn down(&mut self, mut at: usize) {
        // SAFETY: guaranteed by the caller; children are checked against
        // `len`.
        unsafe {
            let x = self.items.add(at).read();
            loop {
                let mut child = 2 * at + 1;
                if child >= self.len {
                    break;
                }
                if child + 1 < self.len && (**self.items.add(child + 1)).due() < (**self.items.add(child)).due() {
                    child += 1;
                }
                let c = self.items.add(child).read();
                if (*x).due() <= (*c).due() {
                    break;
                }
                self.put(at, c);
                at = child;
            }
            self.put(at, x);
        }
    }

    /// # Safety
    /// `x` is live, in no `Due`, and stays live while it is in this one.
    unsafe fn add(&mut self, x: *mut T) {
        // SAFETY: guaranteed by the caller; the block holds `room` items.
        unsafe {
            if self.len == self.room {
                let room = (self.room * 2).max(16);
                let items = crate::raw_alloc(room * core::mem::size_of::<*mut T>()).cast::<*mut T>();
                if !self.items.is_null() {
                    core::ptr::copy_nonoverlapping(self.items, items, self.len);
                    crate::raw_free(self.items.cast());
                }
                self.items = items;
                self.room = room;
            }
            self.len += 1;
            self.put(self.len - 1, x);
            self.up(self.len - 1);
        }
    }

    /// Take `x` out; false when it is not in this one.
    ///
    /// # Safety
    /// `x` is live.
    unsafe fn remove(&mut self, x: *mut T) -> bool {
        // SAFETY: guaranteed by the caller; the slot is checked first.
        unsafe {
            let at = (*x).slot();
            if at >= self.len || self.items.add(at).read() != x {
                return false;
            }
            self.len -= 1;
            if at < self.len {
                let last = self.items.add(self.len).read();
                self.put(at, last);
                self.up(at);
                self.down((*last).slot());
            }
            true
        }
    }

    /// The earliest, taken out, when it is due at `now`.
    fn take_due(&mut self, now: u64) -> Option<*mut T> {
        if self.first()? > now {
            return None;
        }
        // SAFETY: there is a first item, and it is live.
        unsafe {
            let x = self.items.read();
            self.remove(x);
            Some(x)
        }
    }

    /// The item for which `found` holds, by a search.
    fn find(&self, found: impl Fn(&T) -> bool) -> Option<*mut T> {
        // SAFETY: the first `len` items are live.
        (0..self.len).map(|i| unsafe { self.items.add(i).read() }).find(|x| found(unsafe { &**x }))
    }
}

/// The order of the next sleep or timeout among all of them: of two due
/// at the same time, the first to wait is the first woken. `LOCK` held.
static mut NEXT_TURN: u64 = 0;

/// A thread of the pool.
#[repr(align(128))]
pub struct Worker {
    /// The thread's own fiber: what it ran before it ran fibers.
    base: Fiber,
    current: *mut Fiber,
    ready_head: *mut Fiber,
    ready_tail: *mut Fiber,
    sleepers: Due<Fiber>,
    /// How many fibers `ready_head` holds.
    ready_len: usize,
    /// How many of them are tasks that have not run yet: any idle carrier may
    /// take one at once ([`ready`], [`steal`]).
    ready_new: usize,
    /// Guards `ready_head`, `ready_tail` and the two counts, and the change
    /// of `idle` to true ([`qlock`]).
    queue_busy: AtomicBool,
    /// Waiting for work, on `cond`: set, with the queue's lock held, only
    /// when the queue is empty.
    idle: bool,
    cond: *mut u8,
    /// A fiber that finished and is being switched away from.
    zombie: *mut Fiber,
    /// The fiber this carrier last switched away from, marked off the
    /// carrier once the switch is done.
    previous: *mut Fiber,
    /// What runs when a fiber finishes and no other is ready.
    idler: *mut Fiber,
    /// Its idle fiber runs because a fiber finished.
    ended: bool,
    /// Its idle fiber runs in place of a fiber that looked for work already
    /// (`spin`), and goes to sleep without another look.
    looked: bool,
    /// The timeouts of this worker's fibers.
    timers: Due<Timer>,
    /// No sooner than the first of `sleepers` and `timers` is due, on
    /// [`clock`]'s time; `u64::MAX` when none waits. Written under `LOCK`,
    /// read without it by [`cancelled`]: until then, a fiber of this
    /// worker that checks for cancellation has nothing to wake.
    due: AtomicU64,
    /// When its current fiber started running, on `sys::now`'s clock.
    slice_start: u64,
    /// When a fiber was last about to answer a client here
    /// ([`let_ready_go_first`]).
    answered: u64,
    /// How often it looked at the sockets itself ([`look_at_parts`]).
    looks: u32,
    /// `SMALL` bytes for a read of the running fiber ([`scratch`]), or null.
    scratch: *mut u8,
    /// The time as last read for it, by the fiber that queued one here or
    /// by the ticker: at most a tick old while others wait. A switch
    /// starts its slice from it instead of reading the clock, which costs
    /// as much as the switch.
    time: AtomicU64,
    /// Its current fiber ran past its slice while others wait: it yields
    /// at its next poll (chapter 11.1).
    preempt: bool,
    /// The top of the stack C calls run on, found at the first one (see
    /// [`c_stack_top`]), and how many C calls run on it now (chapter 15.8).
    ffi_stack: *mut u8,
    ffi_depth: usize,
    /// How many times its fiber took the thread for itself
    /// ([`dovy_rt_own_thread_enter`]).
    own: usize,
    /// When the outermost of them started, in [`sys::ticks`].
    ffi_since: u64,
    /// Where the running fiber's stack was when it called C.
    ffi_sp: usize,
    /// Where the stack of the parked fiber is on which the idle carrier
    /// waits: that fiber has not left it, and saved no stack pointer.
    idle_sp: AtomicUsize,
    /// Compiled code was told to use no pool (`apply_mode`).
    no_pool: AtomicBool,
    /// This carrier's thread, for `sys::interrupt`; 0 before it started.
    thread: AtomicUsize,
    /// The profiler's last look at this carrier.
    sample: crate::sampler::Sample,
    /// A thread the runtime started, parked for good in `worker_main`:
    /// what is left of its own stack is free for C calls.
    own_stack: bool,
    /// The stacks of finished fibers it keeps to itself, linked as those of
    /// `KEPT_TOP`, and how many ([`own_take`]).
    stacks: *mut u8,
    stacks_kept: usize,
    /// The records of fibers and the [`Rest`]s it keeps for its next ones.
    fibers: Shelf,
    rests: Shelf,
    /// The small blocks this thread keeps for reuse.
    pool: crate::pool::Pool,
    /// Outside the pool (the dedicated thread, a simulation): never
    /// steals, is never stolen from and is never preempted.
    pinned: bool,
    /// The simulation it runs, if any (chapter 19.9).
    sim: *mut Sim,
    /// The next worker outside the pool, for searches of every timer.
    next_pinned: *mut Worker,
    /// How long this carrier looks for work before it sleeps, in
    /// nanoseconds: doubled when a spin found work, halved when it did
    /// not ([`spin`]).
    spin_nanos: u64,
    /// The time of this carrier's spins to a burst's end that ended with a
    /// new task, and of the others, in nanoseconds, decaying ([`spin`]).
    burst_found: u64,
    burst_missed: u64,
    /// What this carrier counted (chapter 20.10), written only by it.
    counters: [AtomicU64; crate::counters::N],
    /// Running a part of a parallel loop for another carrier's fiber
    /// ([`dovy_rt_parallel`]): no preemption meanwhile.
    in_job: bool,
    /// The last value of `SHARED_LOOP` this carrier found no index left in.
    job_seen: *mut Shared,
    /// How many parallel loops it started, for the number of the next one.
    jobs: usize,
    /// A replacement carrier ([`stand_in`]), not one of the pool's.
    spare: bool,
    /// A replacement that stands in for a carrier foreign code holds:
    /// otherwise fibers that become ready on it go to the pool. Changed
    /// with `LOCK` held.
    lent: bool,
    /// The start of the foreign call the ticker last saw on this carrier
    /// (`ffi_since`; 0 for none), when it first saw it, and whether that
    /// is [`FOREIGN_LONG`] ago. Changed with `LOCK` held.
    call_seen: u64,
    call_from: u64,
    call_long: bool,
    /// For [`readers_left`]: it may still be reading a `lazy let` as it
    /// was, and how many switches it had made by then. Changed with `LOCK`
    /// held.
    reading: bool,
    switches: u64,
    /// It reached a poll since.
    polled: AtomicBool,
    /// Its counters of the processor ([`crate::hardware`]).
    #[cfg(any(target_os = "linux", target_os = "android"))]
    hardware: crate::hardware::Place,
}

/// A deterministic simulation (chapter 19.9): a carrier of its own whose
/// fibers see a virtual clock that jumps to the next timer whenever none
/// is ready, and run in an order its seed picks.
struct Sim {
    /// The virtual monotonic clock, in nanoseconds.
    now: u64,
    /// The wall clock when the virtual one read 0.
    wall_base: i64,
    /// The state of the seeded choice of the next fiber.
    rng: u64,
    /// Pick the next ready fiber by the seed instead of in order.
    shuffle: bool,
    /// The fibers started on it that have not finished.
    fibers: usize,
    /// The next carrier free for another simulation.
    free_next: *mut Worker,
}

extern "C" fn no_entry(_: *mut u8) {}

const fn thread_fiber() -> Fiber {
    Fiber {
        sp: null_mut(),
        stack: null_mut(),
        entry: no_entry,
        arg: null_mut(),
        done: false,
        waiter: null_mut(),
        next: null_mut(),
        worker: null_mut(),
        exited: AtomicBool::new(false),
        cancel: 0,
        parked: Park::None,
        cond: AtomicPtr::new(null_mut()),
        awaited: AtomicPtr::new(null_mut()),
        on_fd: AtomicBool::new(false),
        shield: 0,
        cancelling: AtomicBool::new(false),
        queued_cancel: 0,
        off_cpu: false,
        ready_at: 0,
        woken_at: 0,
        context: null_mut(),
        id: 0,
        listed_next: null_mut(),
        listed_prev: null_mut(),
        lock_since: AtomicU64::new(0),
        owner: null_mut(),
        owner_region: 0,
        in_cleanup: false,
        sibling_next: null_mut(),
        sibling_prev: null_mut(),
        tasks: null_mut(),
        fresh: false,
        handed: false,
        group: null_mut(),
        lent: null_mut(),
        lent_next: null_mut(),
        waits: false,
        settles: false,
        number: 0,
        rest: null_mut(),
        leaves: false,
    }
}

const fn no_rest() -> Rest {
    Rest {
        parent: 0,
        wake_at: 0,
        wake_slot: 0,
        asked_next: null_mut(),
        same_key: 0,
        ring_out: 0,
        ring_tight: false,
        woke_m: null_mut(),
        woke_key: 0,
        same_next: null_mut(),
        same_prev: null_mut(),
        wake_turn: 0,
        dying: crate::cycles::Blocks::new(),
        destroying: false,
        closing: 0,
        cycles: crate::cycles::State::new(),
        c_strings: null_mut(),
        fs_status: 0,
        taken: 0,
        home: null_mut(),
        scope: null_mut(),
        held_until: AtomicU64::new(0),
        queue_last: null_mut(),
        err_sites: [core::ptr::null(); ERR_SITES],
        err_count: 0,
        depths: [0; 2],
        later: crate::cycles::Blocks::new(),
        moving: null_mut(),
        joins: null_mut(),
        pins: 0,
        foreign: 0,
        region: 0,
        regions: 0,
        failing: 0,
        timers: null_mut(),
        task_failure: [null_mut(); 2],
        task_failure_region: [0; 2],
        shield_from: 0,
        held_cancel: 0,
        held_queued: 0,
        held: 0,
        short: false,
        lost: 0,
    }
}

/// The memory of fibers and of their [`Rest`]s that carriers hand on.
static FIBERS: Batches = Batches::new();
static RESTS: Batches = Batches::new();

/// Memory for a fiber's record.
fn fiber_new() -> *mut Fiber {
    let w = worker();
    // SAFETY: the shelf of this thread's worker, which only it uses.
    unsafe { records::take(if w.is_null() { null_mut() } else { &raw mut (*w).fibers }, &FIBERS) }
}

/// Give back the record [`fiber_new`] gave.
///
/// # Safety
/// `f` has finished and left its stack, and nothing uses it any more.
unsafe fn fiber_free(f: *mut Fiber) {
    let w = worker();
    // SAFETY: as in `fiber_new`; the rest is guaranteed by the caller.
    unsafe {
        core::ptr::drop_in_place(f);
        records::give(if w.is_null() { null_mut() } else { &raw mut (*w).fibers }, &FIBERS, f);
    }
}

/// A new [`Rest`], for a fiber about to start.
fn rest_new() -> *mut Rest {
    let w = worker();
    // SAFETY: as in `fiber_new`; the memory is for a `Rest`.
    unsafe {
        let r = records::take::<Rest>(if w.is_null() { null_mut() } else { &raw mut (*w).rests }, &RESTS);
        r.write(no_rest());
        r
    }
}

/// Give back what [`rest_new`] gave, once the fiber has finished and left
/// its stack.
///
/// # Safety
/// Nothing uses `r` any more.
unsafe fn rest_give(r: *mut Rest) {
    let w = worker();
    // SAFETY: as in `fiber_new`; the rest is guaranteed by the caller.
    unsafe {
        // It asked to join another's thread, and ended without a wait to
        // take it there.
        if !(*r).joins.is_null() {
            JOINING.fetch_sub(1, Ordering::SeqCst);
        }
        core::ptr::drop_in_place(r);
        records::give(if w.is_null() { null_mut() } else { &raw mut (*w).rests }, &RESTS, r);
    }
}

/// Take over what the fiber `f` left ([`Fiber::leaves`]).
///
/// # Safety
/// `f` has finished, the current fiber saw it `done`, and waits for it alone.
unsafe fn adopt_left(f: *mut Fiber) {
    // SAFETY: guaranteed by the caller; its carrier leaves the `Rest` of a
    // fiber that `leaves` something alone.
    unsafe {
        if (*f).leaves {
            crate::cycles::adopt(&raw mut (*(*f).rest).cycles);
        }
    }
}

/// Free what a finished fiber left for the one that waited for it.
///
/// # Safety
/// `f` has finished and left its stack, and nothing else uses it.
unsafe fn rest_free(f: *mut Fiber) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let r = core::mem::replace(&mut (*f).rest, null_mut());
        if !r.is_null() {
            rest_give(r);
        }
    }
}

// SAFETY (for every `static mut` below): set once by `init` on the main
// thread before any other thread exists, or changed only with `LOCK` held.
static mut WORKERS: *mut Worker = null_mut();
static mut COUNT: usize = 0;
/// How many threads of the pool run.
static mut STARTED: usize = 1;
/// The lock over the scheduler's state.
static mut LOCK: *mut u8 = null_mut();
/// Workers not waiting for work.
static mut RUNNING: usize = 1;
/// Replacement carriers not waiting for work: counted apart, since
/// `RUNNING` below `STARTED` says that a carrier of the pool is idle.
static mut SPARES_RUNNING: usize = 0;
/// Fibers asleep on any worker.
static mut SLEEPING: usize = 0;
/// Timeouts armed on any worker.
static mut TIMERS: usize = 0;
/// The fibers asleep until the program is asked to end, through
/// `asked_next` ([`sleep_until_asked`]). Changed with `LOCK` held.
static mut ASKED_WAITERS: *mut Fiber = null_mut();
/// The number of the next timeout.
static mut NEXT_TIMER: u64 = 1;
/// A carrier found every fiber waiting, and is ending the program.
static mut DEADLOCKED: bool = false;
/// Blocking calls queued for, or running on, the I/O threads.
static mut IO_PENDING: usize = 0;
/// Fibers waiting for a descriptor (see [`wait_fd`]): the sum of what each
/// carrier counted, up as one starts to wait and down as it wakes one,
/// which may be less than nothing. Each has cache lines of its own: a
/// server's fibers write it with every wait.
static FD_WAITING: [Apart<AtomicUsize>; FD_COUNTS] = [const { Apart(AtomicUsize::new(0)) }; FD_COUNTS];
const FD_COUNTS: usize = 64;

/// The count this carrier changes.
fn fd_waits() -> &'static AtomicUsize {
    &FD_WAITING[carrier_number() % FD_COUNTS].0
}

/// How many fibers wait for a descriptor. Exact with `LOCK` held while no
/// carrier runs a fiber; otherwise as of some moment for each.
fn fd_waiting() -> usize {
    FD_WAITING.iter().fold(0usize, |n, c| n.wrapping_add(c.0.load(Ordering::SeqCst)))
}
/// Sources outside Dovy that may still make a fiber ready: the goroutines
/// that move values between Go channels and Dovy channels (chapter
/// 15.11). While there are any, an idle pool is no deadlock.
static mut EXTERNAL: usize = 0;
/// The queue of blocking calls, oldest first.
static mut IO_HEAD: *mut Job = null_mut();
static mut IO_TAIL: *mut Job = null_mut();
/// I/O threads started, and those waiting for a call.
static mut IO_THREADS: usize = 0;
static mut IO_IDLE: usize = 0;
/// The calls in the queue that no I/O thread has taken yet, and the I/O
/// threads started that have not reached the queue yet.
static mut IO_QUEUED: usize = 0;
static mut IO_STARTING: usize = 0;
static mut IO_COND: *mut u8 = null_mut();
/// The preemption ticker: started with the pool, waiting on `TICK_COND`;
/// `TICKER_IDLE` says it waits until a fiber is made ready.
static mut TICKER_STARTED: bool = false;
static TICKER_IDLE: AtomicBool = AtomicBool::new(false);
static mut TICK_COND: *mut u8 = null_mut();

/// Set while some carrier's fiber should yield: compiled code reads it at
/// every function entry and loop back-edge, and calls
/// [`dovy_rt_preempt_poll`] when it is set (chapter 11.1).
#[unsafe(no_mangle)]
pub static dovy_rt_preempt: AtomicU8 = AtomicU8::new(0);

/// How long a fiber runs while others wait before it is preempted, and
/// how often the ticker looks.
const SLICE: u64 = 10_000_000;
const TICK: u64 = 2_000_000;
/// How long the ticker keeps ticking after its queues were last busy,
/// before it waits to be told of a ready fiber.
const TICKER_LINGER: u64 = 100_000_000;
/// The most I/O threads: past it, calls wait in the queue. Calls on files
/// are short and seldom need more than a few; a read of a started
/// program's output or a wait for it holds its thread for as long as the
/// program takes, and each of those needs one.
const IO_MAX: usize = 1024;

/// One more (`delta` 1) or one less (-1) source outside Dovy that may make
/// a fiber ready, such as a goroutine that calls into Dovy to send on a
/// channel (`src/std/golang`, chapter 15.11).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_external(delta: i64) {
    if crate::record::on() {
        crate::record::outside(b"a thread outside Dovy that wakes fibers (a platform thread is not ordered)");
    }
    lock();
    // SAFETY: `EXTERNAL` changes only with `LOCK` held.
    unsafe {
        EXTERNAL = (EXTERNAL as i64 + delta).max(0) as usize;
    }
    unlock();
}

/// Set up the main thread as the first worker. Called before `main`.
pub fn init() {
    make_workers();
    // SAFETY: one thread so far.
    unsafe {
        sys::worker_set(WORKERS.cast());
        (*WORKERS).thread.store(sys::thread_id(), Ordering::Relaxed);
        #[cfg(any(target_os = "linux", target_os = "android"))]
        crate::hardware::thread_starts(&(*WORKERS).hardware);
    }
    INIT.store(2, Ordering::Release);
    publish_pool();
}

/// Let generated code use this worker thread's pool directly.
fn publish_pool() {
    let pool = if crate::counts_live() || crate::watch::sees_allocations() { null_mut() } else { pool() };
    sys::pool_slot_set(pool.cast());
}

/// Let compiled code on this carrier use its pool, or not while
/// allocations are recorded, if that changed ([`crate::watch`]).
#[inline]
fn apply_mode(w: *mut Worker) {
    let on = crate::watch::sees_allocations();
    // SAFETY: this thread's worker.
    let applied = unsafe { &(*w).no_pool };
    if applied.load(Ordering::Relaxed) != on {
        applied.store(on, Ordering::Relaxed);
        publish_pool();
    }
}

/// Have the carriers that compute call [`apply_mode`] at their next poll;
/// the others do as they switch or wake.
pub(crate) fn tell_mode() {
    dovy_rt_preempt.store(1, Ordering::SeqCst);
}

/// The return addresses in Dovy code of the running fiber, innermost
/// first, into `out` from `from` on; where they end.
pub(crate) fn own_frames(out: &mut [usize; crate::diag::DEPTH], from: usize) -> usize {
    own_frames_at(out, from, 0)
}

/// The same from the frame record at `fp`, or 0 to search for the first.
/// On Windows the system's unwinder finds them all.
#[cfg(windows)]
pub(crate) fn own_frames_at(out: &mut [usize; crate::diag::DEPTH], from: usize, _fp: usize) -> usize {
    crate::trace::own_frames(out, from)
}

/// The frame pointer of the function this is put into, which the runtime is
/// built to keep (`dovy_cli`'s `build.rs`; macOS always does).
#[cfg(not(windows))]
#[inline(always)]
fn frame_pointer() -> usize {
    #[cfg(target_arch = "aarch64")]
    {
        let fp: usize;
        // SAFETY: reads a register.
        unsafe { core::arch::asm!("mov {}, x29", out(reg) fp, options(nomem, nostack, preserves_flags)) };
        fp
    }
    #[cfg(target_arch = "x86_64")]
    {
        let fp: usize;
        // SAFETY: reads a register.
        unsafe { core::arch::asm!("mov {}, rbp", out(reg) fp, options(nomem, nostack, preserves_flags)) };
        fp
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    0
}

/// The same from the frame record at `fp`, or 0 for the first: the runtime's
/// own records lead to it, and it is searched for where they do not, as when
/// C runs on another stack.
#[cfg(not(windows))]
pub(crate) fn own_frames_at(out: &mut [usize; crate::diag::DEPTH], from: usize, fp: usize) -> usize {
    let here = 0u8;
    let w = worker();
    if w.is_null() {
        return from;
    }
    // SAFETY: this thread's worker; `bounds` gives words of a stack.
    unsafe {
        // The record of this function may lie below its variables (on Arm).
        let (own, record) = (&raw const here as usize, frame_pointer());
        let own = if own.wrapping_sub(record) < 4096 { record } else { own };
        let (sp, mut fp, high, _) = bounds(w, own, fp);
        if fp == 0 && sp == own {
            fp = crate::walk::record(crate::trace::code(), sp, record, high);
        }
        crate::diag::walk(sp, fp, high, out, from)
    }
}

/// 0 before the runtime is set up, 1 while a thread sets it up, 2 after.
static INIT: AtomicU8 = AtomicU8::new(0);

/// In a C library, no thread of the host is a worker: the pool runs the
/// fibers, and an idle pool is no deadlock (chapter 15.2).
static mut LIBRARY: bool = false;

/// Set up the runtime the first time C calls into a Dovy library, from
/// whichever thread that is: every worker gets a thread of its own.
pub fn init_library() {
    if INIT.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        crate::start_counting();
        crate::counters::init();
        crate::hash_init();
        crate::cycles::dovy_rt_use_cycles();
        make_workers();
        // Makes the slot that holds each thread's worker while no other
        // thread is there: the pool's threads all set theirs at once, and
        // two that made the slot together would lose one's worker.
        sys::worker_set(null_mut());
        crate::io::init();
        // SAFETY: only this thread runs runtime code until `INIT` is 2.
        unsafe {
            LIBRARY = true;
            STARTED = 0;
            RUNNING = 0;
            lock();
            start_pool();
            unlock();
        }
        INIT.store(2, Ordering::Release);
    }
    while INIT.load(Ordering::Acquire) != 2 {
        core::hint::spin_loop();
    }
}

/// A call from a thread Dovy did not start: the fiber running it and the
/// waiting thread's condition.
struct Visit {
    entry: extern "C" fn(*mut u8),
    arg: *mut u8,
    done: bool,
    cond: *mut u8,
}

/// Run `entry(arg)` on a temporary fiber of the pool while this thread,
/// which Dovy did not start, waits for it (chapter 15.8).
pub fn run_foreign(entry: extern "C" fn(*mut u8), arg: *mut u8) {
    init_library();
    // SAFETY: `FOREIGN` is set by `make_workers`; the condition is this
    // thread's own, made once.
    let cond = unsafe {
        let mut c = sys::tls_get(FOREIGN);
        if c.is_null() {
            c = sys::cond_new();
            sys::tls_set(FOREIGN, c);
        }
        c
    };
    let mut visit = Visit { entry, arg, done: false, cond };
    let stack = stack_take();
    if stack.is_null() {
        crate::fail_plain(b"no memory for another fiber's stack (each takes a mapping of its own, and the system limits how many a process has)");
    }
    let f = fiber_new();
    lock();
    // SAFETY: as in `dovy_rt_fiber_start`; `LOCK` is held, and `visit`
    // outlives the fiber, which this thread waits for.
    unsafe {
        start_pool();
        let w = WORKERS.add(NEXT_VISIT % STARTED.max(1));
        NEXT_VISIT += 1;
        let arg = (&raw mut visit).cast();
        f.write(Fiber { stack, entry: visit_main, arg, worker: w, off_cpu: true, rest: rest_new(), ..thread_fiber() });
        (*f).sp = initial_frame(stack, stack.add(STACK_SIZE), f);
        short_lock(&LISTED_BUSY);
        list_fiber(f);
        LISTED_BUSY.store(false, Ordering::Release);
        valgrind_stack(stack, stack.add(STACK_SIZE));
        make_ready(f);
        while !core::ptr::read_volatile(&raw const visit.done) {
            signal_now();
            stats::releasing();
            sys::cond_wait(cond, LOCK, None);
            stats::acquired(stats::taking(line!()));
        }
        unlock();
        while !(*f).exited.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // Blocks that may be in cycles stay with the fiber's state, which
        // ends here: cycles made by one call from C are not collected.
        short_lock(&LISTED_BUSY);
        unlist_fiber(f);
        LISTED_BUSY.store(false, Ordering::Release);
        if !(*f).stack.is_null() {
            stack_give((*f).stack);
        }
        rest_free(f);
        fiber_free(f);
    }
}

static mut NEXT_VISIT: usize = 0;
static mut FOREIGN: usize = 0;

extern "C" fn visit_main(arg: *mut u8) {
    let v = arg.cast::<Visit>();
    // SAFETY: `run_foreign` waits for this fiber, so `v` is alive.
    unsafe {
        ((*v).entry)((*v).arg);
        lock();
        (*v).done = true;
        signal_later((*v).cond);
        unlock();
    }
}

/// The workers, with none of them started.
fn make_workers() {
    let n = threads_wanted();
    let workers = worker_memory(n);
    // SAFETY: one thread so far; `workers` has room for `n` workers.
    unsafe {
        for i in 0..n {
            new_worker(workers.add(i));
        }
        WORKERS = workers;
        COUNT = n;
        LOCK = sys::lock_new();
        IO_COND = sys::cond_new();
        TICK_COND = sys::cond_new();
        FOREIGN = sys::tls_new();
    }
}

/// Room for `n` workers, never given back.
fn worker_memory(n: usize) -> *mut Worker {
    let align = core::mem::align_of::<Worker>();
    let p = crate::raw_alloc(core::mem::size_of::<Worker>() * n + align);
    // SAFETY: at most `align` bytes on, which were asked for.
    unsafe { p.add(p.align_offset(align)).cast() }
}

/// Lay out a worker at `w`, with its thread not started.
///
/// # Safety
/// `w` must have room for a `Worker`.
unsafe fn new_worker(w: *mut Worker) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        w.write(Worker {
            base: Fiber { rest: rest_new(), ..thread_fiber() },
            current: null_mut(),
            ready_head: null_mut(),
            ready_tail: null_mut(),
            sleepers: Due::new(),
            ready_len: 0,
            ready_new: 0,
            queue_busy: AtomicBool::new(false),
            idle: false,
            cond: sys::cond_new(),
            zombie: null_mut(),
            previous: null_mut(),
            idler: null_mut(),
            ended: false,
            looked: false,
            timers: Due::new(),
            due: AtomicU64::new(u64::MAX),
            slice_start: 0,
            answered: 0,
            looks: 0,
            scratch: null_mut(),
            time: AtomicU64::new(0),
            preempt: false,
            ffi_stack: null_mut(),
            ffi_depth: 0,
            own: 0,
            ffi_since: 0,
            ffi_sp: 0,
            idle_sp: AtomicUsize::new(0),
            no_pool: AtomicBool::new(false),
            thread: AtomicUsize::new(0),
            sample: crate::sampler::Sample::new(),
            own_stack: false,
            stacks: null_mut(),
            stacks_kept: 0,
            fibers: Shelf::new(),
            rests: Shelf::new(),
            pool: crate::pool::Pool::new(),
            pinned: false,
            sim: null_mut(),
            next_pinned: null_mut(),
            spin_nanos: SPIN_NANOS,
            burst_found: BURST_CREDIT,
            burst_missed: 0,
            counters: crate::counters::new(),
            in_job: false,
            job_seen: null_mut(),
            jobs: 0,
            spare: false,
            lent: false,
            call_seen: 0,
            call_from: 0,
            call_long: false,
            reading: false,
            switches: 0,
            polled: AtomicBool::new(false),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            hardware: crate::hardware::Place::new(),
        });
        (*w).base.worker = w;
        (*w).current = &raw mut (*w).base;
    }
}

// --------------------------------------------------- replacement carriers
//
// Foreign code cannot be preempted, so a carrier inside a call that runs
// long is lost to the other fibers, and with every carrier lost a program
// whose foreign code waits for Dovy (a callback made by another thread)
// would never go on. Another carrier stands in for each one lost (chapter
// 11.11), so that as many as the pool has run fibers.
//
// A carrier is lost, or away, in three cases:
//
// - Its thread is inside a foreign call for [`FOREIGN_LONG`]. Only the
//   ticker looks for that, and it looks only while a fiber waits for a
//   carrier: a foreign call pays nothing, and a program with nothing ready
//   has no more wake-ups.
// - Its fiber parked in a callback. The foreign frames below may hold a
//   lock the runtime cannot see, and a fiber that then wanted it here would
//   block the only thread that can let it go: until the foreign call
//   returns, the carrier runs only fibers that cannot run elsewhere.
// - Its fiber took the thread for itself ([`dovy_rt_own_thread_enter`]).
//
// Fibers under foreign frames never move; only those that could be stolen
// go to the replacement.

/// How long the ticker sees one foreign call go on before another carrier
/// takes over. It looks every [`TICK`] while a fiber waits, so the fibers
/// behind a long call wait for two looks at most, about 4 ms.
const FOREIGN_LONG: u64 = 1_000_000;

/// The most replacement carriers: past it, fibers wait for a carrier as
/// long as the foreign calls take. Each is a thread.
const SPARES_MAX: usize = 64;

/// The replacement carriers started so far. They are kept for the next
/// long call. Both change with `LOCK` held; an entry never changes.
static mut SPARES: [*mut Worker; SPARES_MAX] = [null_mut(); SPARES_MAX];
static mut SPARE_COUNT: usize = 0;
/// No thread could be started for one: not tried again.
static mut SPARES_REFUSED: bool = false;

/// The carriers started: the pool's, then the replacements. `LOCK` held.
fn carriers() -> impl Iterator<Item = *mut Worker> {
    // SAFETY: `LOCK` is held; workers live for the program.
    unsafe { (0..STARTED).map(|i| WORKERS.add(i)).chain((0..SPARE_COUNT).map(|i| SPARES[i])) }
}

/// Whether foreign frames are on `w`'s stacks, so that it runs only fibers
/// that cannot run elsewhere. Exact on the thread of `w`, and for an idle
/// carrier; otherwise a hint.
#[inline]
unsafe fn under_foreign(w: *mut Worker) -> bool {
    // SAFETY: a worker lives as long as the program.
    unsafe {
        (core::ptr::read_volatile(&raw const (*w).ffi_depth) > 0 || core::ptr::read_volatile(&raw const (*w).own) > 0)
            && !(*w).pinned
    }
}

/// Whether `w` is lost to the fibers that wait for a carrier. A hint
/// without `LOCK`.
#[inline]
unsafe fn away(w: *mut Worker) -> bool {
    // SAFETY: a worker lives as long as the program.
    unsafe {
        under_foreign(w)
            && (core::ptr::read_volatile(&raw const (*w).own) > 0
                || core::ptr::read_volatile(&raw const (*w).idle)
                || (core::ptr::read_volatile(&raw const (*w).call_long)
                    && core::ptr::read_volatile(&raw const (*w).ffi_since)
                        == core::ptr::read_volatile(&raw const (*w).call_seen)))
    }
}

/// Whether `w` should be given no fiber that can run elsewhere: it is away,
/// or a replacement no longer needed.
#[inline]
unsafe fn shunned(w: *mut Worker) -> bool {
    // SAFETY: a worker lives as long as the program.
    unsafe { ((*w).spare && !core::ptr::read_volatile(&raw const (*w).lent)) || away(w) }
}

/// Whether the ready fiber `f` can run on another carrier than its own: it
/// is off that one's stack, and neither a thread's own fiber, which runs on
/// its thread's stack, nor inside a callback from C, which stays where C
/// called it.
unsafe fn can_move(f: *mut Fiber) -> bool {
    // SAFETY: `f` is a live fiber only the caller reaches, or in a queue
    // whose lock is held.
    unsafe { off_cpu(f).load(Ordering::SeqCst) && ((*f).fresh || (!(*f).stack.is_null() && (*(*f).rest).pins == 0)) }
}

/// Note how long `w` has been in its foreign call. For the ticker, with
/// `LOCK` held.
unsafe fn look_at_call(w: *mut Worker, now: u64) {
    // SAFETY: `LOCK` is held; racy reads of what the thread of `w` writes.
    // `ffi_since` is written after `ffi_depth`, so what is read may be the
    // start of the call before, which was not under way for long either
    // unless it was seen so.
    unsafe {
        let since = if under_foreign(w) && !(*w).idle && !core::ptr::read_volatile(&raw const (*w).in_job) {
            core::ptr::read_volatile(&raw const (*w).ffi_since)
        } else {
            0
        };
        if since != (*w).call_seen {
            (*w).call_seen = since;
            (*w).call_from = now;
        }
        (*w).call_long = since != 0 && now.saturating_sub((*w).call_from) >= FOREIGN_LONG;
    }
}

/// The carrier that fibers of a carrier that is away go to: an idle one of
/// the pool; else, while fewer carriers than the pool has can run fibers, a
/// replacement, woken by the caller if it is idle; else the one with the
/// fewest ready fibers. Null when every carrier is away and no more can be
/// started. `leaving` is about to be away, or null. `LOCK` held.
unsafe fn stand_in(leaving: *mut Worker) -> *mut Worker {
    // SAFETY: `LOCK` is held.
    unsafe {
        let (mut least, mut unused) = (null_mut::<Worker>(), null_mut::<Worker>());
        let mut present = 0;
        for w in carriers() {
            if w == leaving || away(w) {
                continue;
            }
            if (*w).spare && !(*w).lent {
                if !under_foreign(w) {
                    unused = w;
                }
                continue;
            }
            if (*w).idle {
                return w;
            }
            present += 1;
            if least.is_null() || (*w).ready_len < (*least).ready_len {
                least = w;
            }
        }
        if present >= STARTED {
            return least;
        }
        if unused.is_null() && SPARE_COUNT < SPARES_MAX && !SPARES_REFUSED {
            let w = worker_memory(1);
            new_worker(w);
            (*w).spare = true;
            if sys::thread_spawn(worker_main, w.cast()) {
                SPARES[SPARE_COUNT] = w;
                SPARE_COUNT += 1;
                SPARES_RUNNING += 1;
                unused = w;
            } else {
                SPARES_REFUSED = true;
                rest_free(&raw mut (*w).base);
                crate::raw_free(w.cast());
            }
        }
        if unused.is_null() {
            return least;
        }
        (*unused).lent = true;
        unused
    }
}

/// Move the ready fibers of `w` that can run elsewhere, which is away or
/// about to be, to another carrier; whether any moved. `LOCK` held.
unsafe fn relieve(w: *mut Worker, leaving: bool) -> bool {
    // SAFETY: `LOCK` is held; a queue is read under its lock.
    unsafe {
        qlock(w);
        let mut f = (*w).ready_head;
        while !f.is_null() && !can_move(f) {
            f = (*f).next;
        }
        qunlock(w);
        if f.is_null() {
            return false;
        }
        let to = stand_in(if leaving { w } else { null_mut() });
        !to.is_null() && to != w && hand_over(w, to, usize::MAX)
    }
}

/// Move up to `most` ready fibers of `from` to `to`, and wake it if it is
/// idle; whether any moved. `LOCK` held.
unsafe fn hand_over(from: *mut Worker, to: *mut Worker, most: usize) -> bool {
    // SAFETY: `LOCK` is held.
    unsafe {
        let moved = take_over(from, to, most);
        if (*to).idle {
            if moved {
                wake(to);
            } else {
                (*to).lent = false;
            }
        }
        moved
    }
}

/// What the ticker does for the replacements once it looked at every
/// carrier: a fiber that waits behind a busy carrier goes to a replacement
/// while one is missing, and replacements beyond those needed give their
/// fibers back. Whether one still runs a fiber it has to give back. `LOCK`
/// held.
unsafe fn balance_spares(now: u64) -> bool {
    // SAFETY: `LOCK` is held; a queue is read under its lock.
    unsafe {
        let mut present = 0;
        let (mut behind, mut most) = (null_mut::<Worker>(), 0);
        for w in carriers() {
            if away(w) || ((*w).spare && !(*w).lent) {
                continue;
            }
            present += 1;
            qlock(w);
            let len = (*w).ready_len;
            let waits = len > most && now.saturating_sub((*(*w).ready_head).ready_at) > STEAL_AFTER_NANOS;
            qunlock(w);
            if waits && !(*w).idle {
                (behind, most) = (w, len);
            }
        }
        if present < STARTED && !behind.is_null() {
            let to = stand_in(null_mut());
            if !to.is_null() && to != behind {
                hand_over(behind, to, most.div_ceil(2));
            }
        }
        let mut left = false;
        for i in 0..SPARE_COUNT {
            let w = SPARES[i];
            if (*w).idle || under_foreign(w) {
                continue;
            }
            if (*w).lent {
                if present <= STARTED {
                    continue;
                }
                present -= 1;
                (*w).lent = false;
            }
            relieve(w, false);
            // Its fiber leaves at its next poll.
            (*w).preempt = true;
            left = true;
        }
        left
    }
}

// ------------------------------------------------------- dedicated thread
//
/// The running fiber takes its thread for itself until
/// [`dovy_rt_own_thread_leave`]: it stays on it, and the fibers that could
/// run elsewhere do, on a carrier that stands in for this one. For a fiber
/// that owes someone an answer in time, such as the one of a window, whose
/// thread the system shares out by its own rules: behind the tasks of a
/// program it would wait a time slice for each. 1 when it did; 0 where the
/// carrier is none of the pool's.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread_enter() -> u8 {
    if INIT.load(Ordering::Acquire) != 2 {
        return 0;
    }
    let w = worker();
    if w.is_null() {
        return 0;
    }
    lock();
    // SAFETY: `LOCK` is held; this thread's worker and its running fiber.
    unsafe {
        if (*w).pinned || !(*w).sim.is_null() || (*w).current.is_null() {
            unlock();
            return 0;
        }
        (*(*(*w).current).rest).pins += 1;
        (*w).own += 1;
        // What waits behind this fiber already.
        relieve(w, false);
    }
    unlock();
    1
}

/// The running fiber's thread, for [`dovy_rt_own_thread_join`]; 0 when it
/// is not the fiber's own.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread() -> i64 {
    let w = worker();
    // SAFETY: this thread's worker.
    if w.is_null() || unsafe { (*w).own == 0 } { 0 } else { w as i64 }
}

/// The running fiber goes on on `thread`, which another fiber took for
/// itself, from its next wait on, and stays there until it ends: it runs
/// while that one waits, or yields after its time slice. 1 when it will.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread_join(thread: i64) -> u8 {
    let w = worker();
    if w.is_null() {
        return 0;
    }
    lock();
    // SAFETY: `LOCK` is held; this thread's worker and its running fiber,
    // and a carrier of the pool, which lives as long as it.
    let joins = unsafe {
        let me = (*w).current;
        let to = carriers().find(|c| *c as i64 == thread && (**c).own > 0);
        let stays =
            me.is_null() || (*me).stack.is_null() || (*(*me).rest).pins > 0 || !(*w).sim.is_null() || (*w).pinned;
        match to.filter(|_| !stays) {
            Some(to) => {
                (*(*me).rest).pins += 1;
                (*(*me).rest).joins = to;
                JOINING.fetch_add(1, Ordering::SeqCst);
                1
            }
            None => 0,
        }
    };
    unlock();
    joins
}

/// How many fibers wait to go on on another's thread ([`Rest::joins`]).
static JOINING: AtomicUsize = AtomicUsize::new(0);

/// Send the fiber `f`, which has just been woken, to the thread it joins.
/// It stays where it is while it has not left its stack there: its next
/// wait takes it along.
///
/// # Safety
/// `f` is a live fiber in no queue, which only the caller reaches.
#[cold]
unsafe fn join_thread(f: *mut Fiber) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        // A fiber that has not started has no `Rest`, and joins nothing.
        if (*f).rest.is_null() {
            return;
        }
        let to = (*(*f).rest).joins;
        if !to.is_null() && off_cpu(f).load(Ordering::SeqCst) {
            (*(*f).rest).joins = null_mut();
            (*f).worker = to;
            JOINING.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The end of [`dovy_rt_own_thread_enter`], by the same fiber.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_own_thread_leave() {
    let w = worker();
    if w.is_null() {
        return;
    }
    lock();
    // SAFETY: `LOCK` is held; this thread's worker and its running fiber,
    // which stayed here since it entered.
    unsafe {
        if (*w).own > 0 {
            (*w).own -= 1;
            (*(*(*w).current).rest).pins -= 1;
        }
    }
    unlock();
}

// One thread outside the pool that fibers move to for work that must stay
// on one thread and may hold it long, such as calls into Python (chapter
// 15.3): its carrier is never stolen from, never steals and is never
// preempted, so the pool's carriers keep running the other fibers.

/// The dedicated thread's worker, made at its first use.
static mut DEDICATED: *mut Worker = null_mut();

/// The workers outside the pool, linked by `next_pinned`.
static mut PINNED: *mut Worker = null_mut();

/// Move the running fiber to the dedicated thread: 1 when it moved, and
/// must call `dovy_rt_dedicated_leave`; 0 when it stays where it is (it
/// is a thread's own fiber, inside a call from C, already there, or no
/// thread could be started).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_dedicated_enter() -> u8 {
    if crate::record::on() {
        crate::record::outside(b"a dedicated thread (a platform thread is not ordered)");
    }
    if INIT.load(Ordering::Acquire) != 2 {
        return 0;
    }
    let w = worker();
    if w.is_null() {
        return 0;
    }
    lock();
    // SAFETY: `LOCK` is held; `me` is this thread's running fiber.
    unsafe {
        let me = (*w).current;
        if me.is_null() || (*me).stack.is_null() || (*(*me).rest).pins > 0 || (*w).pinned {
            unlock();
            return 0;
        }
        if DEDICATED.is_null() {
            let d = worker_memory(1);
            new_worker(d);
            if !sys::thread_spawn(worker_main, d.cast()) {
                unlock();
                return 0;
            }
            RUNNING += 1;
            (*d).pinned = true;
            (*d).next_pinned = PINNED;
            PINNED = d;
            DEDICATED = d;
        }
        (*(*me).rest).home = w;
        (*(*me).rest).moving = DEDICATED;
    }
    // `after_switch` on this carrier queues it there.
    park_locked();
    1
}

/// Move the running fiber back from the dedicated thread to the carrier it
/// came from.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_dedicated_leave() {
    let w = worker();
    lock();
    // SAFETY: `LOCK` is held; `me` is this thread's running fiber.
    unsafe {
        let me = (*w).current;
        let home = if (*(*me).rest).home.is_null() { WORKERS } else { (*(*me).rest).home };
        (*(*me).rest).home = null_mut();
        (*(*me).rest).moving = home;
    }
    park_locked();
}

/// Simulation carriers whose simulations ended, ready for another.
static mut SIM_FREE: *mut Worker = null_mut();

/// Move the running fiber onto a carrier of its own that runs a
/// deterministic simulation (chapter 19.9): the fibers it starts stay
/// there, the clock is virtual and jumps to the next timer whenever no
/// fiber is ready, and with `shuffle` the next fiber is picked by `seed`
/// rather than in order. 1 when it moved, and must call
/// `dovy_rt_sim_leave`; 2 when it already runs in a simulation, which goes
/// on; 3 on a thread's own fiber, which cannot move but a fiber it starts
/// can; 0 when it cannot move at all (inside a call from C, on the
/// dedicated thread, or no thread).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sim_enter(seed: i64, shuffle: i64) -> u8 {
    // A replay (33.4) simulates nothing: its fibers follow the order of
    // the recording, which holds each reading of the simulation's clock
    // and each of its timeouts, and it never waits for a time. The answer
    // is an input, so the program goes the way it went.
    if crate::record::replaying() {
        return crate::record::simulation(0) as u8;
    }
    let entered = sim_enter(seed, shuffle);
    if crate::record::on() {
        crate::record::simulation(i64::from(entered));
    }
    entered
}

fn sim_enter(seed: i64, shuffle: i64) -> u8 {
    if INIT.load(Ordering::Acquire) != 2 {
        return 0;
    }
    let w = worker();
    if w.is_null() {
        return 0;
    }
    lock();
    // SAFETY: `LOCK` is held; `me` is this thread's running fiber.
    unsafe {
        if !(*w).sim.is_null() {
            unlock();
            return 2;
        }
        let me = (*w).current;
        if !me.is_null() && (*me).stack.is_null() && (*w).ffi_depth == 0 && !(*w).pinned {
            unlock();
            return 3;
        }
        if me.is_null() || (*me).stack.is_null() || (*(*me).rest).pins > 0 || (*w).pinned {
            unlock();
            return 0;
        }
        let d = if SIM_FREE.is_null() {
            let d = worker_memory(1);
            new_worker(d);
            (*d).pinned = true;
            (*d).sim = crate::raw_alloc(core::mem::size_of::<Sim>()).cast::<Sim>();
            if !sys::thread_spawn(worker_main, d.cast()) {
                unlock();
                return 0;
            }
            RUNNING += 1;
            (*d).next_pinned = PINNED;
            PINNED = d;
            d
        } else {
            let d = SIM_FREE;
            SIM_FREE = (*(*d).sim).free_next;
            d
        };
        let mut rng = (seed as u64) ^ 0x9E37_79B9_7F4A_7C15;
        if rng == 0 {
            rng = 1;
        }
        (*d).sim.write(Sim {
            now: 0,
            wall_base: sys::wall_now(),
            rng,
            shuffle: shuffle != 0,
            fibers: 0,
            free_next: null_mut(),
        });
        (*(*me).rest).home = w;
        (*(*me).rest).moving = d;
    }
    park_locked();
    1
}

/// Move the running fiber back from its simulation's carrier to the one it
/// came from; the carrier waits for the next simulation once nothing of
/// this one is left on it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sim_leave() {
    let w = worker();
    // SAFETY: this thread's worker.
    if unsafe { (*w).sim.is_null() } {
        // A replay, which entered none.
        return;
    }
    lock();
    // SAFETY: `LOCK` is held; `me` is this thread's running fiber.
    unsafe {
        let me = (*w).current;
        let home = if (*(*me).rest).home.is_null() { WORKERS } else { (*(*me).rest).home };
        (*(*me).rest).home = null_mut();
        (*(*me).rest).moving = home;
        let sim = (*w).sim;
        if !sim.is_null() && (*sim).fibers == 0 && (*w).timers.is_empty() {
            // Reused once the switch away is done: only its own fibers
            // start fibers there, and none is left.
            (*sim).free_next = SIM_FREE;
            SIM_FREE = w;
        }
    }
    park_locked();
}

/// Enter (`by` 1) or leave (`by` -1) the `close()` of a dying object, or
/// of a `use` binding of a failing block, on the current fiber:
/// cancellation waits meanwhile.
pub fn shield(by: i32) {
    if INIT.load(Ordering::Acquire) != 2 || worker().is_null() {
        return;
    }
    let me = current();
    if me.is_null() {
        return;
    }
    // SAFETY: the running fiber, the only one that writes `shield`.
    let (depth, now) = unsafe {
        let depth = (*me).shield;
        if by < 0 && depth == 0 {
            return;
        }
        (depth, AtomicU32::from_ptr(&raw mut (*me).shield))
    };
    if by > 0 && depth > 0 || by < 0 && depth > 1 {
        // Inside another one, which holds cancellations back already.
        // `Release`: whoever reads this depth reads `shield_from` next.
        now.store(depth.wrapping_add_signed(by), Ordering::Release);
        return;
    }
    // In a recorded run, entering the outermost `close()` and leaving it
    // are ordered operations: what cancels the fiber meanwhile is held
    // back or not by which came first.
    let recorded = crate::record::on();
    let kind = if by > 0 { crate::record::SHIELD } else { crate::record::UNSHIELD };
    let want = if recorded { crate::record::turn(kind, 0) } else { 0 };
    if recorded {
        lock();
    }
    // SAFETY: the running fiber; whoever cancels it holds `LOCK`.
    unsafe {
        if by > 0 {
            // Read without `LOCK`: the timers armed around this are older
            // than what is read, whatever other fibers arm meanwhile.
            (*(*me).rest).shield_from = AtomicU64::from_ptr(&raw mut NEXT_TIMER).load(Ordering::Relaxed);
        }
        now.store(u32::from(by > 0), Ordering::SeqCst);
        // Nothing cancels it, as nearly always: `LOCK`, which every `use`
        // would take twice, is left alone.
        let waits = if by > 0 { &raw mut (*me).cancel } else { &raw mut (*(*me).rest).held_cancel };
        // The tasks of a cleanup that ends have ended: nobody writes it.
        let mut failure = if by < 0 { (*(*me).rest).task_failure[1] } else { null_mut() };
        let quiet = !(*me).cancelling.load(Ordering::SeqCst)
            && AtomicU64::from_ptr(waits).load(Ordering::SeqCst) == 0
            && failure.is_null();
        if !quiet || recorded {
            if !recorded {
                lock();
            }
            if !failure.is_null() {
                (*(*me).rest).task_failure[1] = null_mut();
                if (*me).cancel == TASK_FAILED {
                    // The cleanup did not see it: the block around it does.
                    let first = (*(*me).rest).task_failure[0];
                    if first.is_null() {
                        (*(*me).rest).task_failure[0] = failure;
                        (*(*me).rest).task_failure_region[0] = (*(*me).rest).task_failure_region[1];
                        failure = null_mut();
                    } else {
                        (*me).cancel = core::mem::replace(&mut (*me).queued_cancel, 0);
                        crate::unwind::attach(first, failure);
                    }
                }
            }
            // Entering, those that came before are held back, before one
            // held back since. Leaving, those held back come first.
            let seen = (&raw mut (*me).cancel, &raw mut (*me).queued_cancel);
            let held = (&raw mut (*(*me).rest).held_cancel, &raw mut (*(*me).rest).held_queued);
            let (from, to) = if by > 0 { (seen, held) } else { (held, seen) };
            let first = (from.0.replace(0), from.1.replace(0));
            let then = (to.0.replace(first.0), to.1.replace(first.1));
            add_reason(to, then.0);
            add_reason(to, then.1);
            if recorded {
                let moved = if by > 0 { (*(*me).rest).held_cancel } else { (*me).cancel };
                crate::record::result(kind, 0, moved, want);
            }
            unlock();
            crate::dovy_rt_release(failure);
        }
    }
}

/// A parallel loop ([`dovy_rt_parallel`]): `entry(arg, i)` for every `i`
/// below `count`, each index taken once from `next`.
///
/// `next`, which every carrier writes, is on a cache line of its own, away
/// from what they only read; the alignment leaves the low bits of a job's
/// address for `SHARED_LOOP`.
#[repr(C, align(128))]
struct Shared {
    entry: extern "C" fn(*mut u8, i64),
    arg: *mut u8,
    count: i64,
    next: Apart<AtomicI64>,
}

/// A value alone on its cache lines (pairs of them, as processors fetch
/// them): what one core writes takes nothing else from the others.
#[repr(align(128))]
pub(crate) struct Apart<T>(pub(crate) T);

impl<T> core::ops::Deref for Apart<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

/// The parallel loop that idle carriers may help with, or null. One at a
/// time: a second loop started meanwhile runs on its own fiber alone.
///
/// The low bits number the loops a carrier starts, so that a carrier that
/// found no index left in one leaves it alone until another comes, though
/// jobs follow each other at one address.
static SHARED_LOOP: Apart<AtomicPtr<Shared>> = Apart(AtomicPtr::new(null_mut()));
/// Carriers that may be reading `SHARED_LOOP`'s job, or running its parts:
/// its owner waits for none before the job, which is on its stack, goes
/// away. No part is under way then, so the parts done are not counted.
static SHARED_HELPERS: Apart<AtomicUsize> = Apart(AtomicUsize::new(0));

/// Take indices of `job` and run them until none is left; whether any
/// was run.
///
/// # Safety
/// `job` is alive: its owner has not seen `SHARED_HELPERS` at zero since.
unsafe fn run_job(job: *const Shared) -> bool {
    let mut ran = false;
    // SAFETY: guaranteed by the caller.
    unsafe {
        loop {
            if (*job).next.0.load(Ordering::Relaxed) >= (*job).count {
                return ran;
            }
            let i = (*job).next.0.fetch_add(1, Ordering::SeqCst);
            if i >= (*job).count {
                return ran;
            }
            ((*job).entry)((*job).arg, i);
            ran = true;
        }
    }
}

/// The parts of the current job, run on the stack for C calls.
extern "C" fn job_thunk(job: *mut u8) {
    // SAFETY: `help_job` passes a job it holds through `SHARED_HELPERS`.
    unsafe {
        run_job(job.cast::<Shared>());
    }
}

/// An idle carrier runs parts of the parallel loop in `SHARED_LOOP`, if there is
/// one: on its stack for C calls, as the fiber it was parking, which
/// neither yields nor parks meanwhile. Called without `LOCK`.
fn help_job(w: *mut Worker) -> bool {
    // SAFETY: only this worker's thread touches its `job_seen`. The job's
    // owner waits for `SHARED_HELPERS` to be zero after it clears
    // `SHARED_LOOP`, so a job read between the two counts is alive until
    // the second.
    unsafe {
        if SHARED_LOOP.0.load(Ordering::Relaxed) == (*w).job_seen {
            return false;
        }
        SHARED_HELPERS.0.fetch_add(1, Ordering::SeqCst);
        let shared = SHARED_LOOP.0.load(Ordering::SeqCst);
        let job = shared.map_addr(|a| a & !(JOB_NUMBERS - 1));
        let mut ran = false;
        if !job.is_null() && !(*w).in_job {
            if (*job).next.0.load(Ordering::Relaxed) < (*job).count {
                (*w).in_job = true;
                crate::ffi::dovy_rt_ffi_call(job_thunk, job.cast());
                (*w).in_job = false;
                ran = true;
            }
            (*w).job_seen = shared;
        }
        SHARED_HELPERS.0.fetch_sub(1, Ordering::SeqCst);
        ran
    }
}

/// The numbers `SHARED_LOOP` has room for beside an address.
const JOB_NUMBERS: usize = align_of::<Shared>();

/// The parts of every loop shared out so far, for the profile of
/// tensor operations.
pub static PARTS: AtomicU64 = AtomicU64::new(0);

/// `entry(arg, i)` for every `i` in `0..count`, shared between this
/// fiber and the carriers that have nothing to run (chapter 11.1): no
/// fiber is made, and an idle carrier that spins takes its first index
/// within the time of a few cache misses. `entry` neither parks nor
/// fails (a failure ends the program, as in any function C calls), and
/// writes only what no other index writes. It returns when every index
/// has run. A loop started while another runs, on a thread outside the
/// pool or with one worker runs here, in order.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_parallel(entry: extern "C" fn(*mut u8, i64), arg: *mut u8, count: i64) {
    if count <= 0 {
        return;
    }
    let w = worker();
    // A recorded run and its replay run every part here, in order: what a
    // part reads from outside or prints is then the calling fiber's, and
    // the result is the same, since no part writes what another one does.
    // SAFETY: this thread's worker; racy reads of what `start_pool` sets.
    let alone = count == 1
        || crate::record::on()
        || outside_pool(w)
        || unsafe { (*w).in_job || !(*w).sim.is_null() }
        || threads_wanted() < 2
        || INIT.load(Ordering::Acquire) != 2;
    let job = Shared { entry, arg, count, next: Apart(AtomicI64::new(0)) };
    let shared = !alone
        && SHARED_LOOP
            .0
            .compare_exchange(null_mut(), numbered(w, &raw const job), Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
    if !shared {
        for i in 0..count {
            entry(arg, i);
        }
        return;
    }
    PARTS.fetch_add(count as u64, Ordering::Relaxed);
    // Carriers spin for the parts of this loop and of the next ones, as
    // for a burst of tasks; those asleep are woken.
    BURST_UNTIL.store(sys::now() + BURST_NANOS, Ordering::Relaxed);
    // SAFETY: racy reads as a hint, then `LOCK` for what it guards.
    unsafe {
        let started = core::ptr::read_volatile(&raw const STARTED) >= core::ptr::read_volatile(&raw const COUNT)
            && core::ptr::read_volatile(&raw const TICKER_STARTED);
        let mut asleep = !started;
        if started {
            for i in 0..core::ptr::read_volatile(&raw const STARTED) {
                asleep |= core::ptr::read_volatile(&raw const (*WORKERS.add(i)).idle);
            }
        }
        if asleep {
            lock();
            start_pool();
            let mut left = count - 1;
            for i in 0..STARTED {
                let other = WORKERS.add(i);
                if left > 0 && other != w && (*other).idle && !under_foreign(other) && (*other).sim.is_null() {
                    (*other).idle = false;
                    RUNNING += 1;
                    signal_later(sleeps_on(other));
                    left -= 1;
                }
            }
            unlock();
        }
        run_job(&raw const job);
        // Every index is taken: those not run yet are with the carriers
        // `SHARED_HELPERS` counts.
        SHARED_LOOP.0.store(null_mut(), Ordering::SeqCst);
        while SHARED_HELPERS.0.load(Ordering::SeqCst) != 0 {
            core::hint::spin_loop();
        }
        // The burst lasts from the loop's end too: after a loop longer
        // than a burst the carriers that ran its parts would be a short
        // spin from sleep, and the next loop, some tens of microseconds
        // later, would wake them one system call each.
        BURST_UNTIL.store(sys::now() + BURST_NANOS, Ordering::Relaxed);
    }
}

/// The address of `job`, with the number of this loop of `w`'s in its low
/// bits.
fn numbered(w: *mut Worker, job: *const Shared) -> *mut Shared {
    // SAFETY: only this worker's thread touches its `jobs`.
    let n = unsafe {
        (*w).jobs = (*w).jobs.wrapping_add(1);
        (*w).jobs
    };
    job.cast_mut().map_addr(|a| a | n & (JOB_NUMBERS - 1))
}

/// The number of worker threads fibers run on: `DOVY_THREADS`, or the
/// number of cores. `ml.dataParallel` starts one worker task each.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_worker_count() -> i64 {
    if crate::record::on() {
        return crate::record::carriers(threads_wanted() as i64);
    }
    threads_wanted() as i64
}

/// `DOVY_THREADS`, or the number of cores: read once, since counting the
/// cores asks the system and every shared loop and product asks this.
fn threads_wanted() -> usize {
    static WANTED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    let known = WANTED.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let wanted = threads_read();
    WANTED.store(wanted, Ordering::Relaxed);
    wanted
}

fn threads_read() -> usize {
    if crate::record::replaying() {
        // A replay runs on one carrier, so that the fibers take the
        // ordered operations one at a time (chapter 33.4).
        return 1;
    }
    match sys::env_value(b"DOVY_THREADS\0") {
        Some(v) if !v.is_empty() && v.iter().all(u8::is_ascii_digit) => {
            v.iter().fold(0usize, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as usize)).clamp(1, 1024)
        }
        _ => sys::cpu_count().clamp(1, 1024),
    }
}

/// This thread's pool of small blocks; null on a thread that is not a
/// worker, or before the runtime is set up.
#[inline]
pub(crate) fn pool() -> *mut crate::pool::Pool {
    if INIT.load(Ordering::Relaxed) != 2 {
        return null_mut();
    }
    let w = worker();
    if w.is_null() {
        return null_mut();
    }
    // SAFETY: this thread's worker.
    unsafe { &raw mut (*w).pool }
}

/// The worker this thread is.
pub fn worker() -> *mut Worker {
    sys::worker_get().cast()
}

/// The number of the calling carrier, from 0; 0 also on a thread that is
/// none.
pub(crate) fn carrier_number() -> usize {
    let w = worker();
    if w.is_null() {
        return 0;
    }
    // SAFETY: set before the first carrier runs, and never again.
    (w as usize).wrapping_sub(unsafe { WORKERS } as usize) / core::mem::size_of::<Worker>()
}

/// Take `LOCK`. It is held for a few hundred instructions at most, so a
/// carrier that finds it taken tries again a little before it sleeps in
/// the system: sleeping and waking cost more than the wait.
#[track_caller]
fn lock() {
    let site = stats::taking(core::panic::Location::caller().line());
    // SAFETY: `LOCK` is set by `init`.
    unsafe {
        for _ in 0..100 {
            if sys::try_lock(LOCK) {
                stats::acquired(site);
                return;
            }
            for _ in 0..8 {
                core::hint::spin_loop();
            }
        }
        let since = stats::start();
        sys::lock(LOCK);
        stats::waited(Stat::LockWait, since);
        stats::acquired(site);
    }
}

fn unlock() {
    stats::releasing();
    // SAFETY: the current thread holds `LOCK` until `sys::unlock`; the
    // conditions are never freed.
    unsafe {
        let n = SIGNALS_LEN.0;
        let mut signals = [null_mut::<u8>(); SIGNALS];
        if n > 0 {
            // Written only then: others read what lies beside it.
            signals[..n].copy_from_slice(&SIGNALS_PENDING[..n]);
            SIGNALS_LEN.0 = 0;
        }
        sys::unlock(LOCK);
        for &c in &signals[..n] {
            signal(c);
        }
    }
}

/// Take a short lock: one that guards a few writes of a list and is never
/// held across a wait. A thread that holds one may lose its processor, so
/// a thread that finds it taken gives up its own after a while.
pub(crate) fn short_lock(busy: &AtomicBool) {
    let mut turns = 0u32;
    while busy.swap(true, Ordering::Acquire) {
        while busy.load(Ordering::Relaxed) {
            turns += 1;
            if turns.is_multiple_of(256) {
                sys::yield_thread();
            } else {
                core::hint::spin_loop();
            }
        }
    }
}

/// Take the lock of `w`'s ready queue. Every change of the queue is made
/// under it; `LOCK`, when held too, was taken first. A fiber made ready
/// by a carrier that runs fibers, and the switch to the next ready fiber
/// of a carrier, take this lock alone: they were most of what `LOCK` was
/// taken for, by every carrier, when fibers wait for each other through
/// one object.
///
/// # Safety
/// `w` must be a live worker.
unsafe fn qlock(w: *mut Worker) {
    // SAFETY: guaranteed by the caller.
    short_lock(unsafe { &(*w).queue_busy });
}

/// # Safety
/// The current thread holds the lock of `w`'s queue.
unsafe fn qunlock(w: *mut Worker) {
    // SAFETY: guaranteed by the caller.
    unsafe { (*w).queue_busy.store(false, Ordering::Release) }
}

/// One of the locks of [`mlock`], alone on its cache line.
#[repr(align(128))]
struct QueueLock(AtomicBool);

const QUEUE_LOCKS: usize = 64;
static QUEUE_LOCK: [QueueLock; QUEUE_LOCKS] = [const { QueueLock(AtomicBool::new(false)) }; QUEUE_LOCKS];

/// Take the lock of the queues of the object lock `m`: the fibers
/// waiting for it and those waiting on a condition of it change only
/// under this lock. It is one of a fixed set, picked by the address, so
/// an object pays no room for it and it can be taken for an object that
/// may be gone. `LOCK`, when held too, was taken first; a ready queue's
/// lock is taken after it, never before. Returns what [`munlock`] takes.
fn mlock(m: *mut Monitor) -> usize {
    let at = queue_lock_of(m);
    short_lock(&QUEUE_LOCK[at].0);
    at
}

/// Which of the [`QUEUE_LOCKS`] locks of a set is that of `m`.
fn queue_lock_of(m: *mut Monitor) -> usize {
    ((m as usize >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) % QUEUE_LOCKS
}

fn munlock(at: usize) {
    QUEUE_LOCK[at].0.store(false, Ordering::Release);
}

/// Guards the list of live fibers that debuggers read, the numbers
/// fibers get ([`list_fiber`]), and every fiber's list of its tasks that
/// are not joined yet (`tasks`, `sibling_next`, `sibling_prev`, `owner`):
/// a fiber adds a task to both as it starts it, whoever joins the task
/// takes it out of both, and a task that fails walks its owner's list.
/// `LOCK`, when held too, was taken first.
static LISTED_BUSY: Apart<AtomicBool> = Apart(AtomicBool::new(false));

/// Whether the current thread goes through `LOCK` where a carrier of the
/// pool does not: a thread that is no carrier, the dedicated thread and
/// the carrier of a simulation, whose order of events the lock fixes.
fn outside_pool(w: *mut Worker) -> bool {
    // SAFETY: a worker lives as long as the program.
    w.is_null() || unsafe { (*w).pinned }
}

/// Conditions to signal once `LOCK` is let go: a thread woken while its
/// waker holds `LOCK` only waits for it, and on Windows the woken thread
/// may take the waker's processor at once, with `LOCK` still held.
const SIGNALS: usize = 16;
static mut SIGNALS_PENDING: [*mut u8; SIGNALS] = [null_mut(); SIGNALS];
static mut SIGNALS_LEN: Apart<usize> = Apart(0);

/// Signal `c` when `LOCK` is let go. `LOCK` held.
fn signal_later(c: *mut u8) {
    // SAFETY: `LOCK` is held.
    unsafe {
        if SIGNALS_LEN.0 < SIGNALS {
            SIGNALS_PENDING[SIGNALS_LEN.0] = c;
            SIGNALS_LEN.0 += 1;
        } else {
            signal(c);
        }
    }
}

/// Wake who waits for `c`: a condition, or [`AT_SOCKETS`].
///
/// # Safety
/// `c` is one of the two.
unsafe fn signal(c: *mut u8) {
    #[cfg(target_os = "linux")]
    if core::ptr::eq(c, &raw const AT_SOCKETS) {
        crate::net::poll::poke();
        return;
    }
    // SAFETY: guaranteed by the caller.
    unsafe { sys::cond_signal(c) }
}

/// What to signal so that the idle carrier `w` goes on. `LOCK` held.
fn sleeps_on(w: *mut Worker) -> *mut u8 {
    // SAFETY: `LOCK` is held.
    unsafe {
        #[cfg(target_os = "linux")]
        if WATCHER == w {
            return (&raw const AT_SOCKETS).cast_mut();
        }
        (*w).cond
    }
}

/// Signal now what waits for `LOCK` to be let go, before a wait lets it
/// go inside the system. `LOCK` held.
fn signal_now() {
    // SAFETY: `LOCK` is held.
    unsafe {
        for i in 0..SIGNALS_LEN.0 {
            signal(SIGNALS_PENDING[i]);
        }
        SIGNALS_LEN.0 = 0;
    }
}

/// The current fiber's destruction work list, whether it is destroying
/// objects already, and how many `close()` calls of these run now; `None`
/// on a thread with no fibers.
pub fn dying() -> Option<(*mut crate::cycles::Blocks, *mut bool, *mut u32)> {
    let w = worker();
    if w.is_null() {
        return None;
    }
    // SAFETY: the worker of this thread, and its current fiber.
    unsafe {
        let f = (*w).current;
        if f.is_null() {
            return None;
        }
        Some((&raw mut (*(*f).rest).dying, &raw mut (*(*f).rest).destroying, &raw mut (*(*f).rest).closing))
    }
}

fn current() -> *mut Fiber {
    // SAFETY: the worker of this thread.
    unsafe { (*worker()).current }
}

/// The running fiber's number in a recorded run; 0 on a thread that runs
/// no fiber.
pub(crate) fn number() -> u64 {
    let w = worker();
    // SAFETY: the worker of this thread, and its current fiber.
    unsafe { if w.is_null() || (*w).current.is_null() { 0 } else { (*(*w).current).number } }
}

/// The depths of a thread that runs no fiber, in a recorded run.
static mut OUTSIDE_DEPTHS: [u32; 2] = [0; 2];
/// [`depth`] of the operations of a lock-free collection.
pub(crate) const EPOCHS: usize = 0;
/// [`depth`] of the releases of retired blocks.
pub(crate) const RECLAIMS: usize = 1;

/// In a recorded run, change by `by` how deep the running fiber is in
/// `which` ([`EPOCHS`], [`RECLAIMS`]); the depth after.
pub(crate) fn depth(which: usize, by: i32) -> u32 {
    let w = worker();
    // SAFETY: the worker of this thread and its current fiber, which only
    // it changes; a thread without one is the main thread, at the start
    // and the end of the program.
    unsafe {
        let at = if w.is_null() || (*w).current.is_null() {
            &raw mut OUTSIDE_DEPTHS[which]
        } else {
            &raw mut (*(*(*w).current).rest).depths[which]
        };
        *at = (*at).wrapping_add_signed(by);
        *at
    }
}

/// Whether the running fiber holds a lock or computes a `lazy let`.
pub(crate) fn holds_lock() -> bool {
    let w = worker();
    // SAFETY: the worker of this thread and its current fiber; a thread
    // without one is the main thread, at the start or the end.
    unsafe { !w.is_null() && !(*w).current.is_null() && (*(*(*w).current).rest).held != 0 }
}

/// Whether the running fiber holds a lock; then it retires the word `w`
/// once it holds none.
pub(crate) fn retire_later(w: i64) -> bool {
    let on = worker();
    // SAFETY: as in `holds_lock`; the running fiber changes its own field.
    unsafe {
        if on.is_null() || (*on).current.is_null() || (*(*(*on).current).rest).held == 0 {
            return false;
        }
        (*(&raw mut (*(*(*on).current).rest).later)).push(w as usize as *mut u8);
    }
    true
}

/// Retire what the fiber `me`, the running one, kept while it held a lock.
///
/// # Safety
/// `me` is the running fiber.
#[inline(never)]
unsafe fn retire_kept(me: *mut Fiber) {
    // SAFETY: guaranteed by the caller. A release may run code that retires
    // more under a lock, onto the same list, and empties it.
    unsafe {
        while let Some(w) = (*(&raw mut (*(*me).rest).later)).pop() {
            crate::epoch::retire(w as usize as i64);
        }
    }
}

/// The fiber `me`, the running one, has given back a lock.
///
/// # Safety
/// `me` is the running fiber, and it held the lock.
#[inline]
unsafe fn let_go(me: *mut Fiber) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        (*(*me).rest).held -= 1;
        if (*(*me).rest).held == 0 && !(*(&raw const (*(*me).rest).later)).is_empty() {
            retire_kept(me);
        }
    }
}

/// The running fiber, as [`turn_wake`] is given it.
pub(crate) fn turn_fiber() -> *mut u8 {
    current().cast()
}

/// Whether the caller is a fiber that can wait for its turn in a replay.
pub(crate) fn can_wait() -> bool {
    let w = worker();
    // SAFETY: the worker of this thread.
    INIT.load(Ordering::Acquire) == 2 && !w.is_null() && unsafe { !(*w).current.is_null() && !(*w).in_job }
}

/// Every fiber waits, and nothing can wake one: the program fails.
pub(crate) fn deadlocked() -> ! {
    crate::fail_plain(b"deadlock: every fiber is waiting, and nothing can wake one")
}

/// What a replay holds while it decides whose turn it is: `LOCK`.
pub(crate) fn turn_lock() {
    lock();
}

pub(crate) fn turn_unlock() {
    unlock();
}

/// The running fiber waits for its turn in a replay, until [`turn_wake`].
/// Called with [`turn_lock`] held, which it lets go.
pub(crate) fn turn_park() {
    park_locked();
}

/// Make ready a fiber that waits in [`turn_park`]. [`turn_lock`] held.
pub(crate) fn turn_wake(f: *mut u8) {
    make_ready(f.cast());
}

/// Where C calls made by `main` run, when `main` itself runs on a stack of
/// the runtime's (see [`main_c_stack`]): the worker of the first thread,
/// and the top of what is left of that thread's own stack; 0 for none.
static MAIN_C_WORKER: AtomicUsize = AtomicUsize::new(0);
static MAIN_C_TOP: AtomicUsize = AtomicUsize::new(0);

/// The lowest address of the checked stack `main` runs on, 0 with none.
static MAIN_STACK: AtomicUsize = AtomicUsize::new(0);

/// `main` is about to run on a stack of the runtime's, called from the
/// first thread's own stack at about `here`: the C calls it makes run on
/// that thread's own stack, below `here`, as they did before stacks were
/// checked. A C library may know its thread's stack from the system and
/// measure the depth of its calls against it: CPython 3.14 does, and puts
/// off freeing objects when it finds itself outside.
///
/// A Dovy function that C calls back runs there too, and checks its stack
/// against the multiples of 8 MB as everywhere: the calls start at least
/// 1 MB above one, or just under it, so that a callback is not taken for
/// an overflow before it is that deep.
pub(crate) fn main_c_stack(here: usize, stack: usize) {
    const CLEAR: usize = 1 << 20;
    // Below the frames that wait for `main` to return.
    let top = here - (16 << 10);
    let under = top & !(STACK_SIZE - 1);
    let top = if top - under < CLEAR { under - 16 } else { top };
    MAIN_C_WORKER.store(worker() as usize, Ordering::Relaxed);
    MAIN_STACK.store(stack, Ordering::Relaxed);
    MAIN_C_TOP.store(top & !15, Ordering::Relaxed);
}

/// The stack a C call from the current fiber runs on: the top of the
/// carrier's C stack, or `None` to run the call where it is (on a thread's
/// own stack, or inside another C call). `ffi_leave` ends it.
pub(crate) fn ffi_enter(size: usize) -> Option<*mut u8> {
    let w = worker();
    if w.is_null() {
        return None;
    }
    // SAFETY: this thread's worker and its running fiber.
    unsafe {
        if (*w).ffi_depth == 0 {
            // Before the depth, which `on_profile` reads first.
            let here = 0u8;
            (&raw mut (*w).ffi_sp).write_volatile(&raw const here as usize);
        }
        (*(*(*w).current).rest).foreign += 1;
        (*w).ffi_depth += 1;
        if (*w).ffi_depth > 1 {
            return None;
        }
        (*w).ffi_since = sys::ticks();
        if (*(*w).current).stack.is_null() {
            // `main`, which runs on a stack of the runtime's where the
            // stack is checked, goes back to the first thread's own.
            let top = MAIN_C_TOP.load(Ordering::Relaxed);
            let main = MAIN_C_WORKER.load(Ordering::Relaxed) == w as usize;
            return (main && top != 0).then_some(top as *mut u8);
        }
        if (*w).ffi_stack.is_null() {
            (*w).ffi_stack = c_stack_top(w, size);
        }
        Some((*w).ffi_stack)
    }
}

/// The top of the stack the C calls of the fibers on `w` run on.
///
/// Where stacks are checked, it is what is left of the thread's own stack:
/// a carrier's own fiber parks for good once the thread has started, and
/// the first thread's waits for `main` (see [`main_c_stack`]). A C library
/// that asks the system for its thread's stack then finds its calls inside
/// it, from whichever fiber they come (CPython measures its depth so). On
/// a thread the runtime did not start, in a simulation, or without the
/// check, it is a stack made for the purpose.
///
/// # Safety
/// `w` is this thread's worker, running a fiber with a stack of its own.
unsafe fn c_stack_top(w: *mut Worker, size: usize) -> *mut u8 {
    /// Left free under the frames a carrier's own fiber parked in.
    const UNDER_OWN: usize = 64 << 10;
    // SAFETY: guaranteed by the caller.
    unsafe {
        if CHECKED && (*w).own_stack {
            return (((*w).base.sp as usize - UNDER_OWN) & !15) as *mut u8;
        }
        let main = MAIN_C_TOP.load(Ordering::Relaxed);
        if main != 0 && MAIN_C_WORKER.load(Ordering::Relaxed) == w as usize {
            return main as *mut u8;
        }
        let s = if CHECKED { stack_forever() } else { sys::stack_alloc(size) };
        if s.is_null() {
            crate::fail_plain(b"out of memory for the stack of C calls");
        }
        s.add(if CHECKED { STACK_SIZE } else { size })
    }
}

/// C calls a Dovy function on this thread: it runs as the fiber that
/// called C, kept on this carrier until it returns. Returns false on a
/// thread Dovy did not start.
pub(crate) fn callback_enter() -> bool {
    // A C library's first call comes before the runtime is set up.
    if INIT.load(Ordering::Acquire) != 2 {
        return false;
    }
    let w = worker();
    if w.is_null() {
        return false;
    }
    // SAFETY: this thread's worker and its running fiber.
    unsafe { (*(*(*w).current).rest).pins += 1 }
    true
}

pub(crate) fn callback_leave() {
    let w = worker();
    if !w.is_null() {
        // SAFETY: this thread's worker and its running fiber.
        unsafe { (*(*(*w).current).rest).pins -= 1 }
    }
}

pub(crate) fn ffi_leave() {
    let w = worker();
    if !w.is_null() {
        // SAFETY: this thread's worker.
        unsafe {
            (*(*(*w).current).rest).foreign -= 1;
            (*w).ffi_depth -= 1;
            if (*w).ffi_depth == 0 {
                crate::counters::waited(C::ForeignCalls, C::ForeignTicks, (*w).ffi_since);
            }
        }
    }
}

/// Where the current fiber's list of C strings starts.
pub(crate) fn c_strings() -> *mut *mut u8 {
    static mut NO_FIBER: *mut u8 = null_mut();
    let w = worker();
    // SAFETY: this thread's worker and its running fiber; a thread without
    // fibers is the only one running Dovy code.
    unsafe {
        if w.is_null() || (*w).current.is_null() {
            return &raw mut NO_FIBER;
        }
        &raw mut (*(*(*w).current).rest).c_strings
    }
}

/// The current fiber's cycle collector.
pub(crate) fn cycles() -> *mut crate::cycles::State {
    // SAFETY: the running fiber.
    unsafe { &raw mut (*(*current()).rest).cycles }
}

/// Queue `f`, woken by the running fiber, on this carrier if it can move:
/// the two fibers likely share data (a channel, a lock) and the next hand-
/// off between them then needs no other thread. An idle carrier takes it
/// over if work piles up here (see [`make_ready`]). `LOCK` held.
fn make_ready_here(f: *mut Fiber) {
    ready_here(f, true);
}

/// Make `f` ready where the current fiber runs if it can move there, and
/// before the fibers already waiting. `locked` says the caller holds
/// `LOCK`; a carrier of the pool need not.
fn ready_here(f: *mut Fiber, locked: bool) {
    group_ready(f);
    let w = worker();
    // SAFETY: `f` is a live fiber in no queue, which only the caller
    // reaches; the queue it joins changes under its lock.
    unsafe {
        if !w.is_null()
            && !(*w).pinned
            && !(*(*f).worker).pinned
            && (*f).worker != w
            && !under_foreign(w)
            && !shunned(w)
            && can_move(f)
        {
            (*f).worker = w;
        }
        // Woken by the fiber running here, it runs before the fibers
        // already waiting for its carrier (this one when it could move),
        // as soon as the fiber running there parks or ends: what it was waiting for (an item of a channel, a lock) is
        // taken at once, and the fibers behind it do not pile up on the
        // same wait meanwhile. The two share one time slice, so the queue
        // behind them is served when it is spent.
        let w = (*f).worker;
        qlock(w);
        if !(*w).ready_head.is_null()
            && ((*w).sim.is_null() || !(*(*w).sim).shuffle)
            && sys::now().saturating_sub(core::ptr::read_volatile(&raw const (*w).slice_start)) < SLICE
        {
            (*f).handed = true;
            (*f).ready_at = (*(*w).ready_head).ready_at;
            if crate::watch::waits_on() {
                (*f).woken_at = sys::now();
            }
            (*f).next = (*w).ready_head;
            (*w).ready_head = f;
            (*w).ready_len += 1;
            qunlock(w);
            return;
        }
        qunlock(w);
    }
    enqueue(f, locked);
}

/// Queue `f` on its worker, waking the worker if it waits. `LOCK` held.
fn make_ready(f: *mut Fiber) {
    ready(f, true);
}

/// Queue `f` on its worker, waking the worker if it waits. `locked` says
/// the caller holds `LOCK`. A carrier of the pool need not: it takes
/// `LOCK` only when there is a thread to wake, which it finds out after
/// the fiber is in the queue, while the worker that goes to sleep looks
/// at its queue once more with the queue's lock held.
fn ready(f: *mut Fiber, locked: bool) {
    group_ready(f);
    enqueue(f, locked);
}

/// [`ready`] for a fiber already counted as running for its test clock.
fn enqueue(f: *mut Fiber, locked: bool) {
    // SAFETY: `f` is a live fiber in no queue, which only the caller
    // reaches; the queue changes under its lock.
    unsafe {
        if JOINING.load(Ordering::Relaxed) > 0 {
            join_thread(f);
        }
        let mut w = (*f).worker;
        let held = locked;
        let mut locked = locked;
        if shunned(w) && can_move(f) {
            if !locked {
                lock();
                locked = true;
            }
            let to = stand_in(null_mut());
            if !to.is_null() {
                (*f).worker = to;
                w = to;
            }
        }
        (*f).next = null_mut();
        (*f).ready_at = sys::now();
        if crate::watch::waits_on() {
            (*f).woken_at = (*f).ready_at;
        }
        (*w).time.store((*f).ready_at, Ordering::Relaxed);
        qlock(w);
        if (*w).ready_tail.is_null() {
            (*w).ready_head = f;
        } else {
            (*(*w).ready_tail).next = f;
        }
        (*w).ready_tail = f;
        (*w).ready_len += 1;
        let idle = core::ptr::read_volatile(&raw const (*w).idle);
        let piles = (*w).ready_len > 1 && (*f).ready_at.saturating_sub((*(*w).ready_head).ready_at) > STEAL_AFTER_NANOS;
        // A new task is no hand-off: nothing of its creator's is waiting
        // for it to run here, and its creator goes on running. An idle
        // carrier takes it at once, so tasks started together run at
        // once (chapter 11.1), as goroutines do.
        let piles = piles || (*f).fresh;
        if (*f).fresh && (*w).sim.is_null() {
            (*w).ready_new += 1;
            // Every carrier reads it: written only when it moves on enough.
            let until = (*f).ready_at + BURST_NANOS;
            if until.saturating_sub(BURST_UNTIL.load(Ordering::Relaxed)) > BURST_NANOS / 16 {
                BURST_UNTIL.store(until, Ordering::Relaxed);
            }
        }
        qunlock(w);
        if !locked {
            let sleeper =
                piles && core::ptr::read_volatile(&raw const RUNNING) < core::ptr::read_volatile(&raw const STARTED);
            if !(idle || sleeper || TICKER_IDLE.load(Ordering::SeqCst)) {
                return;
            }
            lock();
        }
        if TICKER_IDLE.swap(false, Ordering::SeqCst) {
            signal_later(TICK_COND);
        }
        if (*w).idle {
            wake(w);
        } else if piles && RUNNING < STARTED {
            // Its carrier is busy, work piles up behind it and another
            // carrier is idle: that one steals. One fiber waiting is a
            // hand-off (a channel send, a join): its carrier runs it as
            // soon as the current fiber parks, which beats waking a
            // thread and moving the fiber there. A fiber that does not
            // park is preempted at the end of its slice (11.1).
            for i in 0..STARTED {
                let other = WORKERS.add(i);
                if (*other).idle && !under_foreign(other) {
                    wake(other);
                    break;
                }
            }
        }
        if !held {
            unlock();
        }
    }
}

/// Wake an idle carrier. `LOCK` held.
fn wake(w: *mut Worker) {
    // SAFETY: `LOCK` is held.
    unsafe {
        // It counts as running from now, not from when its thread wakes,
        // so the deadlock check never sees it idle with work.
        (*w).idle = false;
        *running(w) += 1;
        signal_later(sleeps_on(w));
    }
}

/// Where `w` is counted while it does not wait for work. `LOCK` held.
fn running(w: *mut Worker) -> *mut usize {
    // SAFETY: a worker lives as long as the program.
    if unsafe { (*w).spare } { &raw mut SPARES_RUNNING } else { &raw mut RUNNING }
}

/// Whether `w`'s queue holds a task that has not run yet, which another
/// carrier may take at once ([`ready`]). Its queue's lock held.
fn has_new_task(w: *mut Worker) -> bool {
    // SAFETY: the queue's lock is held.
    unsafe { (*w).ready_new > 0 }
}

/// Whether a carrier of the pool has such a task, as a hint, with no lock.
fn new_task_anywhere() -> bool {
    // SAFETY: racy reads of counts; the carriers live as long as the program.
    unsafe {
        let started = core::ptr::read_volatile(&raw const STARTED);
        (0..started).any(|i| core::ptr::read_volatile(&raw const (*WORKERS.add(i)).ready_new) > 0)
    }
}

/// Work stealing (chapter 11.1): take half of the ready fibers of the
/// busiest other carrier, those already off its stack, onto `w`'s queue.
/// A fiber moves with its objects, which stay confined to it; `LOCK` is the
/// hand-over. `LOCK` held.
fn steal(w: *mut Worker) -> bool {
    // SAFETY: `LOCK` is held; the queues hold live fibers and change
    // under their locks, taken one at a time.
    unsafe {
        let mut victim = null_mut::<Worker>();
        let mut most = 0;
        let now = sys::now();
        for other in carriers() {
            if other == w {
                continue;
            }
            // A fiber just made ready is usually a hand-off its carrier
            // runs within microseconds, sharing data with the fiber that
            // woke it: fibers are taken only from a carrier whose oldest
            // ready fiber has waited longer than that.
            qlock(other);
            let len = (*other).ready_len;
            let worth = len > 0
                && (now.saturating_sub((*(*other).ready_head).ready_at) > STEAL_AFTER_NANOS || has_new_task(other));
            qunlock(other);
            if worth && (victim.is_null() || len > most) {
                victim = other;
                most = len;
            }
        }
        !victim.is_null() && take_over(victim, w, (*victim).ready_len.div_ceil(2))
    }
}

/// Move up to `want` ready fibers of `victim`, the oldest of those that can
/// move, to the end of `w`'s queue; whether any moved. `LOCK` held.
unsafe fn take_over(victim: *mut Worker, w: *mut Worker, want: usize) -> bool {
    // SAFETY: `LOCK` is held; the queues hold live fibers and change under
    // their locks, taken one at a time.
    unsafe {
        // Out of the victim's queue first, then into the other.
        let (mut first, mut last) = (null_mut::<Fiber>(), null_mut::<Fiber>());
        let (mut taken, mut fresh) = (0, 0);
        qlock(victim);
        let mut link = &raw mut (*victim).ready_head;
        let mut before = null_mut::<Fiber>();
        while !(*link).is_null() && taken < want {
            let f = *link;
            if can_move(f) {
                *link = (*f).next;
                (*victim).ready_len -= 1;
                if (*f).fresh {
                    fresh += 1;
                }
                (*f).next = null_mut();
                (*f).worker = w;
                if last.is_null() {
                    first = f;
                } else {
                    (*last).next = f;
                }
                last = f;
                taken += 1;
            } else {
                before = f;
                link = &raw mut (*f).next;
            }
        }
        (*victim).ready_new = (*victim).ready_new.saturating_sub(fresh);
        // The victim's tail may have been taken.
        if (*link).is_null() {
            (*victim).ready_tail = before;
        }
        qunlock(victim);
        if taken == 0 {
            return false;
        }
        qlock(w);
        if (*w).ready_tail.is_null() {
            (*w).ready_head = first;
        } else {
            (*(*w).ready_tail).next = first;
        }
        (*w).ready_tail = last;
        (*w).ready_len += taken;
        (*w).ready_new += fresh;
        qunlock(w);
        true
    }
}

/// The first ready fiber of `w` that cannot run elsewhere, out of its
/// queue, or null.
///
/// # Safety
/// Called by the thread of `w`, with the queue's lock held.
unsafe fn pop_staying(w: *mut Worker) -> *mut Fiber {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let mut before = null_mut::<Fiber>();
        let mut f = (*w).ready_head;
        while !f.is_null() && can_move(f) {
            before = f;
            f = (*f).next;
        }
        if f.is_null() {
            return f;
        }
        if before.is_null() {
            (*w).ready_head = (*f).next;
        } else {
            (*before).next = (*f).next;
        }
        if (*w).ready_tail == f {
            (*w).ready_tail = before;
        }
        (*w).ready_len -= 1;
        (*w).ready_new = (*w).ready_new.saturating_sub(usize::from((*f).fresh));
        (*f).next = null_mut();
        f
    }
}

/// The next ready fiber of `w`, out of its queue, or null: under foreign
/// frames, only one that cannot run elsewhere. Called by the thread of `w`;
/// a simulation's carrier holds `LOCK`.
fn pop_ready(w: *mut Worker) -> *mut Fiber {
    // SAFETY: this thread's worker; the queue changes under its lock.
    unsafe {
        if under_foreign(w) {
            qlock(w);
            let f = pop_staying(w);
            qunlock(w);
            return f;
        }
    }
    pop_first(w)
}

/// The next ready fiber of `w`, whichever it is, as [`pop_ready`].
fn pop_first(w: *mut Worker) -> *mut Fiber {
    // SAFETY: the queue changes under its lock.
    unsafe {
        qlock(w);
        let sim = (*w).sim;
        if !sim.is_null() && (*sim).shuffle && (*w).ready_len > 1 {
            let f = pop_chosen(w, sim);
            qunlock(w);
            return f;
        }
        let f = (*w).ready_head;
        if !f.is_null() {
            (*w).ready_head = (*f).next;
            if (*w).ready_head.is_null() {
                (*w).ready_tail = null_mut();
            }
            (*w).ready_len -= 1;
            (*w).ready_new = (*w).ready_new.saturating_sub(usize::from((*f).fresh));
            (*f).next = null_mut();
        }
        qunlock(w);
        f
    }
}

/// Take the ready fiber of a simulation that its seed picks. `LOCK` held.
///
/// # Safety
/// `w` holds at least two ready fibers and runs `sim`.
unsafe fn pop_chosen(w: *mut Worker, sim: *mut Sim) -> *mut Fiber {
    // SAFETY: guaranteed by the caller; `LOCK` is held.
    unsafe {
        // xorshift64*: the same seed gives the same choices.
        let mut x = (*sim).rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        (*sim).rng = x;
        let pick = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % (*w).ready_len;
        let mut prev = null_mut::<Fiber>();
        let mut f = (*w).ready_head;
        for _ in 0..pick {
            prev = f;
            f = (*f).next;
        }
        if prev.is_null() {
            (*w).ready_head = (*f).next;
        } else {
            (*prev).next = (*f).next;
        }
        if (*w).ready_tail == f {
            (*w).ready_tail = prev;
        }
        (*w).ready_len -= 1;
        (*w).ready_new = (*w).ready_new.saturating_sub(usize::from((*f).fresh));
        (*f).next = null_mut();
        f
    }
}

/// The time on `w`'s clock: its simulation's virtual one, or the
/// system's. `LOCK` held, or `w` is this thread's worker.
fn clock(w: *mut Worker) -> u64 {
    // SAFETY: as documented.
    unsafe {
        if !w.is_null() && !(*w).sim.is_null() {
            return (*(*w).sim).now;
        }
    }
    sys::now()
}

/// The pool's workers and those outside it. `LOCK` held.
fn every_worker() -> impl Iterator<Item = *mut Worker> {
    // SAFETY: `LOCK` is held; workers live for the program.
    let (pool, mut pinned) = unsafe { ((0..COUNT).map(|i| WORKERS.add(i)), PINNED) };
    // SAFETY: as above.
    let spares = unsafe { (0..SPARE_COUNT).map(|i| SPARES[i]) };
    pool.chain(spares).chain(core::iter::from_fn(move || {
        if pinned.is_null() {
            return None;
        }
        let w = pinned;
        // SAFETY: as above.
        pinned = unsafe { (*w).next_pinned };
        Some(w)
    }))
}

/// Make the sleepers of `w` whose time has come ready; the time the next
/// one wakes, if any. `LOCK` held.
fn wake_sleepers(w: *mut Worker) -> Option<u64> {
    let now = clock(w);
    // SAFETY: `LOCK` is held; what waits in a worker is live.
    unsafe {
        while let Some(f) = (*w).sleepers.take_due(now) {
            SLEEPING -= 1;
            (*f).parked = Park::None;
            make_ready(f);
        }
        while let Some(t) = (*w).timers.take_due(now) {
            TIMERS -= 1;
            forget_timer(t);
            if crate::record::on() {
                // An ordered operation of a recorded run, which no fiber
                // makes: the replay fires the timeout at this place.
                crate::record::result(crate::record::FIRE, (*(*t).fiber).number, (*t).id, 0);
            }
            cancel_locked((*t).fiber, (*t).id);
            crate::raw_free(t.cast());
        }
        let next = match ((*w).sleepers.first(), (*w).timers.first()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        (*w).due.store(next.unwrap_or(u64::MAX), Ordering::Release);
        next
    }
}

/// Something of `w` waits until `at`: [`cancelled`] looks again then.
/// `LOCK` held.
fn due_by(w: *mut Worker, at: u64) {
    // SAFETY: `LOCK` is held; workers live for the program.
    unsafe {
        if at < (*w).due.load(Ordering::Relaxed) {
            (*w).due.store(at, Ordering::Release);
        }
    }
}

/// Take the timeout `t` out of the list of its fiber.
///
/// # Safety
/// `LOCK` held; `t` is a live timeout of a live fiber.
unsafe fn forget_timer(t: *mut Timer) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let mut link = &raw mut (*(*(*t).fiber).rest).timers;
        while !(*link).is_null() && *link != t {
            link = &raw mut (**link).next;
        }
        if *link == t {
            *link = (*t).next;
        }
    }
}

/// Whether cancellation `a` goes further than `b` (0: none): a scope's
/// or a task's over a timeout's, and an outer timeout (armed earlier, a
/// smaller number) over an inner one.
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

/// Add `reason` to a fiber's cancellation, `at`: the reason it has, and the
/// one that follows when that one ends. A timeout's reason is forgotten
/// with that timeout, and a stronger one that came meanwhile is not
/// dropped.
///
/// # Safety
/// `LOCK` is held; `at` are two fields of a live fiber.
unsafe fn add_reason(at: (*mut u64, *mut u64), reason: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let first = *at.0;
        if first == 0 {
            AtomicU64::from_ptr(at.0).store(reason, Ordering::SeqCst);
        } else if first < TASK_FAILED && outranks(reason, first) && outranks(reason, *at.1) {
            *at.1 = reason;
        }
    }
}

/// Cancel `f` for `reason`: mark it, and wake it if it is parked where
/// it can leave. `LOCK` held.
fn cancel_locked(f: *mut Fiber, reason: u64) {
    cancel_from(f, reason, reason == CANCELLED || reason == SIBLING_FAILED);
}

/// [`cancel_locked`], where `outside` says that the reason comes from
/// outside the `close()` that `f` may be in; a timeout's does when it was
/// armed before.
fn cancel_from(f: *mut Fiber, reason: u64, outside: bool) {
    // SAFETY: `LOCK` is held; `f` is a live fiber.
    unsafe {
        if (*f).done {
            return;
        }
        // Said before looking at `shield`: see `cancelling`.
        (*f).cancelling.store(true, Ordering::SeqCst);
        let shielded = AtomicU32::from_ptr(&raw mut (*f).shield).load(Ordering::SeqCst) > 0;
        // A fiber in a `close()` has its `rest`, and does not leave it while
        // `cancelling` is set.
        if shielded && (outside || reason < (*(*f).rest).shield_from) {
            // From outside the cleanup it is in: it fails at its first
            // parking point after.
            add_reason((&raw mut (*(*f).rest).held_cancel, &raw mut (*(*f).rest).held_queued), reason);
            (*f).cancelling.store(false, Ordering::SeqCst);
            return;
        }
        add_reason((&raw mut (*f).cancel, &raw mut (*f).queued_cancel), reason);
        (*f).cancelling.store(false, Ordering::SeqCst);
        // A fiber waiting on a condition says so in `cond`, which it sets
        // under the lock of the object's queues before it looks at
        // `cancel` once more: one of the two sees the other.
        let m = (*f).cond.load(Ordering::SeqCst);
        if !m.is_null() {
            let at = mlock(m);
            let mut woken = null_mut();
            if (*f).cond.load(Ordering::SeqCst) == m {
                // Back to waiting for the lock: the fiber fails once it
                // holds it again, so the method's cleanups run under it.
                wait_remove(m, f);
                (*f).cond.store(null_mut(), Ordering::SeqCst);
                (*f).parked = Park::None;
                queue_push(m, f);
                if owner(m).load(Ordering::SeqCst).is_null() {
                    woken = take_next(m);
                }
            }
            munlock(at);
            if !woken.is_null() {
                make_ready_here(woken);
            }
            return;
        }
        // A fiber in `await` says so in `awaited`, in the same way, under
        // the lock of the end of the fiber it waits for.
        let target = (*f).awaited.load(Ordering::SeqCst);
        if !target.is_null() {
            // Taken out of `waiter` in one step: either this ends the wait,
            // or the end of `target` does, or `f` itself that saw the
            // cancellation before it parked.
            let waits = waiter(target).compare_exchange(f, null_mut(), Ordering::SeqCst, Ordering::SeqCst).is_ok();
            if waits {
                (*f).awaited.store(null_mut(), Ordering::SeqCst);
            }
            // Otherwise the fiber it waited for has ended, and wakes it.
            if waits {
                (*f).parked = Park::None;
                make_ready(f);
            }
            return;
        }
        // One that waits for a socket says so in `on_fd`, in the same way,
        // under the lock of the socket's state.
        while (*f).on_fd.load(Ordering::SeqCst) {
            let Park::Io(fd, write) = core::ptr::read_volatile(&raw const (*f).parked) else {
                core::hint::spin_loop();
                continue;
            };
            let slot = fd_at(fd);
            if slot.is_null() {
                continue;
            }
            short_lock(&(*slot).busy);
            // It may have been woken since, and wait for another by now.
            let waits = (*f).on_fd.load(Ordering::SeqCst)
                && matches!((*f).parked, Park::Io(at, way) if at == fd && way == write);
            if waits {
                let mut link = if write { &raw mut (*slot).writer } else { &raw mut (*slot).reader };
                while !(*link).is_null() && *link != f {
                    link = &raw mut (**link).next;
                }
                if *link == f {
                    *link = (*f).next;
                }
                (*f).next = null_mut();
                off_fd(f);
            }
            (*slot).busy.store(false, Ordering::Release);
            if waits {
                make_ready(f);
                return;
            }
        }
        // SAFETY: a fiber changes its own `parked` to and from a
        // condition, an `await` or a socket without `LOCK`; every other
        // value under it.
        match core::ptr::read_volatile(&raw const (*f).parked) {
            Park::None | Park::Condition(_) | Park::Wait(_) | Park::Io(..) => return,
            Park::Sleep => {
                let w = (*f).worker;
                if (*w).sleepers.remove(f) {
                    SLEEPING -= 1;
                }
                make_ready(f);
            }
            Park::Join(target) => {
                // Cancelling a block cancels its tasks (11.4); it still
                // waits for them, so it stays parked.
                cancel_locked(target, CANCELLED);
                return;
            }
        }
        (*f).parked = Park::None;
    }
}

/// The failure of the current fiber if it is cancelled, or null.
fn cancelled() -> *mut u8 {
    // Most checks find nothing to do: no cancellation, and nothing of
    // this worker due yet. They take no lock. `cancel` is written under
    // `LOCK` by whoever cancels; a cancellation that lands just after this
    // read is seen at the next check, as it would be had it landed just
    // after the lock was let go.
    let w = worker();
    let me = current();
    // SAFETY: the running fiber, and its worker, live for the call;
    // `cancel` is a `u64` read atomically.
    // In a recorded run each look is an ordered operation, written under
    // `LOCK` with what it found, so that it has its place among the
    // cancellations.
    let recorded = crate::record::on();
    let quiet = !recorded
        && unsafe {
            AtomicU64::from_ptr(&raw mut (*me).cancel).load(Ordering::Acquire) == 0 && {
                // Nothing due: no clock read.
                let due = (*w).due.load(Ordering::Acquire);
                due == u64::MAX || clock(w) < due
            }
        };
    if quiet {
        return null_mut();
    }
    let want = if recorded { crate::record::turn(crate::record::CHECK, 0) } else { 0 };
    // SAFETY: the running fiber; its `cancel` changes only under `LOCK`,
    // which the caller does not hold, and is read once.
    let reason = unsafe {
        lock();
        // A fiber that does not park has its timeouts fire here.
        wake_sleepers(worker());
        let me = current();
        let r = (*me).cancel;
        if r == TASK_FAILED {
            // A task's failure is raised once, like any failure: whatever
            // handles it has handled it (chapter 11.3).
            (*me).cancel = 0;
        }
        if recorded {
            crate::record::result(crate::record::CHECK, 0, r, want);
        }
        unlock();
        r
    };
    if reason == 0 {
        return null_mut();
    }
    if reason == TASK_FAILED {
        // SAFETY: the running fiber; only it clears `task_failure`.
        let f = unsafe { first_failure(current()) };
        if !f.is_null() {
            // SAFETY: a counted failure.
            unsafe { crate::dovy_rt_retain(f) };
            return f;
        }
    }
    crate::unwind::cancellation(reason)
}

/// Stop the current fiber, which something else makes ready again, and
/// run the next one of this worker. Called with `LOCK` held, which it
/// releases.
fn park_locked() {
    group_park(current(), true);
    park_counted();
}

/// [`park_locked`] once the fiber no longer counts for its test clock.
fn park_counted() {
    let w = worker();
    let me = current();
    // SAFETY: `LOCK` is held until the switch; fibers stay on their
    // worker, so only this thread resumes `me`.
    unsafe {
        if (*me).done {
            (*w).zombie = me;
        }
        let mut spun = core::mem::replace(&mut (*w).looked, false);
        loop {
            let mut next = pop_ready(w);
            let kept = under_foreign(w);
            if next.is_null() && kept && !(*w).ready_head.is_null() {
                // Foreign frames stay on this thread until a fiber parked
                // in a callback goes on: the others run elsewhere, or here
                // when there is no other carrier to be had.
                if relieve(w, true) {
                    continue;
                }
                next = pop_first(w);
            }
            if next.is_null() && ((*me).done || !(*(*me).rest).moving.is_null()) {
                // Not wait on the stack of a finished fiber, nor of one
                // that moves to another carrier.
                next = idler(w);
                (*w).ended = true;
            }
            if !next.is_null() {
                unlock();
                if next != me {
                    switch_to(w, me, next);
                } else {
                    runs_again(me);
                }
                return;
            }
            let due = wake_sleepers(w);
            // What came for its own sockets, before it takes from others.
            #[cfg(any(target_os = "linux", target_os = "android"))]
            if (*w).ready_head.is_null() && STARTED > 1 && poll_for_poller(w, false) {
                continue;
            }
            if !(*w).ready_head.is_null()
                || (!(*w).pinned && !kept && (!(*w).spare || (*w).lent) && steal(w) && {
                    stats::count(Stat::Steal);
                    crate::counters::count(C::Steals);
                    true
                })
            {
                continue;
            }
            if let (false, Some(at)) = ((*w).sim.is_null(), due) {
                // Nothing of the simulation can run before its next timer:
                // its clock jumps there.
                let sim = (*w).sim;
                (*sim).now = (*sim).now.max(at);
                stats::count(Stat::SimJump);
                continue;
            }
            // Neither look for work nor sleep on the stack of a fiber that
            // could run elsewhere:
            // who wakes it could not take it along, and two fibers that
            // hand each other values would wake each other's threads for
            // each one, for as long as they run (the four stages of
            // the benchmark `channels` took twice as long whenever two
            // carriers had come to share them). One that waits for the
            // network or for a time is woken by no fiber: it stays, and the
            // carrier saves two switches and the fiber a cold cache. One
            // that joins another's thread has to leave its stack to go.
            let joins = !(*(*me).rest).joins.is_null();
            if (STARTED > 1 || joins)
                && !kept
                && (*w).sim.is_null()
                && !(*w).pinned
                && me != (*w).idler
                && !(*me).stack.is_null()
                && (joins || (*(*me).rest).pins == 0 && !matches!((*me).parked, Park::Io(..) | Park::Sleep))
            {
                (*w).looked = spun;
                next = idler(w);
                unlock();
                switch_to(w, me, next);
                return;
            }
            // Once per park: a queue with only fibers that cannot move
            // would keep a spinning carrier from ever sleeping.
            if STARTED > 1 && !spun && !kept && (!(*w).spare || (*w).lent) {
                spun = true;
                // Work may have come while `LOCK` was free: look again.
                spin(w);
                continue;
            }
            // One carrier sleeps at the sockets rather than at its
            // condition ([`WATCHER`]).
            #[cfg(target_os = "linux")]
            let watches = may_watch(w, due.is_some());
            #[cfg(target_os = "android")]
            let watches = false;
            // The sockets, when the poller leaves them to the carriers.
            #[cfg(any(target_os = "linux", target_os = "android"))]
            if !watches && poll_for_poller(w, true) {
                continue;
            }
            // A carrier that makes a fiber ready without `LOCK` wakes this
            // one only if it finds it idle: with the queue's lock held,
            // either the fiber is seen here or `idle` is seen there.
            qlock(w);
            if !(*w).ready_head.is_null() {
                qunlock(w);
                continue;
            }
            (*w).idle = true;
            (*w).lent = false;
            qunlock(w);
            #[cfg(any(target_os = "linux", target_os = "android"))]
            if !watches {
                end_nap();
            }
            *running(w) -= 1;
            if RUNNING == 0
                && SPARES_RUNNING == 0
                && SLEEPING == 0
                && TIMERS == 0
                && IO_PENDING == 0
                && fd_waiting() == 0
                && EXTERNAL == 0
                && !LIBRARY
                && !DEADLOCKED
            {
                // Said once: another carrier that looks again before the
                // program has ended waits for its end.
                DEADLOCKED = true;
                unlock();
                if crate::record::on() {
                    // A recording says that its program ended this way.
                    crate::record::result(crate::record::DEADLOCK, 0, 0, 0);
                }
                deadlocked();
            }
            // From here on a signal finds no poll: a thread answers it.
            crate::diag::start();
            let since = stats::start();
            let slept = sys::now();
            let timeout = due.map(|t| t.saturating_sub(clock(w)));
            signal_now();
            stats::releasing();
            let here = 0u8;
            (*w).idle_sp.store(&raw const here as usize, Ordering::Release);
            #[cfg(target_os = "linux")]
            if watches {
                watch_sockets(w, timeout);
            } else {
                sys::cond_wait((*w).cond, LOCK, timeout);
            }
            #[cfg(not(target_os = "linux"))]
            sys::cond_wait((*w).cond, LOCK, timeout);
            (*w).idle_sp.store(0, Ordering::Release);
            apply_mode(w);
            stats::acquired(stats::taking(line!()));
            stats::waited(Stat::Idle, since);
            qlock(w);
            let next = (*w).ready_head;
            let came = if next.is_null() { u64::MAX } else { (*next).ready_at.saturating_sub(slept) };
            qunlock(w);
            if came < SPIN_NANOS - (*w).spin_nanos {
                // A longer look would have found it, and saved the wake.
                (*w).spin_nanos = SPIN_NANOS;
            }
            if !(*w).sim.is_null() {
                stats::waited(Stat::IdleSim, since);
            }
            if timeout.is_some_and(|t| t < 2_000_000) {
                stats::waited(Stat::IdleShort, since);
            }
            if (*w).idle {
                // A timer, or a spurious wake.
                (*w).idle = false;
                *running(w) += 1;
            }
            if !SHARED_LOOP.0.load(Ordering::Relaxed).is_null() {
                // Woken for a parallel loop: its parts are taken in `spin`.
                spun = false;
            }
        }
    }
}

/// Leave the fiber `me`, which runs on `w`, for `next`, taken out of
/// `w`'s queue: returns when `me` runs again.
///
/// # Safety
/// Called by the thread of `w` without `LOCK`; `next` is not `me`.
unsafe fn switch_to(w: *mut Worker, me: *mut Fiber, next: *mut Fiber) {
    // SAFETY: guaranteed by the caller; only this thread writes these
    // fields of its worker, and a fiber out of every queue is its own.
    unsafe {
        (*w).current = next;
        off_cpu(next).store(false, Ordering::Relaxed);
        (*w).previous = me;
        if (*next).handed {
            (*next).handed = false;
        } else {
            (*w).slice_start = (*w).time.load(Ordering::Relaxed);
        }
        (*w).preempt = false;
        stats::count(Stat::Switch);
        crate::counters::count(C::Switches);
        if (*next).fresh {
            first_run(next);
        }
        switch(&raw mut (*me).sp, (*next).sp);
        after_switch(worker());
        runs_again(me);
    }
}

/// The running fiber `me` was ready and runs: while waits are recorded,
/// note how long it waited for a carrier.
///
/// # Safety
/// `me` is the running fiber; no lock of the scheduler is held.
#[inline]
unsafe fn runs_again(me: *mut Fiber) {
    // SAFETY: only the running fiber reads and clears its own field.
    unsafe {
        if (*me).waits || !(*me).lent_next.is_null() {
            (*me).waits = false;
            (*me).lent = core::mem::replace(&mut (*me).lent_next, null_mut());
        }
        if (*me).woken_at != 0 {
            let since = core::mem::replace(&mut (*me).woken_at, 0);
            crate::watch::waited_for_carrier(since);
        }
    }
}

/// Stop the current fiber, which waits in a queue of an object lock, and
/// run the next ready one of this carrier, without `LOCK`: only when the
/// carrier has nothing to run does it take `LOCK`, to look for work and
/// to sleep. The fiber may already be ready again, and is then found in
/// the queue like any other, or runs on.
fn park_free() {
    let w = worker();
    let me = current();
    group_park(me, false);
    let next = pop_ready(w);
    if next.is_null() {
        lock();
        park_counted();
    } else if next != me {
        // SAFETY: this thread's worker and its current fiber.
        unsafe { switch_to(w, me, next) }
    } else {
        // SAFETY: the running fiber.
        unsafe { runs_again(me) }
    }
}

/// Give the fiber `f`, about to run for the first time, its stack.
///
/// # Safety
/// `f` is a fiber `dovy_rt_fiber_start` made that has not run, taken out
/// of its ready queue by this carrier, which runs it next.
unsafe fn first_run(f: *mut Fiber) {
    let stack = stack_take();
    if stack.is_null() {
        crate::fail_plain(b"no memory for another fiber's stack (each takes a mapping of its own, and the system limits how many a process has)");
    }
    // SAFETY: guaranteed by the caller; the top of the stack is ours to
    // lay out.
    unsafe {
        (*f).stack = stack;
        let rest = rest_new();
        (*rest).parent = (*f).sp.addr();
        // Before `sp` goes: `each_parent` may look now.
        AtomicPtr::from_ptr(&raw mut (*f).rest).store(rest, Ordering::Release);
        AtomicPtr::from_ptr(&raw mut (*f).sp).store(initial_frame(stack, stack.add(STACK_SIZE), f), Ordering::Release);
        valgrind_stack(stack, stack.add(STACK_SIZE));
        (*f).fresh = false;
    }
}

/// How long a ready fiber waits for its own carrier before another
/// carrier may take it, in nanoseconds.
const STEAL_AFTER_NANOS: u64 = 200_000;

/// The longest a carrier with nothing to run looks for work before it
/// sleeps, in nanoseconds.
const SPIN_NANOS: u64 = 50_000;

/// The shortest such look, once spins keep finding nothing.
const SPIN_MIN_NANOS: u64 = 2_000;

/// Until when, on the clock of [`sys::now`], carriers keep looking for
/// work instead of sleeping, because tasks were started a moment ago. A
/// program that shares out its work in tasks (a matrix product split by
/// rows) starts them again and again, microseconds apart: a carrier that
/// sleeps between two such rounds takes longer to wake (a system call,
/// and on a virtual machine up to hundreds of microseconds) than the
/// round's work, which then runs on one carrier alone. Thread pools for
/// numeric work keep their threads looking for a while for the same
/// reason.
static BURST_UNTIL: Apart<AtomicU64> = Apart(AtomicU64::new(0));

/// How long carriers stay awake after a task was started, in nanoseconds.
const BURST_NANOS: u64 = 1_000_000;

/// How fast the times of burst spins that ended with a new task and of
/// the others decay ([`spin`]): by 1/`BURST_DECAY` at each burst spin.
const BURST_DECAY: u64 = 64;

/// The time of burst spins ending with a new task that a carrier starts
/// with, in nanoseconds: a few misses at first do not stop it spinning in
/// bursts.
const BURST_CREDIT: u64 = 4 * BURST_NANOS;

/// While a carrier's burst spins do not pay, each of its spins in a burst
/// takes 1/`BURST_RETRY` off the time they missed: it tries again after
/// some hundreds of spins.
const BURST_RETRY: u64 = 256;

/// Carriers looking for work without `LOCK` right now ([`spin`]).
static SPINNING: Apart<AtomicUsize> = Apart(AtomicUsize::new(0));

/// How often a spinning carrier looks at the sockets, in nanoseconds:
/// each look is a system call, and spinning carriers that made one every
/// few hundred nanoseconds spent most of their spin in the kernel (a
/// 3-node Dovy-Broker cluster made 780,000 a second).
const SPIN_POLL_NANOS: u64 = 5_000;

/// A spinning carrier is looking at the sockets: the others need not.
static SPIN_POLLING: Apart<AtomicBool> = Apart(AtomicBool::new(false));

/// Look for work without `LOCK` for a short while before sleeping: a fiber
/// woken on another carrier (a channel hand-off) usually is, within
/// microseconds, and a carrier that has not gone to sleep needs no system
/// call to wake. Called with `LOCK` held, which it holds again on return.
///
/// Spinning burns a core that other carriers, or other processes on the
/// machine, could use, so it is kept in proportion, as Go's scheduler
/// does: at most half as many carriers spin as there are carriers running
/// fibers, and each carrier's spin adapts, doubling (up to `SPIN_NANOS`)
/// after a spin that found work and halving (down to `SPIN_MIN_NANOS`)
/// after one that found none. A carrier that may not spin goes straight
/// to sleep; whoever makes a fiber ready wakes it as before.
///
/// In a burst of tasks ([`BURST_UNTIL`]) any idle carrier may spin, to
/// the burst's end, while such spins pay: while they end with a new task
/// to run, which is what they are for. Numeric code that starts tasks
/// round after round finds the next round's tasks in most of them, and
/// keeps every carrier looking through the gaps between rounds (in the
/// language model of `bench/ai`, two thirds of the time of burst spins
/// ended with a new task). A server that starts a task for each request, all
/// the time, is in a burst all the time, and its carriers spun to the
/// burst's end to find nothing, or a fiber woken by another (which a
/// short spin finds as well): 90% of that time, half of a Dovy-Broker
/// node's processor time. So each carrier keeps the time of its burst
/// spins that ended with a new task and of the others, both decaying
/// ([`Worker::burst_found`], [`Worker::burst_missed`]), and spins to a
/// burst's end only while the second is no more than the first; otherwise
/// it spins in a burst as it does outside one, and each such spin makes
/// the time missed decay a little, so that the carrier tries again now
/// and then.
fn spin(w: *mut Worker) {
    // SAFETY: `LOCK` is held, which guards `RUNNING`; only this thread
    // touches its worker's `spin_nanos`.
    unsafe {
        let running = RUNNING;
        let spinning = SPINNING.load(Ordering::Relaxed);
        let burst = BURST_UNTIL.load(Ordering::Relaxed);
        let start = sys::now();
        let in_burst = (*w).sim.is_null() && !(*w).pinned && start < burst;
        let bursting = in_burst && (*w).burst_missed <= (*w).burst_found;
        let job = !SHARED_LOOP.0.load(Ordering::Relaxed).is_null();
        if spinning * 2 >= running.max(1) && !bursting && !job {
            stats::count(Stat::SpinSkipped);
            return;
        }
        SPINNING.fetch_add(1, Ordering::Relaxed);
        stats::count(Stat::Spin);
        let own = (*w).spin_nanos;
        let budget = if bursting { own.max(burst - start) } else { own };
        unlock();
        let mut found = false;
        let mut found_task = false;
        let mut helped = false;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let mut polled = start;
        // When the look started: again after parts of a parallel loop
        // run here, which may take longer than the whole budget and
        // would otherwise send the carrier to sleep as the loop ends.
        let mut from = start;
        let mut parts = false;
        'spin: loop {
            for _ in 0..64 {
                // Racy reads of the queues, only as a hint: what is found
                // is taken under `LOCK`.
                if !core::ptr::read_volatile(&raw const (*w).ready_head).is_null() {
                    found = true;
                    break 'spin;
                }
                if in_burst && new_task_anywhere() {
                    found = true;
                    found_task = true;
                    break 'spin;
                }
                // Parts of a parallel loop run here, between two looks at
                // the queues; the spin goes on after them.
                if !SHARED_LOOP.0.load(Ordering::Relaxed).is_null() && (*w).sim.is_null() && !(*w).pinned && help_job(w)
                {
                    helped = true;
                    parts = true;
                }
                core::hint::spin_loop();
            }
            let now = sys::now();
            // Sockets that became ready: their fibers run here, with no
            // hand-off through the poller thread and no wake-up of a
            // sleeping carrier.
            #[cfg(any(target_os = "linux", target_os = "android"))]
            if POLLER >= 0
                && (*w).sim.is_null()
                && !(*w).pinned
                && now.saturating_sub(polled) >= SPIN_POLL_NANOS
                && !SPIN_POLLING.swap(true, Ordering::Acquire)
            {
                polled = now;
                stats::count(Stat::SpinPoll);
                look_at_parts(w, true);
                SPIN_POLLING.store(false, Ordering::Release);
            }
            if parts {
                parts = false;
                from = now;
            }
            // In a burst the look lasts to the burst's end as it is
            // now (a parallel loop moves it on as it ends), a burst's
            // length from `from` at most: tasks started all the time
            // do not keep a carrier that gets none of them looking.
            let until = if bursting {
                (from + own).max(BURST_UNTIL.load(Ordering::Relaxed).min(from + BURST_NANOS))
            } else {
                from + budget
            };
            if now > until {
                break;
            }
        }
        SPINNING.fetch_sub(1, Ordering::Relaxed);
        if !found {
            stats::waited(Stat::SpinMissed, start);
        }
        (*w).spin_nanos = if found || helped { (own * 2).min(SPIN_NANOS) } else { (own / 2).max(SPIN_MIN_NANOS) };
        if bursting {
            let spent = sys::now().saturating_sub(start);
            if found_task || helped {
                (*w).burst_found += spent;
            } else {
                (*w).burst_missed += spent;
            }
            (*w).burst_found -= (*w).burst_found / BURST_DECAY;
            (*w).burst_missed -= (*w).burst_missed / BURST_DECAY;
        } else if in_burst {
            (*w).burst_missed -= (*w).burst_missed / BURST_RETRY;
        }
        lock();
    }
}

#[track_caller]
fn park() {
    lock();
    park_locked();
}

/// What runs on a worker right after a switch: the fiber switched away
/// from, if it finished, is now off its stack.
fn after_switch(w: *mut Worker) {
    apply_mode(w);
    // SAFETY: only this worker's thread touches `zombie` and `previous`,
    // and only the fiber itself, which ran here last, sets `moving`.
    unsafe {
        let p = (*w).previous;
        if !p.is_null() {
            (*w).previous = null_mut();
            let to = (*(*p).rest).moving;
            if to.is_null() {
                // Without `LOCK`, which every switch of every carrier took
                // for this alone: a carrier that reads it under `LOCK` a
                // moment too early leaves the fiber where it is, and no
                // other carrier clears it before it has seen it set.
                off_cpu(p).store(true, Ordering::Release);
            } else {
                lock();
                off_cpu(p).store(true, Ordering::SeqCst);
                (*(*p).rest).moving = null_mut();
                (*p).worker = to;
                // It went on being counted while it moved.
                enqueue(p, true);
                unlock();
            }
        }
        // A worker that frees more blocks than it takes hands the
        // surplus to the others now and then (`pool::spill`).
        if INIT.load(Ordering::Relaxed) == 2 {
            crate::pool::spill_sometimes(&raw mut (*w).pool);
        }
        let z = (*w).zombie;
        if !z.is_null() {
            (*w).zombie = null_mut();
            // Its stack goes to the next fiber that starts, not to the
            // one that joins it, which may come much later: a million
            // finished tasks waiting to be awaited hold no stacks.
            let stack = core::mem::replace(&mut (*z).stack, null_mut());
            if !(*z).leaves {
                rest_give(core::mem::replace(&mut (*z).rest, null_mut()));
            }
            (*z).exited.store(true, Ordering::Release);
            if !stack.is_null() {
                stack_give(stack);
            }
        }
    }
}

/// The worker's idle fiber, made the first time one is needed.
fn idler(w: *mut Worker) -> *mut Fiber {
    // SAFETY: `LOCK` is held; the new fiber is laid out as in
    // `dovy_rt_fiber_start`.
    unsafe {
        if (*w).idler.is_null() {
            // Laid out for the check where there is one: what a fiber
            // leaves behind may be released from here.
            let stack = if CHECKED { stack_forever() } else { sys::stack_alloc(IDLE_STACK) };
            if stack.is_null() {
                crate::fail_plain(b"no memory for another fiber's stack (each takes a mapping of its own, and the system limits how many a process has)");
            }
            let f = fiber_new();
            f.write(Fiber { stack, entry: idle_main, worker: w, rest: rest_new(), ..thread_fiber() });
            let size = if CHECKED { STACK_SIZE } else { IDLE_STACK };
            (*f).sp = initial_frame(stack, stack.add(size), f);
            valgrind_stack(stack, stack.add(size));
            (*w).idler = f;
        }
        (*w).idler
    }
}

/// Room for what a worker does with no fiber to run, the end of the program
/// included: a function of `fs` or `process` has a buffer of 64 KB there.
const IDLE_STACK: usize = 256 * 1024;

/// The idle fiber: waits for work, and is never made ready itself.
extern "C" fn idle_main(_: *mut u8) {
    loop {
        // Once a fiber finished, free blocks this worker holds beyond its
        // share go where other workers can reuse them (`pool::spill`).
        // SAFETY: this thread's own worker and pool, used by nothing else
        // while its idle fiber runs.
        unsafe {
            if core::mem::replace(&mut (*worker()).ended, false) {
                crate::pool::spill(pool(), true);
            }
        }
        park();
    }
}

/// A thread of the pool: it waits for fibers placed on it.
fn worker_main(w: *mut u8) {
    sys::worker_set(w);
    // SAFETY: this thread's worker, which no fiber runs on yet.
    unsafe {
        (*w.cast::<Worker>()).own_stack = true;
        (*w.cast::<Worker>()).thread.store(sys::thread_id(), Ordering::Release);
        #[cfg(any(target_os = "linux", target_os = "android"))]
        crate::hardware::thread_starts(&(*w.cast::<Worker>()).hardware);
    }
    publish_pool();
    // Its own fiber is never made ready, so this never returns.
    park();
}

/// Start the rest of the pool. `LOCK` held.
fn start_pool() {
    // SAFETY: `LOCK` is held.
    unsafe {
        while STARTED < COUNT {
            let w = WORKERS.add(STARTED);
            if !sys::thread_spawn(worker_main, w.cast()) {
                COUNT = STARTED;
                break;
            }
            STARTED += 1;
            RUNNING += 1;
        }
        if !TICKER_STARTED {
            TICKER_STARTED = sys::thread_spawn(ticker, null_mut());
        }
    }
}

/// The preemption ticker (chapter 11.1): marks each carrier whose fiber
/// has run past its slice while others wait in its queue. It waits for a
/// ready fiber when no queue holds one.
fn ticker(_: *mut u8) {
    lock();
    // SAFETY: `LOCK` is held, except inside `cond_wait`.
    unsafe {
        let (mut looked, mut unused, mut last_busy) = (sys::now(), 0, 0u64);
        loop {
            let now = sys::now();
            if CHECKED && now.saturating_sub(looked) >= TRIM_EVERY {
                looked = now;
                unused = stacks_unused();
            }
            if unused > 0 {
                let most = unused.min(TRIM_AT_ONCE);
                unused -= most;
                unlock();
                stacks_trim(most);
                lock();
            }
            let (mut busy, mut any, mut due) = (false, false, u64::MAX);
            // Said before the queues are read: a carrier that queues a
            // fiber without `LOCK` reads it after, and then waits for
            // `LOCK` to signal this thread.
            TICKER_IDLE.store(true, Ordering::SeqCst);
            let mut lost = SPARES_RUNNING > 0;
            for w in carriers() {
                (*w).time.store(now, Ordering::Relaxed);
                look_at_call(w, now);
                // An idle carrier wakes for its own sleepers and timeouts.
                // One whose fiber computes does not look at them: they
                // are made ready here, for that fiber to be preempted or
                // another carrier to take them.
                if !(*w).idle && (*w).sim.is_null() {
                    if (*w).due.load(Ordering::Relaxed) <= now {
                        wake_sleepers(w);
                    }
                    due = due.min((*w).due.load(Ordering::Relaxed));
                }
                if !(*w).idle && away(w) {
                    lost = true;
                    relieve(w, false);
                }
                qlock(w);
                let oldest = if (*w).ready_len == 0 { None } else { Some((*(*w).ready_head).ready_at) };
                qunlock(w);
                let Some(oldest) = oldest.filter(|_| !(*w).idle) else {
                    (*w).preempt = false;
                    continue;
                };
                busy = true;
                // Work waits on a busy carrier while another sleeps: that
                // one takes it over (see `steal`).
                if RUNNING < STARTED && now.saturating_sub(oldest) > STEAL_AFTER_NANOS {
                    for j in 0..STARTED {
                        let other = WORKERS.add(j);
                        if (*other).idle && !under_foreign(other) {
                            wake(other);
                            break;
                        }
                    }
                }
                if now.saturating_sub((*w).slice_start) >= SLICE {
                    (*w).preempt = true;
                }
                any |= (*w).preempt;
            }
            if lost && balance_spares(now) {
                busy = true;
                any = true;
            }
            // A sleeper woken above may have gone to a carrier this pass had
            // looked at. Its signal came while this thread was awake, and no
            // one signals again: without another pass nothing would be
            // preempted any more.
            busy |= !TICKER_IDLE.load(Ordering::SeqCst);
            dovy_rt_preempt.store(any as u8, Ordering::Relaxed);
            if busy {
                last_busy = now;
            }
            // For `TICKER_LINGER` after its queues were last busy it keeps
            // ticking rather than wait to be told of a ready fiber: under
            // load the queues empty and fill again all the time, and each
            // fill would otherwise take `LOCK` and wake this thread.
            let lingers = now.saturating_sub(last_busy) < TICKER_LINGER;
            if busy || lingers {
                TICKER_IDLE.store(false, Ordering::SeqCst);
            }
            signal_now();
            stats::releasing();
            // With nothing to run it sleeps until there is or a sleeper of
            // a busy carrier is due, unless stacks are kept that may go
            // back.
            // SAFETY: a racy read, as a hint.
            let kept = CHECKED && core::ptr::read_volatile(&raw const KEPT_COUNT) > KEPT_STACKS;
            let wait = if busy || lingers || unused > 0 {
                Some(TICK)
            } else {
                let due = (due != u64::MAX).then(|| due.saturating_sub(now).max(1));
                if kept { Some(due.map_or(TRIM_EVERY, |d| d.min(TRIM_EVERY))) } else { due }
            };
            sys::cond_wait(TICK_COND, LOCK, wait);
            stats::acquired(stats::taking(line!()));
        }
    }
}

/// Clear the preemption flag once no carrier is marked. `LOCK` held.
fn refresh_preempt() {
    // SAFETY: `LOCK` is held.
    unsafe {
        // A diagnostics request also waits for a poll.
        let on = crate::watch::sees_allocations();
        let any = crate::diag::wanted()
            || carriers().any(|w| {
                let w = &*w;
                w.preempt || (w.no_pool.load(Ordering::Relaxed) != on && !w.idle)
            });
        dovy_rt_preempt.store(any as u8, Ordering::Relaxed);
    }
}

/// The slow path of a preemption poll: yield if this carrier is marked.
/// A fiber that holds locks keeps them while it waits (chapter 11.6).
///
/// A callback from foreign code does not yield: the code that called it may
/// hold a lock of its own (a Rust `Mutex`, C's `pthread_once`), which the
/// runtime cannot see. The fiber stays on its carrier, so the next fiber to
/// want that lock there would block the carrier's thread, and with it the
/// only one that can let the lock go.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_preempt_poll() {
    let w = worker();
    if w.is_null() {
        return;
    }
    // SAFETY: this thread's worker.
    unsafe { (*w).polled.store(true, Ordering::SeqCst) };
    // SAFETY: this thread's worker.
    let told = unsafe { (*w).no_pool.load(Ordering::Relaxed) } != crate::watch::sees_allocations();
    if told || crate::diag::wanted() {
        apply_mode(w);
        crate::diag::start();
        lock();
        refresh_preempt();
        unlock();
    }
    // The flag is set while any carrier is marked: the others go on
    // without `LOCK`, which every poll of every carrier took meanwhile
    // (96 million times in the Dovy-DB cluster tests on Windows). A racy
    // read, as a hint: the ticker marks under `LOCK`, and a mark missed
    // here is seen at the next poll.
    // SAFETY: the worker of this thread, which lives as long as the pool.
    // A part of a parallel loop runs on a fiber that is parking: it is
    // not that fiber's turn to yield.
    if !unsafe { core::ptr::read_volatile(&raw const (*w).preempt) } || unsafe { (*w).in_job } {
        return;
    }
    // Inside an operation of a lock-free collection, or with a short lock
    // held, the mark stays, and the fiber yields at its first poll after it.
    // SAFETY: the worker of this thread and the fiber it runs, if any.
    let short = unsafe { !(*w).current.is_null() && (*(*(*w).current).rest).short };
    if short || crate::epoch::inside() {
        return;
    }
    lock();
    // SAFETY: `LOCK` is held; the worker of this thread.
    unsafe {
        // A program whose carriers never wait has its stacks looked at too.
        crate::diag::start();
        if (*w).preempt {
            (*w).preempt = false;
            refresh_preempt();
            let me = (*w).current;
            // In a callback the mark goes and the ticker sets it again at
            // its next tick, so the polls until then stay fast.
            if (*w).spare
                && !(*w).lent
                && !(*me).stack.is_null()
                && (*(*me).rest).pins == 0
                && (*(*me).rest).foreign == 0
            {
                // A replacement that is no longer needed: its fiber goes on
                // on another carrier, once off this one.
                let to = stand_in(null_mut());
                if !to.is_null() && to != w {
                    crate::counters::count(C::Preemptions);
                    (*(*me).rest).moving = to;
                    park_locked();
                    return;
                }
            }
            if (*w).ready_len > 0 && (*(*me).rest).foreign == 0 {
                crate::counters::count(C::Preemptions);
                make_ready(me);
                park_locked();
                return;
            }
        } else {
            refresh_preempt();
        }
    }
    unlock();
}

/// Where every new fiber starts: run its entry, wake its waiter, and run
/// something else for good.
extern "C" fn fiber_main(f: *mut Fiber) -> ! {
    // SAFETY: `f` is the fiber running this.
    unsafe {
        after_switch(worker());
        runs_again(f);
        ((*f).entry)((*f).arg);
        #[cfg(windows)]
        arch::keep_limit((*f).stack.add(STACK_SIZE));
        crate::counters::count(C::FibersFinished);
        drop_task_failure();
        let context = core::mem::replace(&mut (*f).context, null_mut());
        crate::dovy_rt_release(context);
        let scope = core::mem::replace(&mut (*(*f).rest).scope, null_mut());
        crate::dovy_rt_release(scope);
        // In a recorded run, its end is an ordered operation, before any
        // fiber can see it ended.
        if crate::record::on() {
            crate::record::finished();
        }
        // Its candidates stay with it until the fiber that awaits it takes
        // them over, with its result (`adopt`).
        let w = (*f).worker;
        let locked = outside_pool(w);
        if locked {
            lock();
        }
        (*f).leaves = !(*(&raw const (*(*f).rest).cycles)).is_empty();
        // `done` first: a fiber that finds `ENDED` reads it as true.
        done(f).store(true, Ordering::SeqCst);
        let waiter = waiter(f).swap(FIBER_ENDED, Ordering::SeqCst);
        if locked {
            let sim = (*w).sim;
            if !sim.is_null() {
                (*sim).fibers -= 1;
            }
        }
        if !waiter.is_null() {
            // No longer parked: a cancellation before it runs again must
            // not make it ready a second time, nor touch this fiber. The
            // fiber that waits is rarely there before the end, so this
            // path keeps `LOCK`, under which cancellations are made.
            if !locked {
                lock();
            }
            (*waiter).awaited.store(null_mut(), Ordering::SeqCst);
            (*waiter).parked = Park::None;
            make_ready(waiter);
            if !locked {
                unlock();
            }
        }
        if !locked {
            // The next ready fiber of this carrier, without `LOCK`, which
            // every task took as it ended; with none, the carrier looks
            // for work under it.
            group_park(f, false);
            let next = pop_ready(w);
            if next.is_null() {
                lock();
            } else {
                (*w).zombie = f;
                switch_to(w, f, next);
                unreachable!("a finished fiber was resumed");
            }
        }
    }
    // Counted out here when it ends without `LOCK`, above: what it has
    // left to give up then is nothing.
    park_locked();
    unreachable!("a finished fiber was resumed")
}

/// Start a fiber running `entry(arg)` on the next worker.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_start(entry: extern "C" fn(*mut u8), arg: *mut u8, owned: usize) -> *mut Fiber {
    // In a recorded run, the fiber's number, by an ordered operation of
    // the fiber that starts it.
    let number = if crate::record::on() { crate::record::started() } else { 0 };
    crate::counters::count(C::FibersStarted);
    // A task, which its owner waits for when it drops it.
    crate::dovy_rt_effect_new();
    let f = fiber_new();
    // A carrier of the pool starts a fiber without `LOCK`, once the pool
    // runs: the new fiber joins its creator's task list, the debuggers'
    // list and the carrier's queue under the lock of each.
    let w = worker();
    // SAFETY: racy reads of what `start_pool` sets, once, under `LOCK`.
    let started = unsafe {
        core::ptr::read_volatile(&raw const STARTED) >= core::ptr::read_volatile(&raw const COUNT)
            && core::ptr::read_volatile(&raw const TICKER_STARTED)
    };
    let locked = outside_pool(w) || !started;
    if locked {
        lock();
    }
    // SAFETY: `f` is fresh memory for a `Fiber`; `LOCK` is held where the
    // pool starts and for a carrier outside it.
    unsafe {
        if locked {
            start_pool();
        }
        // On its creator's carrier; an idle one steals it (chapter 11.1).
        // The dedicated thread runs only fibers that moved there.
        let me = (*w).current;
        let w = if w == DEDICATED { WORKERS } else { w };
        let context = if me.is_null() { null_mut() } else { (*me).context };
        crate::dovy_rt_retain(context);
        f.write(Fiber {
            entry,
            arg,
            worker: w,
            off_cpu: true,
            fresh: true,
            context,
            group: if me.is_null() { null_mut() } else { (*me).group },
            sp: core::ptr::without_provenance_mut(if me.is_null() { 0 } else { (*me).id as usize }),
            number,
            ..thread_fiber()
        });
        short_lock(&LISTED_BUSY);
        if owned != 0 && !me.is_null() {
            // A task of its creator's call: a failure of one cancels the
            // others started in the same catch region (chapter 11.3).
            (*f).owner = me;
            (*f).owner_region = (*(*me).rest).region;
            (*f).in_cleanup = (*me).shield > 0;
            (*f).sibling_next = (*me).tasks;
            if !(*me).tasks.is_null() {
                (*(*me).tasks).sibling_prev = f;
            }
            (*me).tasks = f;
        }
        list_fiber(f);
        LISTED_BUSY.store(false, Ordering::Release);
        if !(*w).sim.is_null() {
            (*(*w).sim).fibers += 1;
        }
    }
    ready(f, locked);
    if locked {
        unlock();
    }
    f
}

/// Wait until the fiber has finished; then the current fiber owns what
/// the finished one left (chapter 10.12).
fn wait(f: *mut Fiber, cancellable: bool) {
    let me = current();
    let recorded = crate::record::on();
    // SAFETY: `f` came from `dovy_rt_fiber_start` and is not freed yet.
    unsafe {
        if crate::record::replaying() {
            // The wait is over when the recording says so, and it says
            // whether the fiber had ended then (it had not when a
            // cancellation ended the wait).
            let ended = crate::record::turn(crate::record::JOIN, (*f).number) != 0;
            if ended {
                crate::record::result(crate::record::JOIN, (*f).number, u64::from(done(f).load(Ordering::SeqCst)), 1);
                adopt_left(f);
            }
            return;
        }
        if done(f).load(Ordering::SeqCst) {
            // Finished already, which never changes back: no `LOCK`, which
            // each `await` of a finished task took twice. The fiber wrote
            // its last to what it leaves before it said so.
            if recorded {
                crate::record::result(crate::record::JOIN, (*f).number, 1, 0);
            }
            adopt_left(f);
            return;
        }
    }
    let locked = outside_pool(worker());
    if locked {
        lock();
    }
    let since = sys::ticks();
    // SAFETY: as above; `done` and `waiter` change under the lock of the
    // fiber's end.
    unsafe {
        // Where it waits is written before `f` can see that it does: `f`
        // may end, and wake this fiber, the moment after.
        if cancellable {
            (*me).parked = Park::Wait(f);
            (*me).awaited.store(f, Ordering::SeqCst);
        }
        let mut parks = waits_for(f, me);
        if !parks && cancellable {
            (*me).awaited.store(null_mut(), Ordering::SeqCst);
            (*me).parked = Park::None;
        }
        // Cancelled since the caller looked, before `awaited` said where
        // this fiber waits: it does not wait, unless `f` ended meanwhile
        // and took it to wake it, or who cancels it did.
        if parks
            && cancellable
            && AtomicU64::from_ptr(&raw mut (*me).cancel).load(Ordering::SeqCst) != 0
            && waiter(f).compare_exchange(me, null_mut(), Ordering::SeqCst, Ordering::SeqCst).is_ok()
        {
            (*me).awaited.store(null_mut(), Ordering::SeqCst);
            (*me).parked = Park::None;
            parks = false;
        }
        if parks && locked {
            park_locked();
        } else if parks {
            park_free();
        } else if locked {
            unlock();
        }
        if parks {
            crate::counters::waited(C::TaskWaits, C::TaskTicks, since);
        }
        let ended = done(f).load(Ordering::SeqCst);
        if recorded {
            crate::record::result(crate::record::JOIN, (*f).number, u64::from(ended), 0);
        }
        if ended {
            // The fiber wrote its last to what it leaves before it said
            // so.
            adopt_left(f);
        }
    }
}

/// The wait for a task at the end of the block holding it, or as the
/// block is left by a jump (chapter 11.3): not a cancellation point of its
/// own, so a cleanup that waits for its task finishes. A cancellation
/// that comes during the wait is passed on to the task, and the block
/// then fails with it; a failure of one of the fiber's tasks fails it.
pub fn task_end_wait(f: usize) -> *mut u8 {
    let me = current();
    let since = sys::ticks();
    // In a recorded run, two ordered operations: the wait begins, with
    // what cancels the fiber then, and it is over, with what cancels it
    // now. Between the two, cancelling the fiber cancels the task.
    let recorded = crate::record::on();
    let replayed = crate::record::replaying();
    // SAFETY: `f` is null or a fiber that is not freed yet.
    let named = if f == 0 { 0 } else { unsafe { (*(f as *mut Fiber)).number } };
    let want = if recorded { crate::record::turn(crate::record::LOOK, named) } else { 0 };
    lock();
    // SAFETY: `LOCK` is held; the running fiber.
    let before = unsafe { (*me).cancel };
    if recorded {
        crate::record::result(crate::record::LOOK, named, before, want);
    }
    // SAFETY: as in `wait`.
    unsafe {
        let f = f as *mut Fiber;
        let mut parks = false;
        if !f.is_null() {
            if replayed {
                parks = !done(f).load(Ordering::SeqCst);
                if parks {
                    (*me).parked = Park::Join(f);
                }
            } else {
                // Written before `f` can see this fiber wait: it wakes
                // it under `LOCK`, held here until it parks.
                (*me).parked = Park::Join(f);
                parks = waits_for(f, me);
                if !parks {
                    (*me).parked = Park::None;
                }
            }
            // Cancelled before it came here: the task that ran then is
            // cancelled too, as it is when that happens during the wait.
            if parks && before != 0 {
                cancel_locked(f, CANCELLED);
            }
        }
        if replayed {
            // The task's end comes before this fiber's turn, which wakes
            // it: it waits for that turn, not for the task.
            unlock();
            let want = crate::record::turn(crate::record::JOIN, named);
            lock();
            (*me).parked = Park::None;
            crate::record::result(crate::record::JOIN, named, (*me).cancel, want);
        } else if parks {
            park_locked();
            crate::counters::waited(C::TaskWaits, C::TaskTicks, since);
            lock();
        }
        if recorded && !replayed {
            crate::record::result(crate::record::JOIN, named, (*me).cancel, 0);
        }
        let done = f.is_null() || (*f).done;
        let now = (*me).cancel;
        unlock();
        if !f.is_null() && done {
            adopt_left(f);
        }
        if now == TASK_FAILED || (now != 0 && before == 0) {
            return cancelled();
        }
    }
    null_mut()
}

/// `await`: wait until the fiber has finished; the failure of a
/// cancellation, or null.
pub extern "C" fn fiber_wait(f: usize) -> *mut u8 {
    let c = cancelled();
    if !c.is_null() {
        return c;
    }
    if f != 0 {
        wait(f as *mut Fiber, true);
    }
    cancelled()
}

/// Wait until the fiber has finished, then free it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_join(f: *mut Fiber) {
    if f.is_null() {
        return;
    }
    let me = current();
    // SAFETY: the running fiber; only it writes these two.
    if !me.is_null() && unsafe { (*(*me).rest).failing == i64::from((*me).shield) + 1 } {
        // An ordered operation of a recorded run, as in
        // `dovy_rt_task_cancel`.
        let recorded = crate::record::on();
        // SAFETY: `f` is not freed yet.
        let named = unsafe { (*f).number };
        let want = if recorded { crate::record::turn(crate::record::CANCEL, named) } else { 0 };
        lock();
        if recorded {
            crate::record::result(crate::record::CANCEL, named, 0, want);
        }
        cancel_locked(f, CANCELLED);
        unlock();
    }
    wait(f, false);
    // Its worker is switching away from it: a few instructions, unless
    // the system took that thread's processor in between. Spin a little,
    // then give this thread's processor up, and only now and then let
    // this carrier's other fibers run: a fiber yield takes `LOCK`, and
    // with more threads than processors a loop of them (one per join of
    // a short task) was most of the times `LOCK` was taken.
    let mut turns = 0u32;
    // SAFETY: `f` is not freed yet.
    while !unsafe { (*f).exited.load(Ordering::Acquire) } {
        turns += 1;
        if turns < 64 {
            core::hint::spin_loop();
        } else if turns.is_multiple_of(16) {
            dovy_rt_yield();
        } else {
            sys::yield_thread();
        }
    }
    // SAFETY: the fiber has finished, and its worker left its stack;
    // `wait` took over its candidates.
    unsafe {
        short_lock(&LISTED_BUSY);
        let o = (*f).owner;
        if !o.is_null() {
            if (*f).sibling_prev.is_null() {
                (*o).tasks = (*f).sibling_next;
            } else {
                (*(*f).sibling_prev).sibling_next = (*f).sibling_next;
            }
            if !(*f).sibling_next.is_null() {
                (*(*f).sibling_next).sibling_prev = (*f).sibling_prev;
            }
            (*f).owner = null_mut();
            // Tasks are mostly waited for in the order they were started:
            // the one after the next, which another carrier wrote last,
            // is on its way here meanwhile.
            if !(*f).sibling_prev.is_null() {
                soon((*(*f).sibling_prev).sibling_prev);
            }
        }
        unlist_fiber(f);
        LISTED_BUSY.store(false, Ordering::Release);
        if !(*f).stack.is_null() {
            stack_give((*f).stack);
        }
        rest_free(f);
        fiber_free(f);
    }
}

/// The current fiber's context values (chapter 11.9): its innermost
/// frame, retained for the caller, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_context_get() -> *mut u8 {
    let me = current();
    // SAFETY: the running fiber; only it reads or writes its context.
    let c = unsafe { (*me).context };
    // SAFETY: a counted object or null.
    unsafe { crate::dovy_rt_retain(c) };
    c
}

/// Make `frame` (borrowed, or null) the current fiber's context values;
/// the frame it had, which the caller now owns.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_context_swap(frame: *mut u8) -> *mut u8 {
    let me = current();
    // SAFETY: a counted object or null.
    unsafe { crate::dovy_rt_retain(frame) };
    // SAFETY: the running fiber; only it reads or writes its context.
    unsafe { core::mem::replace(&mut (*me).context, frame) }
}

/// The current fiber's scope of `Fiber` components (chapter 24.4),
/// retained for the caller, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_scope_get() -> *mut u8 {
    let me = current();
    // SAFETY: the running fiber; only it reads or writes its scope.
    let s = unsafe { (*(*me).rest).scope };
    // SAFETY: a counted object or null.
    unsafe { crate::dovy_rt_retain(s) };
    s
}

/// Make `scope` (borrowed, or null) the current fiber's scope of `Fiber`
/// components; the one it had, which the caller now owns.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_scope_swap(scope: *mut u8) -> *mut u8 {
    let me = current();
    // SAFETY: a counted object or null.
    unsafe { crate::dovy_rt_retain(scope) };
    // SAFETY: the running fiber; only it reads or writes its scope.
    unsafe { core::mem::replace(&mut (*(*me).rest).scope, scope) }
}

/// At the end of the program: release the main fiber's scope of `Fiber`
/// components, which closes them.
pub fn release_main_scope() {
    let me = current();
    // SAFETY: the main fiber, running.
    let s = unsafe { core::mem::replace(&mut (*(*me).rest).scope, null_mut()) };
    // SAFETY: a counted object or null.
    unsafe { crate::dovy_rt_release(s) };
}

/// Let the other ready fibers of this worker run.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_yield() {
    lock();
    make_ready(current());
    park_locked();
}

/// How much a small read of a socket may give ([`scratch`]).
pub const SMALL: usize = 16 << 10;

/// Room for `SMALL` bytes, until the current fiber waits or ends.
pub fn scratch() -> *mut u8 {
    let w = worker();
    // SAFETY: this thread's worker, whose fields only it uses.
    unsafe {
        if (*w).scratch.is_null() {
            (*w).scratch = sys::alloc(SMALL);
        }
        (*w).scratch
    }
}

/// The longest that [`let_ready_go_first`] may hold back its fiber, by
/// what it expects of the others, in nanoseconds.
const TOGETHER_NANOS: u64 = 1_000_000;

/// The current fiber is about to answer a client: it lets the fibers that
/// are ready go first when they are likely as quick as it was, so that the
/// answers of requests that came together leave together. The client is
/// then woken once for all of them rather than once for each, which costs
/// a server more than all else it does for a small request.
pub fn let_ready_go_first() {
    let w = worker();
    if outside_pool(w) || crate::record::on() {
        return;
    }
    // SAFETY: this thread's worker; the length is read as a hint, the
    // times are its own.
    unsafe {
        let ready = core::ptr::read_volatile(&raw const (*w).ready_len) as u64;
        if ready == 0 || (*w).in_job || crate::epoch::inside() {
            return;
        }
        // Since it began to run, or since the last answer: about what an
        // answer takes.
        let me = (*w).current;
        let now = sys::now();
        let ran = now.saturating_sub((*w).slice_start.max((*w).answered));
        (*w).answered = now;
        if ran * ready > TOGETHER_NANOS || (*(*me).rest).foreign != 0 {
            return;
        }
        ready_again(me);
    }
    park_free();
}

/// Queue the running fiber behind the others, which wakes no carrier.
///
/// # Safety
/// `me` is the running fiber, which parks next.
unsafe fn ready_again(me: *mut Fiber) {
    ready(me, false);
}

/// `sleep`: park the current fiber for `nanos` nanoseconds; the failure
/// of a cancellation, or null.
pub extern "C" fn sleep(nanos: usize) -> *mut u8 {
    let c = cancelled();
    if !c.is_null() {
        return c;
    }
    let nanos = nanos as i64;
    if nanos <= 0 || crate::record::replaying() {
        // A replay does not wait for the time to pass: what the fiber
        // does next takes its turn in the recording's order.
        dovy_rt_yield();
        return cancelled();
    }
    let me = current();
    lock();
    // SAFETY: `LOCK` is held; `me` is running, so it is in no queue.
    unsafe {
        // Cancelled since the look above, when it slept nowhere yet: no
        // one would wake it, so it does not sleep.
        if (*me).cancel != 0 {
            unlock();
            return cancelled();
        }
        let w = (*me).worker;
        (*(*me).rest).wake_at = clock(w).saturating_add(nanos as u64);
        (*(*me).rest).wake_turn = NEXT_TURN;
        NEXT_TURN += 1;
        (*w).sleepers.add(me);
        due_by(w, (*(*me).rest).wake_at);
        (*me).parked = Park::Sleep;
        SLEEPING += 1;
    }
    park_locked();
    cancelled()
}

/// `os.awaitShutdown` and `SignalEvents.next`: park the current fiber
/// until the signal it waits for has come, which [`wake_asked`] tells
/// and `asked` says, until the fiber
/// is cancelled, or until `nanos` nanoseconds have passed. It is a sleep
/// that the request ends early, so a timeout and a cancellation reach it
/// as they reach `sleep`.
pub fn sleep_until_asked(nanos: u64, asked: impl Fn() -> bool) {
    sleep_among(&raw mut ASKED_WAITERS, nanos, asked);
}

/// Sleep for `nanos` nanoseconds at most, among `waiters`, a list that
/// changes with `LOCK` held: [`wake_among`] ends the sleep of all of them.
/// Returns whether it did, or `asked` said so before.
fn sleep_among(waiters: *mut *mut Fiber, nanos: u64, asked: impl Fn() -> bool) -> bool {
    let me = current();
    lock();
    // SAFETY: `LOCK` is held; `me` is running, so it is in no queue.
    unsafe {
        // Read with `LOCK` held: a request that comes after this finds
        // the fiber among the waiters, since `wake_asked` takes `LOCK`.
        if (*me).cancel != 0 || asked() {
            let cancelled = (*me).cancel != 0;
            unlock();
            return !cancelled;
        }
        let w = (*me).worker;
        (*(*me).rest).wake_at = clock(w).saturating_add(nanos);
        (*(*me).rest).wake_turn = NEXT_TURN;
        NEXT_TURN += 1;
        (*w).sleepers.add(me);
        due_by(w, (*(*me).rest).wake_at);
        (*me).parked = Park::Sleep;
        SLEEPING += 1;
        (*(*me).rest).asked_next = *waiters;
        *waiters = me;
    }
    park_locked();
    lock();
    let mut woken = true;
    // SAFETY: `LOCK` is held. Woken by its time or by a cancellation, the
    // fiber is still among the waiters.
    unsafe {
        let mut link = waiters;
        while !(*link).is_null() && *link != me {
            link = &raw mut (*(**link).rest).asked_next;
        }
        if *link == me {
            *link = (*(*me).rest).asked_next;
            woken = false;
        }
        (*(*me).rest).asked_next = null_mut();
    }
    unlock();
    woken
}

/// A signal the program listens for has come: wake the fibers that wait
/// for one ([`sleep_until_asked`]); each looks at what it waits for. From any thread, after what `asked` reads
/// was set.
pub fn wake_asked() {
    lock();
    // SAFETY: `LOCK` is held.
    unsafe { wake_among(&raw mut ASKED_WAITERS) };
    unlock();
}

/// Wake the fibers [`sleep_among`] put in `waiters`, and empty it.
///
/// # Safety
/// `LOCK` is held.
unsafe fn wake_among(waiters: *mut *mut Fiber) {
    // SAFETY: `LOCK` is held; a fiber among the waiters is live, as it
    // takes itself out before it goes on.
    unsafe {
        let mut f = core::mem::replace(&mut *waiters, null_mut());
        while !f.is_null() {
            let next = core::mem::replace(&mut (*(*f).rest).asked_next, null_mut());
            // One that its time or a cancellation woke already is ready.
            if matches!((*f).parked, Park::Sleep) {
                let w = (*f).worker;
                if (*w).sleepers.remove(f) {
                    SLEEPING -= 1;
                }
                (*f).parked = Park::None;
                make_ready(f);
            }
            f = next;
        }
    }
}

// ----------------------------------------------------------- test clocks
//
// A test clock (chapter 19.7) moves on once every fiber it woke waits
// again. Tests run together in one process, so "every fiber of the program
// waits" would be the wrong question. The fibers of each clock are counted
// instead, while they are ready or run: `ready` counts one in, parking
// counts it out, and the last one out wakes whoever waits for the clock.
//
// A fiber of the clock may also hand work to one that is not, such as a
// server started before the clock: the one it wakes is lent to the clock
// until it next waits, and lends it on to those it wakes itself. The waker
// counts the woken in before it is counted out, so the count reaches zero
// only when nothing the clock's fibers set off still runs.

/// The fibers of one test clock.
pub struct ClockGroup {
    /// Those ready or running, and the file operations they wait for,
    /// which end by themselves.
    active: AtomicI64,
    /// Those that wait for something outside the program: a socket, a
    /// pipe, the standard input.
    outside: AtomicI64,
    /// Those that wait for a lock. Who holds it may be no fiber of the
    /// clock, and lets it go in a moment: such a wait is not rest.
    locks: AtomicI64,
    /// How many times one was made ready.
    arrivals: AtomicU64,
    /// Who waits for `active` to reach zero; changes with `LOCK` held.
    waiters: AtomicPtr<Fiber>,
    /// The clock its maker belongs to: the test's, for a clock made in a
    /// test. Only its fibers, and those of no clock, are lent, so two
    /// tests that meet at a lock never wait for each other.
    parent: *mut ClockGroup,
}

/// Whether there is a test clock: a program without one pays for this
/// load alone.
static GROUPS: AtomicBool = AtomicBool::new(false);

/// How long a move of the clock waits for fibers that go on running, such
/// as one that loops until the test does something after the move.
const SETTLE_NANOS: u64 = 10_000_000_000;
/// While fibers wait for something outside, the clock's are looked at
/// this often, and must stay still for some looks.
const SETTLE_LOOK: u64 = 250_000;
/// The looks while one waits for a lock: a carrier of a busy machine may be
/// stopped for some milliseconds with the lock held. No more than that, as
/// the one that holds it may itself wait for the clock.
const SETTLE_LOCK_LOOKS: usize = 80;

/// `f` is about to be made ready.
#[inline]
fn group_ready(f: *mut Fiber) {
    if GROUPS.load(Ordering::Relaxed) {
        // SAFETY: `f` is a live fiber in no queue, which only the caller
        // reaches.
        unsafe { group_enter(f) };
    }
}

/// # Safety
/// As for [`group_ready`].
#[cold]
unsafe fn group_enter(f: *mut Fiber) {
    let w = worker();
    // SAFETY: guaranteed by the caller; this thread's worker and its
    // fiber. A group is never freed.
    unsafe {
        let me = if w.is_null() { null_mut() } else { (*w).current };
        let own = (*f).group;
        let lent = if me == f {
            // It lets others run: as before.
            (*f).lent
        } else if me.is_null() || (*me).waits {
            null_mut()
        } else {
            let from = if (*me).lent.is_null() { (*me).group } else { (*me).lent };
            if !from.is_null() && from != own && (own.is_null() || own == (*from).parent) { from } else { null_mut() }
        };
        (*f).lent_next = lent;
        for g in [own, lent] {
            if !g.is_null() {
                (*g).active.fetch_add(1, Ordering::SeqCst);
                if !(*f).settles {
                    (*g).arrivals.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
    }
}

/// The running fiber `me` is about to wait, or has ended. `locked` says
/// the caller holds `LOCK`.
#[inline]
fn group_park(me: *mut Fiber, locked: bool) {
    if GROUPS.load(Ordering::Relaxed) {
        // SAFETY: the running fiber.
        unsafe {
            // One that moves to another carrier goes on there.
            if (*me).waits || !(*(*me).rest).moving.is_null() {
                return;
            }
            (*me).waits = true;
            let lent = core::mem::replace(&mut (*me).lent, null_mut());
            group_leave((*me).group, locked);
            group_leave(lent, locked);
        }
    }
}

/// One fiber less runs for `g`, or null: the last one wakes who waits for
/// that.
///
/// # Safety
/// The caller counted in `g`; `locked` says it holds `LOCK`.
unsafe fn group_leave(g: *mut ClockGroup, locked: bool) {
    // SAFETY: guaranteed by the caller; a group is never freed.
    unsafe {
        // Who waits joined `waiters` before it was counted out itself, so
        // the one that reaches zero sees it.
        if g.is_null()
            || (*g).active.fetch_sub(1, Ordering::SeqCst) != 1
            || (*g).waiters.load(Ordering::SeqCst).is_null()
        {
            return;
        }
        if !locked {
            lock();
        }
        wake_among((*g).waiters.as_ptr());
        if !locked {
            unlock();
        }
    }
}

/// The groups the running fiber counts for, kept while it waits for the
/// system: as running, for an operation that ends by itself, or as waiting
/// for something outside.
struct Held {
    groups: [*mut ClockGroup; 2],
    outside: bool,
}

fn hold_groups(outside: bool) -> Option<Held> {
    if !GROUPS.load(Ordering::Relaxed) {
        return None;
    }
    let me = current();
    // SAFETY: the running fiber; a group is never freed.
    unsafe {
        let groups = [(*me).group, (*me).lent];
        for g in groups {
            if !g.is_null() {
                let count = if outside { &(*g).outside } else { &(*g).active };
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
        Some(Held { groups, outside })
    }
}

impl Held {
    /// The fiber runs again. It goes on for the clock it was lent to.
    fn release(self) {
        let me = current();
        let [own, lent] = self.groups;
        // SAFETY: as in `hold_groups`.
        unsafe {
            if self.outside {
                for g in [own, lent] {
                    if !g.is_null() {
                        (*g).outside.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                return;
            }
            group_leave(own, false);
            if (*me).lent.is_null() {
                (*me).lent = lent;
            } else {
                group_leave(lent, false);
            }
        }
    }
}

/// The prelude's `__clockGroup(op, group)`:
///
/// - 0: a new group. It lives as long as the program, which makes one per
///   test and test clock.
/// - 1: the running fiber, and those it starts from now on, belong to
///   `group`, or to none when it is 0; the group it belonged to.
/// - 2 and 3: wait until every fiber of `group` waits. The running fiber
///   belongs to it. When some wait for something outside, which may come
///   at any time, they must also stay still for a while in real time:
///   longer with 2, before the clock first moves, than with 3.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_clock_group(op: i64, group: i64) -> i64 {
    let me = current();
    let g = group as usize as *mut ClockGroup;
    // SAFETY: the running fiber; `group` came from op 0 and is never
    // freed.
    unsafe {
        match op {
            0 => {
                GROUPS.store(true, Ordering::SeqCst);
                let made = crate::raw_alloc(core::mem::size_of::<ClockGroup>()).cast::<ClockGroup>();
                made.write(ClockGroup {
                    active: AtomicI64::new(0),
                    outside: AtomicI64::new(0),
                    locks: AtomicI64::new(0),
                    arrivals: AtomicU64::new(0),
                    waiters: AtomicPtr::new(null_mut()),
                    parent: (*me).group,
                });
                made as usize as i64
            }
            1 => {
                if !g.is_null() {
                    (*g).active.fetch_add(1, Ordering::SeqCst);
                }
                let before = core::mem::replace(&mut (*me).group, g);
                group_leave(before, false);
                before as usize as i64
            }
            // Replaying: what the others did before the recorded wait was
            // over comes before this in the order.
            _ if crate::record::replaying() => {
                crate::record::turn(crate::record::SETTLE, 0);
                0
            }
            _ => {
                (*me).settles = true;
                settle(g, if op == 2 { 20 } else { 4 });
                (*me).settles = false;
                if crate::record::on() {
                    crate::record::result(crate::record::SETTLE, 0, 0, 0);
                }
                0
            }
        }
    }
}

/// Wait until every fiber of `g`, the running one among them, waits.
///
/// # Safety
/// `g` is a group, and the running fiber belongs to it.
unsafe fn settle(g: *mut ClockGroup, looks: usize) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        // This fiber's own wait counts it out, so the count reaches zero
        // even when nothing else runs. It ends early for a cancellation,
        // which the caller finds.
        while sleep_among((*g).waiters.as_ptr(), SETTLE_NANOS, || false) {
            let seen = (*g).arrivals.load(Ordering::SeqCst);
            // Read before `active`: one that got its lock counts as running
            // before it stops counting here.
            let locks = (*g).locks.load(Ordering::SeqCst) != 0;
            let outside = (*g).outside.load(Ordering::SeqCst) != 0;
            // Another runs again already: what it waited for came.
            if (*g).active.load(Ordering::SeqCst) > 1 {
                continue;
            }
            if !locks && !outside && core::ptr::read_volatile(&raw const EXTERNAL) == 0 {
                return;
            }
            let looks = if locks { looks.max(SETTLE_LOCK_LOOKS) } else { looks };
            let mut nobody = null_mut();
            let mut still = 0;
            while still < looks && (*g).arrivals.load(Ordering::SeqCst) == seen {
                sleep_among(&raw mut nobody, SETTLE_LOOK, || false);
                if (*current()).cancel != 0 {
                    return;
                }
                still += 1;
            }
            if (*g).arrivals.load(Ordering::SeqCst) == seen && (*g).active.load(Ordering::SeqCst) <= 1 {
                return;
            }
        }
    }
}

/// `checkCancelled()`: the failure of a cancellation, or null.
pub extern "C" fn check_cancelled(_: usize) -> *mut u8 {
    cancelled()
}

/// The time on a clock that only goes forward, in nanoseconds.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_now() -> i64 {
    let w = worker();
    // SAFETY: this thread's worker, or null; a simulation's clock moves
    // only on its own thread.
    let simulated = unsafe { (!w.is_null() && !(*w).sim.is_null()).then(|| (*(*w).sim).now as i64) };
    let now = simulated.unwrap_or_else(|| sys::now() as i64);
    if crate::record::on() {
        return crate::record::clock(crate::record::MONOTONIC, now);
    }
    now
}

/// Nanoseconds of processor time the process has used, on every thread.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_cpu_now() -> i64 {
    let now = sys::cpu_time() as i64;
    if crate::record::on() {
        return crate::record::clock(crate::record::CPU, now);
    }
    now
}

/// Nanoseconds since 1970-01-01 UTC on the system's clock (chapter 17.6).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_wall_now() -> i64 {
    let w = worker();
    // SAFETY: as in `dovy_rt_now`.
    let simulated = unsafe {
        (!w.is_null() && !(*w).sim.is_null()).then(|| {
            let sim = (*w).sim;
            (*sim).wall_base.saturating_add((*sim).now as i64)
        })
    };
    let now = simulated.unwrap_or_else(sys::wall_now);
    if crate::record::on() {
        return crate::record::clock(crate::record::WALL, now);
    }
    now
}

/// Arm a timeout of `nanos` for the current fiber; its number.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_timeout_arm(nanos: i64) -> i64 {
    // In a recorded run, an ordered operation: the timeouts' numbers
    // follow the order they are armed in, and say which is the outer one.
    let recorded = crate::record::on();
    let replayed = crate::record::replaying();
    let want = if recorded { crate::record::turn(crate::record::ARM, 0) } else { 0 };
    let me = current();
    let t = crate::raw_alloc(core::mem::size_of::<Timer>()).cast::<Timer>();
    lock();
    // SAFETY: `LOCK` is held; `t` is fresh memory for a timer.
    let id = unsafe {
        let id = NEXT_TIMER;
        // `shield` reads it without `LOCK`.
        AtomicU64::from_ptr(&raw mut NEXT_TIMER).store(id + 1, Ordering::Relaxed);
        let w = (*me).worker;
        let at = clock(w).saturating_add(nanos.max(0) as u64);
        t.write(Timer {
            fiber: me,
            at,
            id,
            slot: 0,
            turn: NEXT_TURN,
            worker: w,
            next: (*(*me).rest).timers,
            replayed_next: null_mut(),
        });
        NEXT_TURN += 1;
        (*(*me).rest).timers = t;
        if replayed {
            // It fires when the recording says so, not when its time
            // comes: no worker holds it.
            (*t).replayed_next = REPLAYED_TIMERS;
            REPLAYED_TIMERS = t;
        } else {
            (*w).timers.add(t);
            due_by(w, at);
            TIMERS += 1;
        }
        if recorded {
            crate::record::result(crate::record::ARM, 0, id, want);
        }
        id
    };
    unlock();
    id as i64
}

/// Disarm the timeout `id` of the current fiber, and forget the
/// cancellation it caused, if it fired.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_timeout_disarm(id: i64) {
    let me = current();
    // In a recorded run, an ordered operation: it has its place before
    // or after the timeout firing.
    let recorded = crate::record::on();
    let replayed = crate::record::replaying();
    let want = if recorded { crate::record::turn(crate::record::DISARM, 0) } else { 0 };
    lock();
    // SAFETY: `LOCK` is held; the workers live for the program. The timer
    // stays on the worker that armed it, which is not this fiber's own
    // once another carrier stole it: the timer says which.
    unsafe {
        let mut t = (*(*me).rest).timers;
        while !t.is_null() && (*t).id != id as u64 {
            t = (*t).next;
        }
        if replayed {
            // Among the timeouts of the replay, which no worker holds.
            t = replayed_timer(id as u64);
            if !t.is_null() {
                forget_timer(t);
                crate::raw_free(t.cast());
            }
            t = null_mut();
        } else if t.is_null() {
            // Armed by another fiber: searched for.
            for w in every_worker() {
                if let Some(found) = (*w).timers.find(|t| t.id == id as u64) {
                    t = found;
                    break;
                }
            }
        }
        if !t.is_null() {
            forget_timer(t);
            (*(*t).worker).timers.remove(t);
            TIMERS -= 1;
            crate::raw_free(t.cast());
        }
        if (*me).cancel == id as u64 {
            (*me).cancel = core::mem::replace(&mut (*me).queued_cancel, 0);
        } else if (*me).queued_cancel == id as u64 {
            (*me).queued_cancel = 0;
        }
        if recorded {
            crate::record::result(crate::record::DISARM, 0, (*me).cancel, want);
        }
    }
    unlock();
}

/// Fire the timeout `id` now, whichever fiber armed it and on whichever
/// worker; nothing if it was disarmed (a test clock reaching a limit).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_timeout_fire(id: i64) {
    if crate::record::replaying() {
        // It fires where the recording says, as the others do.
        return;
    }
    lock();
    // SAFETY: `LOCK` is held; the workers live for the program.
    unsafe {
        for w in every_worker() {
            if let Some(t) = (*w).timers.find(|t| t.id == id as u64) {
                (*w).timers.remove(t);
                TIMERS -= 1;
                forget_timer(t);
                if crate::record::on() {
                    crate::record::result(crate::record::FIRE, (*(*t).fiber).number, (*t).id, 0);
                }
                cancel_locked((*t).fiber, (*t).id);
                crate::raw_free(t.cast());
                break;
            }
        }
    }
    unlock();
}

/// Cancel a task's fiber, if the task was started: a scope failing ends
/// the tasks it started (chapter 11.3).
///
/// # Safety
/// `task` must be null or a task block, whose fiber is at `fiber_at`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_task_cancel(task: *mut u8, fiber_at: usize) {
    if task.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller.
    let f = unsafe { *task.add(fiber_at).cast::<*mut Fiber>() };
    if f.is_null() {
        return;
    }
    let recorded = crate::record::on();
    // SAFETY: the task's fiber is freed after the task.
    let named = unsafe { (*f).number };
    let want = if recorded { crate::record::turn(crate::record::CANCEL, named) } else { 0 };
    lock();
    if recorded {
        crate::record::result(crate::record::CANCEL, named, 0, want);
    }
    cancel_locked(f, CANCELLED);
    unlock();
}

/// A task's function failed with `failure` (borrowed), on the task's
/// fiber. The first real failure among the tasks one call started in one
/// catch region cancels the others and fails the owner at its next
/// cancellation point; a later one is attached to it (chapter 11.3).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_task_failed(failure: *mut u8) {
    if crate::unwind::cancel_reason(failure) != 0 {
        // A cancellation is no news to the owner, which caused it.
        return;
    }
    let me = current();
    let recorded = crate::record::on();
    let want = if recorded { crate::record::turn(crate::record::FAILED, 0) } else { 0 };
    lock();
    if recorded {
        crate::record::result(crate::record::FAILED, 0, 0, want);
    }
    // SAFETY: `LOCK` is held; the owner outlives its tasks, which it joins.
    unsafe {
        let o = (*me).owner;
        if o.is_null() {
            unlock();
            return;
        }
        let inside = usize::from((*me).in_cleanup);
        let first = (*(*o).rest).task_failure[inside];
        if !first.is_null() {
            if first != failure {
                crate::unwind::attach(first, failure);
            }
        } else {
            crate::dovy_rt_retain(failure);
            crate::unwind::mark_owned(failure);
            (*(*o).rest).task_failure[inside] = failure;
            (*(*o).rest).task_failure_region[inside] = (*me).owner_region;
            short_lock(&LISTED_BUSY);
            let mut t = (*o).tasks;
            while !t.is_null() {
                if t != me && (*t).in_cleanup == (*me).in_cleanup && (*t).owner_region >= (*me).owner_region {
                    cancel_locked(t, SIBLING_FAILED);
                }
                t = (*t).sibling_next;
            }
            LISTED_BUSY.store(false, Ordering::Release);
            cancel_from(o, TASK_FAILED, !(*me).in_cleanup);
        }
    }
    unlock();
}

/// The failure an owner sees when it awaits a task whose failure is
/// `failure` (owned by the caller): the first failure of its tasks when
/// a sibling's failure cancelled this one, else `failure` itself.
pub fn seen_by_owner(failure: *mut u8) -> *mut u8 {
    if failure.is_null() {
        return failure;
    }
    let me = current();
    let first = if crate::record::on() {
        // In a recorded run, one ordered operation, under `LOCK`: a task
        // that fails writes `task_failure` under it.
        let want = crate::record::turn(crate::record::SEEN, 0);
        lock();
        // SAFETY: `LOCK` is held; the running fiber.
        let first = unsafe {
            let first = first_failure(me);
            let takes =
                !first.is_null() && (failure == first || crate::unwind::cancel_reason(failure) == SIBLING_FAILED);
            if takes && (*me).cancel == TASK_FAILED {
                (*me).cancel = 0;
            }
            crate::record::result(crate::record::SEEN, 0, u64::from(!first.is_null()), want);
            first
        };
        unlock();
        first
    } else {
        // SAFETY: the running fiber; only it clears `task_failure`.
        let first = unsafe { first_failure(me) };
        if !first.is_null() && (failure == first || crate::unwind::cancel_reason(failure) == SIBLING_FAILED) {
            // The owner gets the first failure now: it is raised once.
            lock();
            // SAFETY: `LOCK` is held; the running fiber.
            unsafe {
                if (*me).cancel == TASK_FAILED {
                    (*me).cancel = 0;
                }
            }
            unlock();
        }
        first
    };
    if crate::unwind::cancel_reason(failure) != SIBLING_FAILED || first.is_null() {
        return failure;
    }
    // SAFETY: counted failures.
    unsafe {
        crate::dovy_rt_retain(first);
        crate::dovy_rt_release(failure);
    }
    first
}

/// The first failure of the tasks of `me`, the running fiber: of those of
/// the `close()` it is in, if one failed.
///
/// # Safety
/// `me` is the running fiber.
unsafe fn first_failure(me: *mut Fiber) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let [outside, inside] = (*(*me).rest).task_failure;
        if inside.is_null() { outside } else { inside }
    }
}

/// The running fiber's function returned: the first failure of its
/// tasks, which it kept for their later failures to attach to, goes.
pub fn drop_task_failure() {
    let me = current();
    if me.is_null() {
        return;
    }
    // SAFETY: the running fiber. Only it starts its tasks, and only a
    // task of its own writes its `task_failure`: with no task left there
    // is no writer, and no need of `LOCK`, which every fiber took here as
    // it ended.
    unsafe {
        if core::ptr::read_volatile(&raw const (*me).tasks).is_null() && (*(*me).rest).task_failure == [null_mut(); 2] {
            return;
        }
    }
    let recorded = crate::record::on();
    let want = if recorded { crate::record::turn(crate::record::DROP, 0) } else { 0 };
    lock();
    // SAFETY: `LOCK` is held; the running fiber.
    let [f, inside] = unsafe { core::mem::replace(&mut (*(*me).rest).task_failure, [null_mut(); 2]) };
    if recorded {
        crate::record::result(crate::record::DROP, 0, u64::from(!f.is_null()), want);
    }
    unlock();
    // SAFETY: counted failures or null.
    unsafe {
        crate::dovy_rt_release(f);
        crate::dovy_rt_release(inside);
    }
}

/// A handler lets go of a value that may hold tasks: with -1, those that
/// end with it are cancelled before they are waited for, as the block that
/// held them fails (chapter 11.3); the result, given back, ends that.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_tasks_failing(v: i64) -> i64 {
    let me = current();
    if me.is_null() {
        return 0;
    }
    // SAFETY: the running fiber; only it reads or writes these fields.
    unsafe {
        let v = if v < 0 { i64::from((*me).shield) + 1 } else { v };
        core::mem::replace(&mut (*(*me).rest).failing, v)
    }
}

/// Around the `close()` of a `use` binding of a failing block: 1 before,
/// -1 after ([`shield`]).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_shield(by: i64) {
    shield(by as i32);
}

/// `runCaught` starts: a new catch region; the one it was in.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_catch_enter() -> i64 {
    let me = current();
    // SAFETY: the running fiber; only it reads or writes these fields.
    unsafe {
        let outer = (*(*me).rest).region;
        (*(*me).rest).regions += 1;
        (*(*me).rest).region = (*(*me).rest).regions;
        outer as i64
    }
}

/// `runCaught` ends, back in region `outer`: the failure of a task
/// started inside it is handled, so the fiber stops failing with it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_catch_leave(outer: i64) {
    let me = current();
    let recorded = crate::record::on();
    // SAFETY: the running fiber. Only it starts its tasks, and only a task
    // of its own writes its `task_failure`: with none left there is no
    // writer, and what the last one wrote before it went is seen.
    unsafe {
        if !recorded && core::ptr::read_volatile(&raw const (*me).tasks).is_null() {
            core::sync::atomic::fence(Ordering::Acquire);
            if (*(*me).rest).task_failure == [null_mut(); 2] {
                (*(*me).rest).region = outer as u64;
                return;
            }
        }
    }
    let want = if recorded { crate::record::turn(crate::record::LEAVE, 0) } else { 0 };
    lock();
    // SAFETY: `LOCK` is held; the running fiber.
    let gone = unsafe {
        let inner = (*(*me).rest).region;
        (*(*me).rest).region = outer as u64;
        let at = usize::from((*me).shield > 0);
        let f = (*(*me).rest).task_failure[at];
        if !f.is_null() && (*(*me).rest).task_failure_region[at] >= inner {
            (*(*me).rest).task_failure[at] = null_mut();
            if (*me).cancel == TASK_FAILED {
                (*me).cancel = 0;
            }
            f
        } else {
            null_mut()
        }
    };
    if recorded {
        crate::record::result(crate::record::LEAVE, 0, u64::from(!gone.is_null()), want);
    }
    unlock();
    // SAFETY: a counted failure or null.
    unsafe { crate::dovy_rt_release(gone) };
}

// ----------------------------------------------------------------- locks

/// The lock of a `shared class` instance, the first bytes of its fields
/// (chapter 11.6): re-entrant, and a fiber that waits for it parks.
///
/// A free lock is taken with one compare-and-swap, and a lock nobody waits
/// for is given back with one swap: neither takes a lock of the
/// scheduler. The queues change only under the lock [`mlock`] picks for
/// the object. A fiber that queues looks at `owner` again
/// after queueing, and one that frees the lock looks at the queues after
/// freeing it (both with sequentially consistent order), so a free lock
/// and a queued fiber are never both missed.
#[repr(C)]
struct Monitor {
    owner: *mut Fiber,
    /// Times the owner took it; only the owner reads or writes it.
    depth: usize,
    /// Fibers waiting for the lock, in order.
    queue: *mut Fiber,
    /// Fibers in `waitUntil`, which check their condition again once a
    /// method of the object returns: the first of each ring of fibers
    /// waiting on the same condition (see [`wait_add`]).
    waiting: *mut Fiber,
}

/// # Safety
/// `obj` must be a live instance of a `shared class` with `var` fields.
unsafe fn monitor(obj: *mut u8) -> *mut Monitor {
    // SAFETY: the lock follows the 16-byte header.
    unsafe { obj.add(16).cast() }
}

/// # Safety
/// `m` must be a live lock.
unsafe fn owner(m: *mut Monitor) -> &'static AtomicPtr<Fiber> {
    // SAFETY: guaranteed by the caller; `owner` is only accessed atomically.
    unsafe { AtomicPtr::from_ptr(&raw mut (*m).owner) }
}

/// Take `m` if it is free.
///
/// # Safety
/// `m` must be a live lock.
unsafe fn try_take(m: *mut Monitor, me: *mut Fiber) -> bool {
    // SAFETY: guaranteed by the caller.
    unsafe { owner(m).compare_exchange(null_mut(), me, Ordering::SeqCst, Ordering::Relaxed).is_ok() }
}

/// Whether a fiber waits for `m`, or in `waitUntil` on it.
///
/// # Safety
/// `m` must be a live lock.
unsafe fn contended(m: *mut Monitor) -> bool {
    // SAFETY: guaranteed by the caller; a racy read, made exact by the
    // order described on [`Monitor`].
    unsafe {
        !AtomicPtr::from_ptr(&raw mut (*m).queue).load(Ordering::SeqCst).is_null()
            || !AtomicPtr::from_ptr(&raw mut (*m).waiting).load(Ordering::SeqCst).is_null()
    }
}

/// Append `f` to the list starting at `*head`.
///
/// # Safety
/// `f` must be a live fiber in no list; the lock that guards the list held.
unsafe fn append(head: *mut *mut Fiber, f: *mut Fiber) {
    // SAFETY: guaranteed by the caller; the list holds live fibers.
    unsafe {
        (*f).next = null_mut();
        let mut link = head;
        while !(*link).is_null() {
            link = &raw mut (**link).next;
        }
        AtomicPtr::from_ptr(link).store(f, Ordering::SeqCst);
    }
}

/// Put `f` last of the fibers waiting for the lock `m`; the fiber that
/// was last before, or null. The first fiber of the queue keeps the last
/// one (`queue_last`), so this takes the same time however many wait: a
/// lock that a hundred thousand fibers wait for was walked to its end by
/// each of them, under `LOCK`.
///
/// # Safety
/// `f` must be a live fiber in no list and `m` a live lock, the lock of
/// whose queues is held.
unsafe fn queue_push(m: *mut Monitor, f: *mut Fiber) -> *mut Fiber {
    // SAFETY: guaranteed by the caller; the queue holds live fibers.
    unsafe {
        (*f).next = null_mut();
        let first = (*m).queue;
        if first.is_null() {
            (*(*f).rest).queue_last = f;
            AtomicPtr::from_ptr(&raw mut (*m).queue).store(f, Ordering::SeqCst);
            return null_mut();
        }
        let last = (*(*first).rest).queue_last;
        AtomicPtr::from_ptr(&raw mut (*last).next).store(f, Ordering::SeqCst);
        (*(*first).rest).queue_last = f;
        last
    }
}

/// Take back the fiber `f` that [`queue_push`] just put last of the queue
/// of `m`, `before` being what it returned.
///
/// # Safety
/// The lock of the queues of `m` held since that `queue_push`.
unsafe fn queue_unpush(m: *mut Monitor, f: *mut Fiber, before: *mut Fiber) {
    // SAFETY: guaranteed by the caller; nothing changed the queue since.
    unsafe {
        if before.is_null() {
            AtomicPtr::from_ptr(&raw mut (*m).queue).store(null_mut(), Ordering::SeqCst);
        } else {
            AtomicPtr::from_ptr(&raw mut (*before).next).store(null_mut(), Ordering::SeqCst);
            (*(*(*m).queue).rest).queue_last = before;
        }
        (*(*f).rest).queue_last = null_mut();
    }
}

/// Add `f` to the fibers waiting on a condition of `m`.
///
/// Fibers whose condition reads only the object wait with the same `key`
/// (not 0) at the same `waitUntil`: what one of them finds, the others
/// would find. They make a ring, of which only the first is in the list
/// `m.waiting`, so a channel with a hundred thousand receivers waiting has
/// a list of one. A fiber with key 0 has a condition of its own, and is a
/// ring of one. `front` puts `f` first of its ring: a fiber that was woken
/// and found the condition false waits where it was.
///
/// # Safety
/// The lock of the queues of `m` held ([`mlock`]); `m` is a live lock and
/// `f` a live fiber in no list.
unsafe fn wait_add(m: *mut Monitor, f: *mut Fiber, key: u64, front: bool) {
    // SAFETY: guaranteed by the caller; the lists hold live fibers.
    unsafe {
        (*(*f).rest).same_key = key;
        (*f).next = null_mut();
        (*f).parked = Park::Condition(m);
        (*f).cond.store(m, Ordering::SeqCst);
        let mut link = &raw mut (*m).waiting;
        while !(*link).is_null() {
            let first = *link;
            if key != 0 && (*(*first).rest).same_key == key {
                let last = (*(*first).rest).same_prev;
                (*(*f).rest).same_next = first;
                (*(*f).rest).same_prev = last;
                (*(*last).rest).same_next = f;
                (*(*first).rest).same_prev = f;
                if front {
                    (*(*f).rest).ring_out = core::mem::replace(&mut (*(*first).rest).ring_out, 0);
                    (*(*f).rest).ring_tight = core::mem::replace(&mut (*(*first).rest).ring_tight, false);
                    (*f).next = (*first).next;
                    (*first).next = null_mut();
                    AtomicPtr::from_ptr(link).store(f, Ordering::SeqCst);
                }
                return;
            }
            link = &raw mut (*first).next;
        }
        (*(*f).rest).same_next = f;
        (*(*f).rest).same_prev = f;
        (*(*f).rest).ring_out = 0;
        (*(*f).rest).ring_tight = false;
        AtomicPtr::from_ptr(link).store(f, Ordering::SeqCst);
    }
}

/// Take `f` out of the fibers waiting on a condition of `m`; the next of
/// its ring takes its place in the list if it was the first.
///
/// # Safety
/// The lock of the queues of `m` held; `f` waits on a condition of the
/// live lock `m`.
unsafe fn wait_remove(m: *mut Monitor, f: *mut Fiber) {
    // SAFETY: guaranteed by the caller; the lists hold live fibers.
    unsafe {
        let (next, prev) = ((*(*f).rest).same_next, (*(*f).rest).same_prev);
        (*(*prev).rest).same_next = next;
        (*(*next).rest).same_prev = prev;
        (*(*f).rest).same_next = null_mut();
        (*(*f).rest).same_prev = null_mut();
        let mut link = &raw mut (*m).waiting;
        while !(*link).is_null() && *link != f {
            link = &raw mut (**link).next;
        }
        if *link == f {
            let after = (*f).next;
            if next == f {
                AtomicPtr::from_ptr(link).store(after, Ordering::SeqCst);
            } else {
                (*(*next).rest).ring_out = (*(*f).rest).ring_out;
                (*(*next).rest).ring_tight = (*(*f).rest).ring_tight;
                (*next).next = after;
                AtomicPtr::from_ptr(link).store(next, Ordering::SeqCst);
            }
        }
        (*f).next = null_mut();
    }
}

/// Move the fibers waiting on a condition of `m` to the queue of its
/// lock, in order, to check their conditions again: one fiber for each
/// condition, the first of each ring, whose next fiber becomes the first.
/// The fiber that finds its condition true changes the object in its
/// method, whose return (or next wait) wakes the next of its ring; the
/// one that finds it false waits again at the front, and the others of
/// its ring were spared the same finding.
///
/// # Safety
/// The lock of the queues of `m` held; `m` is a live lock.
unsafe fn requeue_waiting(m: *mut Monitor, limit: bool) {
    // SAFETY: guaranteed by the caller; the lists hold live fibers.
    unsafe {
        let mut f = (*m).waiting;
        if f.is_null() {
            return;
        }
        // The fibers that stay, the first of each ring left.
        let mut stay: *mut Fiber = null_mut();
        let mut stay_last = &raw mut stay;
        while !f.is_null() {
            let after = (*f).next;
            let (next, prev) = ((*(*f).rest).same_next, (*(*f).rest).same_prev);
            let out = (*(*f).rest).ring_out;
            if limit && next != f && out >= (if (*(*f).rest).ring_tight { 1 } else { ring_wakes() }) {
                // Enough fibers of this ring are on their way to check
                // the condition: what they find, this one would find.
                (*f).next = null_mut();
                *stay_last = f;
                stay_last = &raw mut (*f).next;
                f = after;
                continue;
            }
            if next != f {
                (*(*prev).rest).same_next = next;
                (*(*next).rest).same_prev = prev;
                (*next).next = null_mut();
                (*(*next).rest).ring_out = if limit { out + 1 } else { out };
                (*(*next).rest).ring_tight = (*(*f).rest).ring_tight;
                *stay_last = next;
                stay_last = &raw mut (*next).next;
                if limit {
                    (*(*f).rest).woke_m = m;
                    (*(*f).rest).woke_key = (*(*f).rest).same_key;
                }
            }
            (*(*f).rest).ring_out = 0;
            (*(*f).rest).ring_tight = false;
            (*(*f).rest).same_next = null_mut();
            (*(*f).rest).same_prev = null_mut();
            (*f).parked = Park::None;
            (*f).cond.store(null_mut(), Ordering::SeqCst);
            queue_push(m, f);
            f = after;
        }
        AtomicPtr::from_ptr(&raw mut (*m).waiting).store(stay, Ordering::SeqCst);
    }
}

/// How many fibers of one ring may be on their way to check its
/// condition at once: as many as there are carriers to run them. More
/// would queue behind them and find what they found; fewer leaves
/// carriers without work when each fiber woken has a long job to do.
fn ring_wakes() -> u32 {
    // SAFETY: a racy read of the carriers' count, as a hint.
    (unsafe { core::ptr::read_volatile(&raw const STARTED) } as u32).max(1)
}

/// The fiber `me`, woken from a ring of `m`, has checked the condition
/// (it waits again or its method returns): the ring may wake another.
///
/// # Safety
/// The lock of the queues of `m` held; `me` is the running fiber.
unsafe fn ring_checked(m: *mut Monitor, me: *mut Fiber, found: bool) {
    // SAFETY: guaranteed by the caller; the list holds live fibers.
    unsafe {
        if (*(*me).rest).woke_m != m {
            return;
        }
        (*(*me).rest).woke_m = null_mut();
        let mut f = (*m).waiting;
        while !f.is_null() {
            if (*(*f).rest).same_key == (*(*me).rest).woke_key {
                (*(*f).rest).ring_out = (*(*f).rest).ring_out.saturating_sub(1);
                (*(*f).rest).ring_tight = !found;
                return;
            }
            f = (*f).next;
        }
    }
}

/// Take the first fiber waiting for `m` out of its queue, to be made
/// ready ([`ready_here`]) once the lock of the queues is let go; null if
/// none waits. The fiber takes `m` when it runs if it is free then.
///
/// The lock is not handed to that fiber at once: until its carrier runs it,
/// any fiber may take the lock. A hand-over makes every call of a busy
/// object a switch to another thread, with every caller queued behind a
/// fiber that has not started running (a lock convoy). It is handed to a
/// fiber that lost it [`LOST_TURNS`] times, which others that call the
/// object in a loop would keep from it.
///
/// # Safety
/// `m` must be a live lock; the lock of its queues is held.
unsafe fn take_next(m: *mut Monitor) -> *mut Fiber {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let f = (*m).queue;
        if !f.is_null() {
            let next = (*f).next;
            if !next.is_null() {
                (*(*next).rest).queue_last = (*(*f).rest).queue_last;
            }
            AtomicPtr::from_ptr(&raw mut (*m).queue).store(next, Ordering::SeqCst);
            (*f).next = null_mut();
            (*(*f).rest).queue_last = null_mut();
        }
        f
    }
}

/// How many times a fiber is woken for a lock and finds it taken again
/// before the lock is handed to it.
const LOST_TURNS: u32 = 4;

/// The owner a lock let go of gets, `next` being the fiber taken out of its
/// queue: that fiber when it lost its turn too often, or else none.
///
/// # Safety
/// `next` is null or was just returned by [`take_next`].
unsafe fn heir(next: *mut Fiber) -> *mut Fiber {
    // SAFETY: guaranteed by the caller: it is parked, and not ready yet.
    if !next.is_null() && unsafe { (*(*next).rest).lost } >= LOST_TURNS { next } else { null_mut() }
}

/// Take `m` for the fiber `me`, woken for it: it was handed over, or is
/// free, now or in a moment. Counts the turn as lost otherwise.
///
/// # Safety
/// As for [`acquire`].
unsafe fn take_turn(m: *mut Monitor, me: *mut Fiber) -> bool {
    // SAFETY: guaranteed by the caller; only `me` makes itself wait.
    unsafe {
        if owner(m).load(Ordering::Acquire) == me || try_take(m, me) || spin_take(m, me) {
            return true;
        }
        (*(*me).rest).lost = (*(*me).rest).lost.saturating_add(1);
        false
    }
}

/// The running fiber `me` lets go of `m`, for which others wait: hand it to
/// the first of them when it lost its turn too often; whether it did.
///
/// # Safety
/// `me` holds `m`, once.
#[cold]
#[inline(never)]
unsafe fn give_turn(m: *mut Monitor, me: *mut Fiber) -> bool {
    let locked = outside_pool(worker());
    if locked {
        lock();
    }
    let at = mlock(m);
    // SAFETY: guaranteed by the caller; the queue changes under `mlock`,
    // and the fibers in it are parked.
    let since = unsafe {
        let first = (*m).queue;
        if heir(first).is_null() {
            None
        } else {
            ring_checked(m, me, true);
            requeue_waiting(m, !locked);
            let next = take_next(m);
            owner(m).store(next, Ordering::SeqCst);
            Some((next, kept_waiting(next)))
        }
    };
    munlock(at);
    if let Some((next, _)) = since {
        ready_here(next, locked);
    }
    if locked {
        unlock();
    }
    if let Some((_, since)) = since
        && since != 0
    {
        crate::watch::held(since);
    }
    since.is_some()
}

/// Take the lock `m` for the current fiber `me`, `depth` times, parking
/// until it is free. `locked` says `LOCK` is held, which this releases:
/// a carrier of the pool comes without it.
///
/// # Safety
/// `m` must be a live lock that `me` does not hold.
unsafe fn acquire(m: *mut Monitor, me: *mut Fiber, depth: usize, locked: bool) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let mut outside_since = 0u64;
        while !try_take(m, me) {
            if locked && held_outside(m, me) {
                // A fiber of a simulation waits for a lock that a fiber
                // outside it holds (an object both reach, such as a
                // context key's values): its carrier waits on this thread
                // instead of running other fibers of the simulation, so
                // the simulation's order and clock do not depend on when
                // the other thread lets go. The holder's thread may be
                // descheduled on a busy machine, so past a few microseconds
                // the carrier yields its thread to it; past two seconds it
                // parks as usual rather than hold the carrier forever.
                let now = sys::now();
                if outside_since == 0 {
                    outside_since = now;
                }
                if now - outside_since < OUTSIDE_WAIT_NANOS {
                    stats::count(Stat::Outside);
                    unlock();
                    if now - outside_since < OUTSIDE_SPIN_NANOS {
                        for _ in 0..64 {
                            core::hint::spin_loop();
                        }
                    } else {
                        sys::yield_thread();
                    }
                    lock();
                    continue;
                }
            }
            let at = mlock(m);
            let before = queue_push(m, me);
            // Freed between the two looks: the fiber that freed it may
            // have seen no queue.
            if try_take(m, me) {
                queue_unpush(m, me, before);
                munlock(at);
                break;
            }
            munlock(at);
            if locked {
                park_locked();
            } else {
                park_free();
            }
            // Woken as the first of the queue: a fiber that came meanwhile
            // may hold the lock for a moment, which is no reason to go to
            // the back of the queue and park a second time.
            if take_turn(m, me) {
                (*m).depth = depth;
                return;
            }
            if locked {
                lock();
            }
        }
        (*m).depth = depth;
    }
    if locked {
        unlock();
    }
}

/// How long a fiber of a simulation waits on its own carrier for a lock
/// held outside the simulation before it parks, in nanoseconds.
const OUTSIDE_WAIT_NANOS: u64 = 2_000_000_000;

/// How long it spins before it yields its thread instead.
const OUTSIDE_SPIN_NANOS: u64 = 20_000;

/// Whether `me` runs in a simulation and the fiber holding `m` is running
/// on another carrier now. The holder is only compared with what each
/// carrier runs, never read: a holder that is not running anywhere (parked
/// with the lock, or gone) makes `me` park as usual.
///
/// # Safety
/// `m` must be a live lock and `me` the current fiber; `LOCK` held.
unsafe fn held_outside(m: *mut Monitor, me: *mut Fiber) -> bool {
    // SAFETY: guaranteed by the caller; workers live for the program.
    unsafe {
        let w = (*me).worker;
        if w.is_null() || (*w).sim.is_null() {
            return false;
        }
        let o = owner(m).load(Ordering::Acquire);
        !o.is_null() && every_worker().any(|x| x != w && (*x).current == o)
    }
}

/// Whether `locked(a, b)` takes `b` first: the lower address goes first.
/// A replay has other addresses, so a recording holds the choice and the
/// replay takes it from there (chapter 33.4).
fn pair_swapped(a: *mut u8, b: *mut u8) -> bool {
    let swapped = (a as usize) > (b as usize);
    if a == b || !crate::record::on() {
        return swapped;
    }
    let want = crate::record::turn(crate::record::PAIR, 0);
    if crate::record::replaying() {
        return want != 0;
    }
    crate::record::result(crate::record::PAIR, 0, u64::from(swapped), want);
    swapped
}

/// `locked(a, b) { ... }` (chapter 11.6): take both locks, lower address
/// first, so that no two fibers take them in opposite orders. The same
/// object twice is taken once.
///
/// # Safety
/// `a` and `b` must be live instances of `shared class`es with `var` fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_enter_pair(a: *mut u8, b: *mut u8) {
    let (lo, hi) = if pair_swapped(a, b) { (b, a) } else { (a, b) };
    // SAFETY: guaranteed by the caller.
    unsafe {
        dovy_rt_monitor_enter(lo);
        if hi != lo {
            dovy_rt_monitor_enter(hi);
        }
    }
}

/// `locked(a, b) { ... }` of two classes: take the two locks in the order
/// the compiler chose, the one the rest of the program takes them in.
///
/// # Safety
/// As for [`dovy_rt_monitor_enter_pair`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_enter_order(first: *mut u8, second: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        dovy_rt_monitor_enter(first);
        dovy_rt_monitor_enter(second);
    }
}

/// Give back what [`dovy_rt_monitor_enter_pair`] or
/// [`dovy_rt_monitor_enter_order`] took. The order says nothing here:
/// giving back a lock waits for nothing.
///
/// # Safety
/// The current fiber holds both locks, taken by one of the two.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_exit_pair(a: *mut u8, b: *mut u8) {
    let (lo, hi) = if pair_swapped(a, b) { (b, a) } else { (a, b) };
    // SAFETY: guaranteed by the caller.
    unsafe {
        if hi != lo {
            dovy_rt_monitor_exit(hi);
        }
        dovy_rt_monitor_exit(lo);
    }
}

/// How long a fiber that waits for a lock another fiber holds lets pass
/// before each look at it, and for how long it looks before it queues, in
/// nanoseconds. Each look takes the cache line of the lock from the carrier
/// that uses it, and a look that takes the lock takes the object's fields
/// along. Left alone for a microsecond, that carrier calls the object a few
/// times more, each in a few nanoseconds: with looks every few hundred
/// nanoseconds, four carriers that sent on one channel were slower than one.
const LOCK_LOOK: u64 = 1_200;
const LOCK_LOOKS: u64 = 5_000;

/// How long a fiber waits, behind the one that looks at the lock, to be the
/// next that looks, before it queues, in nanoseconds.
const LOCK_BEHIND: u64 = 20_000;

/// Set while a fiber looks at a lock ([`spin_take`]): one at a time does,
/// and the others wait here, without a look at the lock. One of a fixed set,
/// picked by the lock's address as in [`mlock`].
static LOCK_LOOKER: [QueueLock; QUEUE_LOCKS] = [const { QueueLock(AtomicBool::new(false)) }; QUEUE_LOCKS];

/// Wait a moment for the lock `m`, which another fiber holds, without
/// parking: true when `me` took it. Most methods of a `shared class` hold
/// the lock for well under a microsecond (a channel's `send`), while
/// queueing for it costs the fiber two switches and, with a stack per
/// parked fiber, a page of memory: on several carriers, tasks that send
/// on one channel otherwise all end up parked in its queue. With one
/// carrier the holder cannot run meanwhile, so there is no wait.
///
/// # Safety
/// `m` must be a live lock and `me` the running fiber, which does not
/// hold it.
unsafe fn spin_take(m: *mut Monitor, me: *mut Fiber) -> bool {
    // SAFETY: a racy read of the carriers' count, as a hint.
    if unsafe { core::ptr::read_volatile(&raw const STARTED) } <= 1 {
        return false;
    }
    let looker = &LOCK_LOOKER[queue_lock_of(m)].0;
    let mut since = sys::now();
    while looker.load(Ordering::Relaxed) || looker.swap(true, Ordering::Acquire) {
        for _ in 0..16 {
            core::hint::spin_loop();
        }
        if sys::now().saturating_sub(since) > LOCK_BEHIND {
            return false;
        }
    }
    since = sys::now();
    let mut look = LOCK_LOOK;
    let took = loop {
        for _ in 0..8 {
            core::hint::spin_loop();
        }
        let waited = sys::now().saturating_sub(since);
        if waited < look {
            continue;
        }
        // SAFETY: guaranteed by the caller.
        if unsafe { owner(m).load(Ordering::Relaxed).is_null() && try_take(m, me) } {
            break true;
        }
        if waited >= LOCK_LOOKS {
            break false;
        }
        look = waited + LOCK_LOOK;
    };
    looker.store(false, Ordering::Release);
    took
}

/// # Safety
/// `obj` must be a live instance of a `shared class` with `var` fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_enter(obj: *mut u8) {
    let me = current();
    // SAFETY: guaranteed by the caller.
    unsafe {
        let m = monitor(obj);
        // A nested call first: only this fiber can have made itself the
        // owner, and it costs no failing compare-and-swap.
        if owner(m).load(Ordering::Relaxed) == me {
            (*m).depth += 1;
            return;
        }
        (*(*me).rest).held += 1;
        if crate::record::on() {
            enter_recorded(obj, m, me);
        } else if owner(m).load(Ordering::Relaxed).is_null() && try_take(m, me) {
            (*m).depth = 1;
        } else if spin_take(m, me) {
            (*m).depth = 1;
        } else {
            enter_waiting(m, me);
        }
    }
}

/// How many pauses a fiber waits for a short lock before it gives the
/// processor to other threads between two looks: the one with the lock may
/// have lost its processor.
const SHORT_SPINS: usize = 4096;
/// How many pauses a wait for a short lock takes before it is counted.
const SHORT_COUNTED: usize = 200;
/// The most pauses between two looks at a short lock. Longer than for other
/// locks, which a fiber queues for after a while: with several fibers doing
/// nothing but calling one object, each look costs the one that holds it.
const SHORT_PAUSE: usize = 1024;

/// The lock of an object whose methods are a few instructions long, never
/// wait and call nothing that takes a lock: the prelude's `ChannelItems`, and
/// in release builds the classes the compiler finds (`dovy_mir`'s
/// `lockorder::shorten`).
/// The fiber that holds it keeps its carrier, so one that finds it taken
/// waits for it on its processor, and never in a queue: giving it back is a
/// single store. Not taken twice by one fiber.
///
/// # Safety
/// As for [`dovy_rt_monitor_enter`]; the running fiber doesn't hold it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_short_enter(obj: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        if crate::record::on() {
            // Taking it is an ordered operation, as for any other lock.
            dovy_rt_monitor_enter(obj);
            return;
        }
        let me = current();
        let m = monitor(obj);
        // Before the lock is taken: a poll in between must find it.
        (*(*me).rest).held += 1;
        (*(*me).rest).short = true;
        if !owner(m).load(Ordering::Relaxed).is_null() || !try_take(m, me) {
            short_wait(m, me);
        }
    }
}

/// [`dovy_rt_short_enter`] when the lock is taken.
///
/// # Safety
/// As for [`dovy_rt_short_enter`].
#[cold]
#[inline(never)]
unsafe fn short_wait(m: *mut Monitor, me: *mut Fiber) {
    let (mut waited, mut pause) = (0, 4);
    // When it became long enough to be counted (chapter 20.10).
    let mut since = 0;
    loop {
        for _ in 0..pause {
            core::hint::spin_loop();
        }
        waited += pause;
        pause = (pause * 2).min(SHORT_PAUSE);
        if since == 0 && waited >= SHORT_COUNTED {
            since = sys::now();
        }
        if waited >= SHORT_SPINS {
            sys::yield_thread();
        }
        // SAFETY: guaranteed by the caller.
        if unsafe { owner(m).load(Ordering::Relaxed).is_null() && try_take(m, me) } {
            break;
        }
    }
    if since != 0 {
        crate::counters::count(C::LockWaits);
        let waited = sys::now().saturating_sub(since);
        crate::counters::add(C::LockWaitNanos, waited);
        crate::watch::waited(crate::watch::Kind::Lock, waited);
    }
}

/// Gives back the lock that [`dovy_rt_short_enter`] took.
///
/// # Safety
/// The running fiber holds it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_short_exit(obj: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        if crate::record::on() {
            dovy_rt_monitor_exit(obj);
            return;
        }
        let me = current();
        owner(monitor(obj)).store(null_mut(), Ordering::Release);
        (*(*me).rest).short = false;
        let_go(me);
    }
}

/// `dovy_rt_monitor_enter` in a recorded run (chapter 33.4): taking the
/// lock is an ordered operation. Recording writes it once the lock is
/// held, and giving it back before it is free, so the recording has them
/// in the order they happened. A replay takes the lock when the recording
/// says so, and it is free then.
///
/// # Safety
/// As for `acquire`; `obj` is the object of `m`.
#[cold]
#[inline(never)]
unsafe fn enter_recorded(obj: *mut u8, m: *mut Monitor, me: *mut Fiber) {
    let want = crate::record::turn_on(crate::record::TAKE, obj);
    // SAFETY: guaranteed by the caller.
    unsafe {
        if crate::record::replaying() {
            crate::record::result_on(crate::record::TAKE, obj, u64::from(!try_take(m, me)), want);
            (*m).depth = 1;
            return;
        }
        if try_take(m, me) || spin_take(m, me) {
            (*m).depth = 1;
        } else {
            enter_waiting(m, me);
        }
    }
    crate::record::result_on(crate::record::TAKE, obj, 0, want);
}

/// `dovy_rt_monitor_enter` when the lock is taken: wait for it, counted
/// (chapter 20.10). Apart, so that the fast path stays small.
///
/// # Safety
/// As for `acquire`.
#[cold]
#[inline(never)]
unsafe fn enter_waiting(m: *mut Monitor, me: *mut Fiber) {
    let since = sys::now();
    let locked = outside_pool(worker());
    if locked {
        lock();
    }
    // SAFETY: guaranteed by the caller.
    unsafe {
        (*me).lock_since.store(since, Ordering::Relaxed);
        (*(*me).rest).lost = 0;
        // For its test clock, such a wait is not rest ([`ClockGroup`]).
        let groups = if GROUPS.load(Ordering::Relaxed) { [(*me).group, (*me).lent] } else { [null_mut(); 2] };
        for g in groups {
            if !g.is_null() {
                (*g).locks.fetch_add(1, Ordering::SeqCst);
            }
        }
        acquire(m, me, 1, locked);
        for g in groups {
            if !g.is_null() {
                (*g).locks.fetch_sub(1, Ordering::SeqCst);
            }
        }
        (*me).lock_since.store(0, Ordering::Relaxed);
    }
    crate::counters::count(C::LockWaits);
    let waited = sys::now().saturating_sub(since);
    crate::counters::add(C::LockWaitNanos, waited);
    crate::watch::waited(crate::watch::Kind::Lock, waited);
}

/// # Safety
/// The current fiber must hold the lock of `obj`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_exit(obj: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let m = monitor(obj);
        (*m).depth -= 1;
        if (*m).depth != 0 {
            return;
        }
        let me = owner(m).load(Ordering::Relaxed);
        if crate::record::on() {
            // An ordered operation of a recorded run, before the lock is
            // free for another fiber (chapter 33.4).
            let want = crate::record::turn_on(crate::record::RELEASE, obj);
            crate::record::result_on(crate::record::RELEASE, obj, 0, want);
        }
        // Read before the lock is free: only its owner can hand it over.
        if !AtomicPtr::from_ptr(&raw mut (*m).queue).load(Ordering::Relaxed).is_null() && give_turn(m, me) {
            let_go(me);
            return;
        }
        owner(m).store(null_mut(), Ordering::SeqCst);
        if contended(m) {
            let locked = outside_pool(worker());
            if locked {
                lock();
            }
            // The object may have changed: the waiting conditions are
            // checked again, each under the lock in turn.
            let at = mlock(m);
            ring_checked(m, current(), true);
            requeue_waiting(m, !locked);
            let woken = take_next(m);
            munlock(at);
            if !woken.is_null() {
                let since = kept_waiting(woken);
                ready_here(woken, locked);
                if locked {
                    unlock();
                }
                if since != 0 {
                    crate::watch::held(since);
                }
            } else if locked {
                unlock();
            }
        }
        let_go(me);
    }
}

/// While waits are recorded, since when the fiber `woken`, the first that
/// waited for a lock, waited for the one that lets it go now; 0 otherwise.
/// A fiber that loses the lock again waits for the next one from here on.
///
/// # Safety
/// `woken` was taken out of the lock's queue and is not ready yet.
unsafe fn kept_waiting(woken: *mut Fiber) -> u64 {
    if !crate::watch::waits_on() {
        return 0;
    }
    // SAFETY: guaranteed by the caller.
    unsafe {
        let since = (*woken).lock_since.load(Ordering::Relaxed);
        if since == 0 {
            // It waits to go on after a condition.
            return 0;
        }
        since.max((*(*woken).rest).held_until.swap(sys::now(), Ordering::Relaxed))
    }
}

/// In the key of a `waitUntil`: the wait is the first thing its method
/// does (`dovy_mir::RuntimeFn::MonitorWait`).
const WAIT_FIRST: u64 = 1 << 62;

/// `waitUntil`: give back the lock of `obj` and park until a method of
/// the object returns, then take the lock again; the failure of a
/// cancellation, or null. `key` is not 0 when the condition is the same
/// for every fiber waiting with that key on the object (see [`wait_add`]).
///
/// # Safety
/// The current fiber must hold the lock of `obj`.
pub unsafe extern "C" fn monitor_wait(obj: usize, key: u64, again: bool) -> *mut u8 {
    let c = cancelled();
    if !c.is_null() {
        return c;
    }
    crate::counters::count(C::ConditionWaits);
    let since = sys::ticks();
    let me = current();
    let recorded = crate::record::on();
    let named = obj as *mut u8;
    if crate::record::replaying() {
        // A replay gives the lock back and takes it again when the
        // recording says so: the fiber waits for those turns, and no
        // other fiber has to wake it.
        // SAFETY: guaranteed by the caller.
        unsafe {
            let m = monitor(obj as *mut u8);
            let depth = (*m).depth;
            let want = crate::record::turn_on(crate::record::RELEASE, named);
            crate::record::result_on(crate::record::RELEASE, named, 0, want);
            owner(m).store(null_mut(), Ordering::SeqCst);
            let want = crate::record::turn_on(crate::record::TAKE, named);
            crate::record::result_on(crate::record::TAKE, named, u64::from(!try_take(m, me)), want);
            (*m).depth = depth;
        }
        return cancelled();
    }
    let locked = outside_pool(worker());
    if locked {
        lock();
    }
    // SAFETY: guaranteed by the caller.
    unsafe {
        let m = monitor(obj as *mut u8);
        let depth = (*m).depth;
        let at = mlock(m);
        // The method may have changed the object before waiting, as an
        // unbuffered `send` does before it waits for the receiver: the
        // fibers already waiting check their conditions again, as when a
        // method returns. Not when this fiber only checked its condition
        // again, which changed nothing, nor when the wait is the first
        // thing the method does and the lock was taken for it (a method
        // that called this one may have changed the object): a hundred
        // thousand fibers that come to receive from an empty channel do
        // not each wake one of the others.
        let unchanged = again || (key & WAIT_FIRST != 0 && depth == 1);
        ring_checked(m, me, !again);
        if !unchanged {
            requeue_waiting(m, !locked);
        }
        wait_add(m, me, key, again);
        if recorded {
            crate::record::result_on(crate::record::RELEASE, named, 0, 0);
        }
        (*(*me).rest).lost = 0;
        let woken = take_next(m);
        owner(m).store(heir(woken), Ordering::SeqCst);
        // Cancelled since the look above, before `cond` said where this
        // fiber waits: whoever cancelled it found it nowhere, so it does
        // not wait.
        let late = AtomicU64::from_ptr(&raw mut (*me).cancel).load(Ordering::SeqCst) != 0;
        if late {
            wait_remove(m, me);
            (*me).cond.store(null_mut(), Ordering::SeqCst);
            (*me).parked = Park::None;
        }
        munlock(at);
        if !woken.is_null() {
            ready_here(woken, locked);
        }
        if late {
            if locked {
                unlock();
            }
        } else if locked {
            park_locked();
        } else {
            park_free();
        }
        // Woken from the queue of the lock: take it again, without
        // queueing a second time behind a fiber that holds it for a
        // moment.
        if take_turn(m, me) {
            (*m).depth = depth;
        } else {
            if locked {
                lock();
            }
            acquire(m, me, depth, locked);
        }
        if recorded {
            crate::record::result_on(crate::record::TAKE, named, 0, 0);
        }
        // Its lock is held again, so `obj` is alive.
        if on_channel(obj) {
            crate::counters::waited(C::ChannelWaits, C::ChannelTicks, since);
        } else {
            crate::counters::waited(C::OtherWaits, C::OtherTicks, since);
        }
    }
    cancelled()
}

/// Types looked at before, each a type information's address with 1 added
/// when the answer was yes. An entry is at its address's own place or in one
/// of the few after it: types whose addresses share a place would otherwise
/// take it from each other at every look.
struct Known([AtomicUsize; Known::PLACES]);

impl Known {
    const PLACES: usize = 256;
    /// How far from its own place an entry may be.
    const NEAR: usize = 8;

    const fn new() -> Self {
        Self([const { AtomicUsize::new(0) }; Self::PLACES])
    }

    /// The answer for the type information at `info`, from `look` the first
    /// time.
    fn or_look(&self, info: usize, look: impl FnOnce() -> bool) -> bool {
        let own = info >> 3;
        let place = |i: usize| &self.0[(own + i) % Self::PLACES];
        for i in 0..Self::NEAR {
            let known = place(i).load(Ordering::Relaxed);
            if known & !1 == info {
                return known & 1 != 0;
            }
            if known == 0 {
                break;
            }
        }
        let is = look();
        let entry = info | usize::from(is);
        for i in 0..Self::NEAR {
            // Two threads may both enter a type: it is found all the same.
            if place(i).compare_exchange(0, entry, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                return is;
            }
        }
        // All taken: the one at its own place makes room.
        place(0).store(entry, Ordering::Relaxed);
        is
    }
}

/// Whether the object at `obj` is a channel, by the name of its type's
/// drop function in the trace tables. Finding a name reads all the tables,
/// so it is done once per type and then kept.
///
/// # Safety
/// `obj` must be a live instance of a class.
unsafe fn on_channel(obj: usize) -> bool {
    static KNOWN: Known = Known::new();
    // SAFETY: guaranteed by the caller.
    let info = unsafe { (*(obj as *const crate::Header)).info };
    if info.is_null() {
        return false;
    }
    // SAFETY: type information lives as long as the program.
    KNOWN.or_look(info as usize, || unsafe { crate::type_name(info) }.starts_with(b"ChannelWaits<"))
}

/// Tell Valgrind, when the program runs under it, that this memory is a
/// stack, so that switching to it is not taken for memory errors. Outside
/// Valgrind the sequence does nothing.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn valgrind_stack(start: *mut u8, end: *mut u8) {
    const STACK_REGISTER: usize = 0x1501;
    let args: [usize; 6] = [STACK_REGISTER, start as usize, end as usize, 0, 0, 0];
    // SAFETY: Valgrind's client-request sequence: rotations that leave
    // rdi unchanged and an exchange of rbx with itself.
    unsafe {
        core::arch::asm!(
            "rol rdi, 3",
            "rol rdi, 13",
            "rol rdi, 61",
            "rol rdi, 51",
            "xchg rbx, rbx",
            inout("rdx") 0usize => _,
            in("rax") args.as_ptr(),
            out("rdi") _,
            options(nostack),
        );
    }
}

#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
fn valgrind_stack(_: *mut u8, _: *mut u8) {}

// ------------------------------------------------------------- switching

/// The stack pointer a new fiber starts from: `switch` restores zeroed
/// registers from it, except one that holds the fiber, and returns into
/// `start`, which calls `fiber_main(fiber)`.
///
/// # Safety
/// `top` must be the 16-byte aligned end of a writable stack.
unsafe fn initial_frame(bottom: *mut u8, top: *mut u8, f: *mut Fiber) -> *mut u8 {
    let words = FRAME_WORDS + 2;
    // SAFETY: the frame fits far inside the stack.
    unsafe {
        #[cfg(windows)]
        let limit = arch::limit_of(bottom, top);
        #[cfg(not(windows))]
        let limit = bottom as usize;
        let sp = top.sub(words * 8).cast::<usize>();
        for i in 0..words {
            sp.add(i).write(0);
        }
        sp.add(FIBER_SLOT).write(f as usize);
        sp.add(RETURN_SLOT).write(start as *const () as usize);
        stack_limits(sp, bottom, limit, top);
        sp.cast()
    }
}

#[cfg(all(target_arch = "x86_64", not(windows)))]
mod arch {
    /// Saved: rbp, rbx, r12 to r15, then the return address.
    pub const FRAME_WORDS: usize = 6;
    /// rbx, which `start` reads.
    pub const FIBER_SLOT: usize = 4;
    pub const RETURN_SLOT: usize = 6;

    pub unsafe fn stack_limits(_: *mut usize, _: *mut u8, _: usize, _: *mut u8) {}

    /// Save the running fiber's registers and stack pointer in `*save`,
    /// then continue the fiber whose stack pointer is `to`.
    #[unsafe(naked)]
    pub unsafe extern "C" fn switch(save: *mut *mut u8, to: *mut u8) {
        core::arch::naked_asm!(
            "push rbp",
            "push rbx",
            "push r12",
            "push r13",
            "push r14",
            "push r15",
            "mov [rdi], rsp",
            "mov rsp, rsi",
            "pop r15",
            "pop r14",
            "pop r13",
            "pop r12",
            "pop rbx",
            "pop rbp",
            "ret",
        )
    }

    #[unsafe(naked)]
    pub unsafe extern "C" fn start() {
        core::arch::naked_asm!(
            "xor ebp, ebp",
            "mov rdi, rbx",
            "and rsp, -16",
            "call {main}",
            "ud2",
            main = sym super::fiber_main,
        )
    }
}

#[cfg(all(target_arch = "x86_64", windows))]
mod arch {
    /// Saved: xmm6 to xmm15 (20 words), the lowest address, the limit and
    /// the base of the stack from the thread information block, rsi, rdi,
    /// rbx, rbp, r12 to r15, then the return address.
    pub const FRAME_WORDS: usize = 31;
    /// rbx, which `start` reads.
    pub const FIBER_SLOT: usize = 25;
    pub const RETURN_SLOT: usize = 31;

    pub use super::windows_stack::{keep_limit, limit_of, stack_limits};

    /// The limit of the stack this thread runs on.
    pub fn limit() -> usize {
        let v: usize;
        // SAFETY: a field of the thread information block.
        unsafe { core::arch::asm!("mov {}, gs:[0x10]", out(reg) v, options(nostack, readonly, preserves_flags)) };
        v
    }

    #[unsafe(naked)]
    pub unsafe extern "C" fn switch(save: *mut *mut u8, to: *mut u8) {
        core::arch::naked_asm!(
            "push r15",
            "push r14",
            "push r13",
            "push r12",
            "push rbp",
            "push rbx",
            "push rdi",
            "push rsi",
            "push qword ptr gs:[0x08]",
            "push qword ptr gs:[0x10]",
            "push qword ptr gs:[0x1478]",
            "sub rsp, 160",
            "movups [rsp + 0x00], xmm6",
            "movups [rsp + 0x10], xmm7",
            "movups [rsp + 0x20], xmm8",
            "movups [rsp + 0x30], xmm9",
            "movups [rsp + 0x40], xmm10",
            "movups [rsp + 0x50], xmm11",
            "movups [rsp + 0x60], xmm12",
            "movups [rsp + 0x70], xmm13",
            "movups [rsp + 0x80], xmm14",
            "movups [rsp + 0x90], xmm15",
            "mov [rcx], rsp",
            "mov rsp, rdx",
            "movups xmm6, [rsp + 0x00]",
            "movups xmm7, [rsp + 0x10]",
            "movups xmm8, [rsp + 0x20]",
            "movups xmm9, [rsp + 0x30]",
            "movups xmm10, [rsp + 0x40]",
            "movups xmm11, [rsp + 0x50]",
            "movups xmm12, [rsp + 0x60]",
            "movups xmm13, [rsp + 0x70]",
            "movups xmm14, [rsp + 0x80]",
            "movups xmm15, [rsp + 0x90]",
            "add rsp, 160",
            "pop qword ptr gs:[0x1478]",
            "pop qword ptr gs:[0x10]",
            "pop qword ptr gs:[0x08]",
            "pop rsi",
            "pop rdi",
            "pop rbx",
            "pop rbp",
            "pop r12",
            "pop r13",
            "pop r14",
            "pop r15",
            "ret",
        )
    }

    #[unsafe(naked)]
    pub unsafe extern "C" fn start() {
        core::arch::naked_asm!(
            "xor ebp, ebp",
            "mov rcx, rbx",
            "and rsp, -16",
            "sub rsp, 32",
            "call {main}",
            "ud2",
            main = sym super::fiber_main,
        )
    }
}

#[cfg(target_arch = "aarch64")]
mod arch {
    /// Saved: x19 to x28, x29, x30 (the return address), d8 to d15, and on
    /// Windows the lowest address, the limit and the base of the stack from
    /// the thread environment block, and a word unused.
    pub const FRAME_WORDS: usize = if cfg!(windows) { 24 } else { 22 };
    /// x19, which `start` reads.
    pub const FIBER_SLOT: usize = 0;
    /// x30: `switch` returns there.
    pub const RETURN_SLOT: usize = 11;

    #[cfg(not(windows))]
    pub unsafe fn stack_limits(_: *mut usize, _: *mut u8, _: usize, _: *mut u8) {}

    #[cfg(windows)]
    pub use super::windows_stack::{keep_limit, limit_of, stack_limits};

    /// The limit of the stack this thread runs on.
    #[cfg(windows)]
    pub fn limit() -> usize {
        let v: usize;
        // SAFETY: a field of the thread environment block.
        unsafe { core::arch::asm!("ldr {}, [x18, #0x10]", out(reg) v, options(nostack, readonly, preserves_flags)) };
        v
    }

    #[cfg(not(windows))]
    macro_rules! teb_save {
        () => {
            ""
        };
    }
    #[cfg(windows)]
    macro_rules! teb_save {
        () => {
            "ldr x9, [x18, #0x1478]\nldr x10, [x18, #0x10]\nstp x9, x10, [sp, #160]\nldr x9, [x18, #0x08]\nstr x9, [sp, #176]"
        };
    }
    #[cfg(not(windows))]
    macro_rules! teb_load {
        () => {
            ""
        };
    }
    #[cfg(windows)]
    macro_rules! teb_load {
        () => {
            "ldp x9, x10, [sp, #160]\nstr x9, [x18, #0x1478]\nstr x10, [x18, #0x10]\nldr x9, [sp, #176]\nstr x9, [x18, #0x08]"
        };
    }

    #[unsafe(naked)]
    pub unsafe extern "C" fn switch(save: *mut *mut u8, to: *mut u8) {
        core::arch::naked_asm!(
            "sub sp, sp, #{frame}",
            "stp x19, x20, [sp, #0]",
            "stp x21, x22, [sp, #16]",
            "stp x23, x24, [sp, #32]",
            "stp x25, x26, [sp, #48]",
            "stp x27, x28, [sp, #64]",
            "stp x29, x30, [sp, #80]",
            "stp d8, d9, [sp, #96]",
            "stp d10, d11, [sp, #112]",
            "stp d12, d13, [sp, #128]",
            "stp d14, d15, [sp, #144]",
            teb_save!(),
            "mov x9, sp",
            "str x9, [x0]",
            "mov sp, x1",
            teb_load!(),
            "ldp x19, x20, [sp, #0]",
            "ldp x21, x22, [sp, #16]",
            "ldp x23, x24, [sp, #32]",
            "ldp x25, x26, [sp, #48]",
            "ldp x27, x28, [sp, #64]",
            "ldp x29, x30, [sp, #80]",
            "ldp d8, d9, [sp, #96]",
            "ldp d10, d11, [sp, #112]",
            "ldp d12, d13, [sp, #128]",
            "ldp d14, d15, [sp, #144]",
            "add sp, sp, #{frame}",
            "ret",
            frame = const FRAME_WORDS * 8,
        )
    }

    #[unsafe(naked)]
    pub unsafe extern "C" fn start() {
        core::arch::naked_asm!(
            "mov x29, #0",
            "mov x30, #0",
            "mov x0, x19",
            "bl {main}",
            "brk #0",
            main = sym super::fiber_main,
        )
    }
}

/// What the thread information block says of a fiber's stack on Windows:
/// its base, its limit (the end of the memory it has) and its lowest
/// address. Stack probes read the limit; the system, when the guard pages
/// under the limit are touched, checks all three, gives the stack more
/// memory and moves the limit.
#[cfg(windows)]
mod windows_stack {
    use super::STACK_SIZE;

    /// The words of `initial_frame`'s layout after the callee-saved vector
    /// registers: both architectures have them there.
    pub unsafe fn stack_limits(sp: *mut usize, bottom: *mut u8, limit: usize, top: *mut u8) {
        // SAFETY: inside the frame `initial_frame` laid out.
        unsafe {
            sp.add(20).write(bottom as usize);
            sp.add(21).write(limit);
            sp.add(22).write(top as usize);
        }
    }

    /// The limit of a stack nothing runs on: what the last fiber on it left
    /// (`keep_limit`), or that of a stack no fiber has used. An idle
    /// fiber's stack, which is not `STACK_SIZE` long, has all its memory.
    pub unsafe fn limit_of(bottom: *mut u8, top: *mut u8) -> usize {
        if top as usize - bottom as usize != STACK_SIZE {
            return bottom as usize + crate::sys::GUARD;
        }
        // SAFETY: the word is in the first page, which has memory.
        let left = unsafe { top.sub(16).cast::<usize>().read() };
        // A new stack is all zeros; one whose fiber never ran holds the
        // address of `start`.
        let new = top as usize - crate::sys::STACK_START;
        if left > bottom as usize && left < new { left } else { new }
    }

    /// Leave the limit of the running fiber's stack for the next fiber on
    /// it, in a word above its first frame.
    pub unsafe fn keep_limit(top: *mut u8) {
        // SAFETY: the fiber's first frame starts below this word.
        unsafe { top.sub(16).cast::<usize>().write(super::arch::limit()) };
    }
}

use arch::{FIBER_SLOT, FRAME_WORDS, RETURN_SLOT, stack_limits, start, switch};

/// A blocking call made from a fiber: it lives on the fiber's stack while
/// the fiber is parked.
struct Job {
    run: fn(*mut u8),
    arg: *mut u8,
    fiber: *mut Fiber,
    next: *mut Job,
}

/// Run a blocking call, such as a read from the console or a file, on an
/// I/O thread, parking the fiber meanwhile so that its worker runs other
/// fibers (chapter 11.1). The call is not cancellable: it runs to its end.
/// Keep the status of the current fiber's last file operation.
pub fn set_fs_status(status: i64) {
    // SAFETY: the current fiber is live and only it touches this field.
    unsafe { (*(*current()).rest).fs_status = status };
}

/// Count `bytes` the allocator took for the fiber running on this worker,
/// if any.
pub(crate) fn charge(bytes: usize) {
    let w = worker();
    if w.is_null() {
        return;
    }
    // SAFETY: this thread's worker; only the running fiber's own count is
    // changed, by the thread it runs on.
    unsafe {
        let f = (*w).current;
        if !f.is_null() {
            (*(*f).rest).taken += bytes as u64;
        }
    }
}

/// The current fiber's count of bytes taken, and its stack's size (0 for
/// a thread's own stack).
pub(crate) fn memory_of_current() -> (u64, u64) {
    if INIT.load(Ordering::Relaxed) != 2 || worker().is_null() {
        return (0, 0);
    }
    let f = current();
    if f.is_null() {
        return (0, 0);
    }
    // SAFETY: the running fiber.
    unsafe { ((*(*f).rest).taken, if (*f).stack.is_null() { 0 } else { STACK_SIZE as u64 }) }
}

/// This thread's counters, null on a thread that is no carrier.
#[inline]
pub(crate) fn counters() -> *const [AtomicU64; crate::counters::N] {
    let w = worker();
    if w.is_null() {
        return core::ptr::null();
    }
    // SAFETY: this thread's worker, which lives as long as the program.
    unsafe { &raw const (*w).counters }
}

/// Call `f` on every worker, those of the pool and those outside it,
/// with `LOCK` held.
fn each_worker(mut f: impl FnMut(*mut Worker)) {
    if INIT.load(Ordering::Acquire) == 0 {
        return;
    }
    lock();
    // SAFETY: `LOCK` is held; the workers live as long as the program.
    unsafe {
        if !WORKERS.is_null() {
            for i in 0..COUNT {
                f(WORKERS.add(i));
            }
        }
        for i in 0..SPARE_COUNT {
            f(SPARES[i]);
        }
        let mut p = PINNED;
        while !p.is_null() {
            f(p);
            p = (*p).next_pinned;
        }
    }
    unlock();
}

/// Call `f` on every worker, without `LOCK`: for what a worker keeps in
/// atomics. Workers are never freed.
fn each_worker_free(mut f: impl FnMut(&Worker)) {
    if INIT.load(Ordering::Acquire) != 2 {
        return;
    }
    lock();
    // SAFETY: `LOCK` is held.
    let (workers, count, spares, mut p) = unsafe { (WORKERS, COUNT, SPARE_COUNT, PINNED) };
    unlock();
    // SAFETY: the workers live as long as the program, and a pinned one
    // does not change its place in the list.
    unsafe {
        for i in 0..count {
            f(&*workers.add(i));
        }
        for i in 0..spares {
            f(&*SPARES[i]);
        }
        while !p.is_null() {
            f(&*p);
            p = (*p).next_pinned;
        }
    }
}

/// Call `f` on the profiler's look at every carrier.
pub(crate) fn each_sample(mut f: impl FnMut(&crate::sampler::Sample)) {
    each_worker_free(|w| f(&w.sample));
}

/// Call `f` on the counters of every carrier.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn each_place(mut f: impl FnMut(&crate::hardware::Place)) {
    each_worker_free(|w| f(&w.hardware));
}

/// Call `f` on the counters of this carrier.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn my_place(f: impl FnOnce(&crate::hardware::Place)) {
    let w = worker();
    if !w.is_null() {
        // SAFETY: this thread's worker, which lives as long as the program.
        f(unsafe { &(*w).hardware });
    }
}

/// Call `f` on the profiler's look at every carrier, and on its counters.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn each_sample_and_place(mut f: impl FnMut(&crate::sampler::Sample, &crate::hardware::Place)) {
    each_worker_free(|w| f(&w.sample, &w.hardware));
}

/// Interrupt every carrier that runs something, for a look at its stack;
/// how many looks there are to come. With `foreign`, those that run C too.
pub(crate) fn interrupt_carriers(foreign: bool) -> usize {
    let mut n = 0;
    each_worker_free(|w| {
        let thread = w.thread.load(Ordering::Acquire);
        // Interrupted before, by the flight recorder, and not answered yet:
        // on a busy machine the system may not have run it since.
        if thread != 0 && w.sample.asked() {
            n += 1;
            return;
        }
        // A racy read, as a hint: an idle carrier has nothing to show, but
        // to a snapshot of the heap where its stack cannot be read without.
        // SAFETY: a `bool` in place.
        let idle = unsafe { (&raw const w.idle).read_volatile() } && !(cfg!(windows) && crate::heap::looks());
        if thread == 0 || idle || !w.sample.ask() {
            return;
        }
        // SAFETY: as above, a racy read of a word.
        if !foreign && unsafe { (&raw const w.ffi_depth).read_volatile() } > 0 {
            w.sample.unask();
            n += 1;
            return;
        }
        if interrupt(w, thread) {
            n += 1;
        } else {
            w.sample.unask();
        }
    });
    n
}

/// Have the carrier `w`, whose thread is `thread`, look at its stack.
#[cfg(not(windows))]
fn interrupt(_: &Worker, thread: usize) -> bool {
    sys::interrupt(thread)
}

/// Look at the stack of the carrier `w` in its stead: no signal reaches it.
#[cfg(windows)]
fn interrupt(w: &Worker, thread: usize) -> bool {
    let mut stack = [0; crate::diag::DEPTH];
    let (mut id, mut dovy) = (0, true);
    // SAFETY: the carrier stands still: the fiber it runs is not freed.
    let mut fiber = || unsafe {
        let me = (&raw const w.current).read_volatile();
        if !me.is_null() {
            id = (*me).id;
            // A carrier's own fiber runs no Dovy code.
            dovy = !(w.own_stack && core::ptr::eq(me, &raw const w.base));
        }
    };
    let Some(look) = crate::look::look(thread, &mut stack, &mut fiber) else { return false };
    if !dovy {
        return false;
    }
    if crate::heap::looks() {
        w.sample.note(look.place, look.registers.into_iter());
    }
    w.sample.put(&stack[..look.count], id);
    true
}

/// The handler of the profiler's signal, on the carrier it interrupted.
///
/// # Safety
/// `context` is the third argument of a signal handler.
pub(crate) unsafe extern "C" fn on_profile(_: i32, _: *const u8, context: *const u8) {
    let w = worker();
    if w.is_null() {
        return;
    }
    // SAFETY: this thread's worker, whose fields the interrupted code may
    // be changing: each is read once and checked before it is used.
    unsafe {
        let (pc, sp, fp) = sys::registers(context);
        let (sp, fp, high, id) = bounds(w, sp, fp);
        if crate::heap::looks() {
            let (at, n) = sys::general(context);
            (*w).sample.note([pc, sp, fp, high], (0..n).map(|i| at.add(i).read_unaligned()));
        }
        (*w).sample.take(pc, sys::link(context), sp, fp, high, id);
    }
}

/// Where the stack of the fiber running on `w` is read from, for code at
/// `sp` with frame pointer `fp`: the stack pointer, the frame pointer, the
/// end of that stack (the stack pointer itself when it holds no Dovy code),
/// and the fiber's number.
///
/// # Safety
/// `w` is this thread's worker.
unsafe fn bounds(w: *mut Worker, sp: usize, fp: usize) -> (usize, usize, usize, u64) {
    // SAFETY: this thread's worker; in a signal handler, the interrupted
    // code may be changing it, so each field is read once.
    unsafe {
        let me = (&raw const (*w).current).read_volatile();
        if !CHECKED || me.is_null() {
            return (sp, fp, sp, 0);
        }
        let stack = (*me).stack as usize;
        // `main` has no stack in its record, and runs on a checked one
        // once `main_c_stack` was called; a carrier's own fiber runs no
        // Dovy code.
        let main = stack == 0 && !(*w).own_stack && MAIN_C_TOP.load(Ordering::Relaxed) != 0;
        // Before and after `main`, its thread is on the system's stack,
        // which may end anywhere: only the checked one is read to its end.
        let base = if main { MAIN_STACK.load(Ordering::Relaxed) } else { stack };
        let on = |sp: usize| base != 0 && sp >= base && sp < base + STACK_SIZE;
        let (mut sp, mut fp) = (sp, fp);
        if (&raw const (*w).ffi_depth).read_volatile() > 0 && (main || !on(sp)) {
            // In C, on another stack: the fiber's, from where it left.
            (sp, fp) = ((&raw const (*w).ffi_sp).read_volatile(), 0);
        }
        let high = if on(sp) { base + STACK_SIZE } else { sp };
        (sp, fp, high, (*me).id)
    }
}

/// Whether the stacks of other fibers can be read: where a frame record is
/// found in them, or the system unwinds them.
const SEEN: bool = CHECKED || cfg!(windows);

/// Whether `main` runs on a stack whose variables and frames can be found.
fn main_seen() -> bool {
    cfg!(windows) || MAIN_C_TOP.load(Ordering::Relaxed) != 0
}

/// The most parked fibers whose stacks are shown.
const SHOWN: usize = 10_000;

/// The same of `main` and of the fibers numbered `ids` alone.
pub(crate) fn each_parked_of(ids: &[u64], f: &mut dyn FnMut(usize, &[usize])) {
    parked(Some(ids), &mut |id, _, stack, _| f(id, stack));
}

/// Call `f` with the number, the state, the return addresses and, for one
/// that waits for a lock, the start of that wait (0 for the others) of each
/// fiber that is not running, `main` (number 0) first, up to [`SHOWN`];
/// how many more there are.
pub(crate) fn each_parked(f: &mut dyn FnMut(usize, &[u8], &[usize], u64)) -> usize {
    parked(None, f)
}

fn parked(ids: Option<&[u64]>, f: &mut dyn FnMut(usize, &[u8], &[usize], u64)) -> usize {
    use crate::diag::DEPTH;
    struct Seen {
        id: usize,
        state: &'static [u8],
        count: usize,
        lock_since: u64,
        stack: [usize; DEPTH],
    }
    if !SEEN || INIT.load(Ordering::Acquire) != 2 {
        return 0;
    }
    // Room is made before the list's lock is taken, which fibers that
    // start and end wait for.
    let mut room = 0;
    if let Some(ids) = ids {
        room = ids.len();
    } else {
        short_lock(&LISTED_BUSY);
        // SAFETY: the list's lock is held.
        unsafe {
            let mut p = dovy_debug_fibers.head;
            while !p.is_null() {
                room += 1;
                p = (*p).listed_next;
            }
        }
        LISTED_BUSY.store(false, Ordering::Release);
    }
    let room = (room + 65).min(SHOWN);
    let seen = sys::alloc(room * core::mem::size_of::<Seen>()).cast::<Seen>();
    if seen.is_null() {
        return 0;
    }
    let mut n = 0;
    let mut more = 0;
    // SAFETY: `p` is a fiber that cannot be freed meanwhile. It may start
    // to run: its stack stays mapped, and what is read of it is checked.
    let mut look = |p: *mut Fiber, id: u64, main: bool| unsafe {
        if done(p).load(Ordering::Acquire) {
            return;
        }
        let fresh = (&raw const (*p).fresh).read_volatile();
        let mut idle_sp = 0;
        if !fresh && !off_cpu(p).load(Ordering::Acquire) {
            // On a carrier: parked too if that one waits on its stack.
            let w = (&raw const (*p).worker).read_volatile();
            if w.is_null() || (&raw const (*w).current).read_volatile() != p {
                return;
            }
            idle_sp = (*w).idle_sp.load(Ordering::Acquire);
            if idle_sp == 0 {
                return;
            }
        }
        if n == room {
            more += 1;
            return;
        }
        let to = seen.add(n);
        to.write(Seen { id: id as usize, state: b"not started", count: 0, lock_since: 0, stack: [0; DEPTH] });
        n += 1;
        if fresh {
            return;
        }
        (*to).lock_since = (*p).lock_since.load(Ordering::Relaxed);
        (*to).state = match (&raw const (*p).parked).read_volatile() {
            Park::None if (*to).lock_since != 0 => b"waiting for a lock",
            Park::None => b"waiting",
            Park::Sleep => b"sleeping",
            Park::Wait(_) => b"waiting for a task",
            Park::Join(_) => b"waiting for its tasks",
            Park::Condition(_) => b"waiting for a channel or a condition",
            Park::Io(_, false) => b"waiting to read",
            Park::Io(_, true) => b"waiting to write",
        };
        let sp = if idle_sp != 0 { idle_sp } else { (&raw const (*p).sp).read_volatile() as usize };
        #[cfg(windows)]
        {
            let _ = main;
            (*to).count = if idle_sp != 0 {
                let w = (&raw const (*p).worker).read_volatile();
                let mut stack = [0; DEPTH];
                // The first is where the system waits.
                let n = crate::look::look((*w).thread.load(Ordering::Acquire), &mut stack, &mut || {})
                    .map_or(1, |l| l.count);
                (&mut (*to).stack)[..n - 1].copy_from_slice(&stack[1..n]);
                n - 1
            } else if sp != 0 {
                crate::look::parked(sp, &mut (*to).stack)
            } else {
                0
            };
            return;
        }
        #[cfg(not(windows))]
        let stack = (*p).stack as usize;
        #[cfg(not(windows))]
        let inside = main || (sp >= stack && sp < stack + STACK_SIZE);
        #[cfg(not(windows))]
        let high = (sp | (STACK_SIZE - 1)) + 1;
        #[cfg(not(windows))]
        if sp != 0 && inside && sp + (arch::RETURN_SLOT + 1).max(arch::FRAME_WORDS) * 8 <= high {
            let (from, fp) = if idle_sp != 0 {
                (sp, 0)
            } else {
                (sp + SAVED_WORDS * 8, (sp as *const usize).add(FP_SLOT).read_volatile())
            };
            (*to).count = crate::diag::walk(from, fp, high, &mut (*to).stack, 0);
        }
    };
    // SAFETY: the first worker, set up before `INIT` was 2.
    unsafe {
        if main_seen() && !(*WORKERS).own_stack {
            look(&raw mut (*WORKERS).base, 0, true);
        }
    }
    short_lock(&LISTED_BUSY);
    // SAFETY: the list's lock is held.
    unsafe {
        let mut p = dovy_debug_fibers.head;
        while !p.is_null() {
            if ids.is_none_or(|ids| ids.contains(&(*p).id)) {
                look(p, (*p).id, false);
            }
            p = (*p).listed_next;
        }
    }
    LISTED_BUSY.store(false, Ordering::Release);
    for i in 0..n {
        // SAFETY: the first `n` were written.
        let s = unsafe { &*seen.add(i) };
        f(s.id, s.state, &s.stack[..s.count], s.lock_since);
    }
    // SAFETY: from `sys::alloc`, and no longer used.
    unsafe { sys::dealloc(seen.cast()) };
    more
}

/// Call `f` with the numbers of each fiber that has not ended and of the one
/// that started it. It is called under a lock that fibers start and end
/// under.
pub(crate) fn each_parent(f: &mut dyn FnMut(u64, usize)) {
    if INIT.load(Ordering::Acquire) != 2 {
        return;
    }
    short_lock(&LISTED_BUSY);
    // SAFETY: the list's lock is held.
    unsafe {
        let mut p = dovy_debug_fibers.head;
        while !p.is_null() {
            // A fiber leaves the list before its `Rest` goes, and may take
            // its first stack now ([`first_run`]).
            let rest = AtomicPtr::from_ptr(&raw mut (*p).rest);
            let sp = AtomicPtr::from_ptr(&raw mut (*p).sp).load(Ordering::Acquire).addr();
            let r = rest.load(Ordering::Acquire);
            f(
                (*p).id,
                if !r.is_null() {
                    (*r).parent
                } else if (*p).fresh {
                    sp
                } else {
                    0
                },
            );
            p = (*p).listed_next;
        }
    }
    LISTED_BUSY.store(false, Ordering::Release);
}

/// Call `f` with the stack of every fiber, as `mem` has them, and what else
/// its record holds, for a snapshot of the heap. Of one that runs it is not
/// known where its stack is in use: only the end is given.
pub(crate) fn each_stack(mem: &mut impl crate::heap::Memory, f: &mut dyn FnMut(crate::heap::Stack)) {
    use core::mem::offset_of;
    if !SEEN || INIT.load(Ordering::Acquire) != 2 {
        return;
    }
    let mut look = |mem: &mut dyn FnMut(usize) -> usize, p: usize, main: bool| {
        // The bytes of the word they are in.
        let mut byte = |off: usize| mem((p + off) & !7).to_ne_bytes()[(p + off) & 7];
        if byte(offset_of!(Fiber, done)) != 0 {
            return;
        }
        let (fresh, off_cpu) = (byte(offset_of!(Fiber, fresh)) != 0, byte(offset_of!(Fiber, off_cpu)) != 0);
        let more = [mem(p + offset_of!(Fiber, context)), if fresh { mem(p + offset_of!(Fiber, arg)) } else { 0 }];
        let mut s = crate::heap::Stack { sp: 0, high: 0, pc: 0, fp: 0, more, registers: 0 };
        #[cfg(windows)]
        {
            let _ = main;
            if off_cpu && !fresh {
                s.sp = mem(p + offset_of!(Fiber, sp));
                s.high = if s.sp != 0 { mem(crate::look::end_word(s.sp)) } else { 0 };
            } else if !fresh {
                // On a carrier, whose stack the system keeps the end of.
                let w = mem(p + offset_of!(Fiber, worker));
                if w != 0 && mem(w + offset_of!(Worker, current)) == p {
                    let thread = mem(w + offset_of!(Worker, thread));
                    s.high = mem(thread + 8);
                }
            }
            f(s);
            return;
        }
        #[cfg(not(windows))]
        let mut idle_sp = 0;
        #[cfg(not(windows))]
        if !fresh && !off_cpu {
            let w = mem(p + offset_of!(Fiber, worker));
            if w != 0 && mem(w + offset_of!(Worker, current)) == p {
                idle_sp = mem(w + offset_of!(Worker, idle_sp));
            }
        }
        #[cfg(not(windows))]
        if !fresh && (off_cpu || idle_sp != 0) {
            let sp = if idle_sp != 0 { idle_sp.next_multiple_of(8) } else { mem(p + offset_of!(Fiber, sp)) };
            let stack = mem(p + offset_of!(Fiber, stack));
            if sp != 0 && (main || (sp >= stack && sp < stack + STACK_SIZE)) {
                // What `switch` saved holds variables too.
                (s.sp, s.high) = (sp, (sp | (STACK_SIZE - 1)) + 1);
                s.fp = if idle_sp != 0 { 0 } else { mem(sp + FP_SLOT * 8) };
            }
        } else if !fresh {
            let stack = if main { MAIN_STACK.load(Ordering::Relaxed) } else { mem(p + offset_of!(Fiber, stack)) };
            s.high = stack + STACK_SIZE;
        }
        #[cfg(not(windows))]
        f(s);
    };
    let mut word = |a: usize| mem.word(a).unwrap_or(0);
    // SAFETY: addresses of statics, and of the first worker's fiber.
    unsafe {
        let workers = word((&raw const WORKERS) as usize);
        if main_seen() && workers != 0 && !(*WORKERS).own_stack {
            look(&mut word, workers + offset_of!(Worker, base), true);
        }
        let mut p = word((&raw const dovy_debug_fibers.head) as usize);
        while p != 0 {
            look(&mut word, p, false);
            p = word(p + offset_of!(Fiber, listed_next));
        }
    }
}

/// Call `f` with the cell of every `lazy let` that was computed, as `mem`
/// has them.
pub(crate) fn each_lazy(mem: &mut impl crate::heap::Memory, f: &mut dyn FnMut(usize)) {
    let mut o = mem.word((&raw const ONCES) as usize).unwrap_or(0);
    while o != 0 {
        f(mem.word(o + core::mem::offset_of!(Once, value)).unwrap_or(0));
        o = mem.word(o + core::mem::offset_of!(Once, next)).unwrap_or(0);
    }
}

/// Where `switch` saves the frame pointer, and how many words it pushes in
/// all, the return address included.
#[cfg(not(windows))]
const FP_SLOT: usize = if cfg!(target_arch = "aarch64") { 10 } else { 5 };
#[cfg(not(windows))]
const SAVED_WORDS: usize = if cfg!(target_arch = "aarch64") { arch::FRAME_WORDS } else { arch::FRAME_WORDS + 1 };

/// Call `f` on the pool of every worker.
pub(crate) fn each_pool(mut f: impl FnMut(*const crate::pool::Pool)) {
    // SAFETY: a live worker.
    each_worker(|w| f(unsafe { &raw const (*w).pool }));
}

/// Call `f` on the counters of every worker.
pub(crate) fn each_counters(mut f: impl FnMut(&[AtomicU64; crate::counters::N])) {
    // SAFETY: a live worker.
    each_worker(|w| f(unsafe { &(*w).counters }));
}

/// The scheduler's state now, for `runtime.stats()`.
pub(crate) struct SchedulerNow {
    pub carriers: usize,
    pub ready: usize,
    pub sleeping: usize,
    pub io_threads: usize,
    pub blocking: usize,
    pub fd_waiting: usize,
    pub stack_bytes: u64,
    /// The ready fibers of each carrier, the pool's first: the first 64.
    pub queues: [usize; 64],
}

pub(crate) fn scheduler_now() -> SchedulerNow {
    let mut s = SchedulerNow {
        carriers: 0,
        ready: 0,
        sleeping: 0,
        io_threads: 0,
        blocking: 0,
        fd_waiting: 0,
        stack_bytes: 0,
        queues: [0; 64],
    };
    let mut started = 0u64;
    let mut finished = 0u64;
    each_counters(|c| {
        started += c[C::FibersStarted as usize].load(Ordering::Relaxed);
        finished += c[C::FibersFinished as usize].load(Ordering::Relaxed);
    });
    if INIT.load(Ordering::Acquire) == 0 {
        return s;
    }
    lock();
    // SAFETY: `LOCK` is held, under which these change; a queue's length
    // is read without its own lock, as a hint.
    unsafe {
        s.carriers = STARTED.min(COUNT);
        for i in 0..COUNT {
            let n = core::ptr::read_volatile(&raw const (*WORKERS.add(i)).ready_len);
            s.ready += n;
            if i < s.queues.len() {
                s.queues[i] = n;
            }
        }
        // The replacements that run something, after the pool's.
        let mut at = s.carriers;
        for i in 0..SPARE_COUNT {
            if (*SPARES[i]).idle {
                continue;
            }
            let n = core::ptr::read_volatile(&raw const (*SPARES[i]).ready_len);
            s.ready += n;
            if at < s.queues.len() {
                s.queues[at] = n;
            }
            at += 1;
        }
        s.carriers = at;
        s.sleeping = SLEEPING;
        s.io_threads = IO_THREADS;
        s.blocking = IO_PENDING;
        s.fd_waiting = (fd_waiting() as isize).max(0) as usize;
    }
    unlock();
    // SAFETY: a racy read of a count, as a hint.
    let kept = unsafe { core::ptr::read_volatile(&raw const KEPT_COUNT) } as u64;
    s.stack_bytes = (started.saturating_sub(finished) + kept) * STACK_SIZE as u64;
    s
}

/// Add `site` to the current fiber's error return trace, which an `Err`
/// made (`start`) begins again (chapter 9.3).
pub(crate) fn err_site(site: *const u8, start: bool) {
    if worker().is_null() {
        return;
    }
    let f = current();
    if f.is_null() {
        return;
    }
    // SAFETY: the running fiber; only it touches its trace.
    unsafe {
        if start {
            (*(*f).rest).err_count = 0;
        }
        let n = (*(*f).rest).err_count as usize;
        if n < ERR_SITES {
            (*(*f).rest).err_sites[n] = site;
        }
        (*(*f).rest).err_count = (*(*f).rest).err_count.saturating_add(1);
    }
}

/// The current fiber's error return trace: its sites kept, and how many
/// it had.
pub(crate) fn err_sites() -> ([*const u8; ERR_SITES], usize) {
    let none = ([core::ptr::null(); ERR_SITES], 0);
    if worker().is_null() {
        return none;
    }
    let f = current();
    if f.is_null() {
        return none;
    }
    // SAFETY: as in `err_site`.
    unsafe { ((*(*f).rest).err_sites, (*(*f).rest).err_count as usize) }
}

/// The status of the current fiber's last file operation.
pub fn fs_status() -> i64 {
    // SAFETY: as in `set_fs_status`.
    unsafe { (*(*current()).rest).fs_status }
}

/// `outside` says the call may wait for something outside the program, for
/// as long as it takes (see [`ClockGroup`]).
pub fn offload(run: fn(*mut u8), arg: *mut u8, outside: bool) {
    let since = sys::now();
    let held = hold_groups(outside);
    offload_now(run, arg);
    if let Some(held) = held {
        held.release();
    }
    crate::counters::count(C::BlockingCalls);
    crate::counters::add(C::BlockingNanos, sys::now().saturating_sub(since));
}

/// How long the syncs of files take, in nanoseconds: a mean in which each
/// counts for an eighth, and a guess before the first.
static SYNC_TOOK: AtomicU64 = AtomicU64::new(4 * SYNC_BRIEF);

/// Syncs that take less than this run in place ([`offload_sync`]).
const SYNC_BRIEF: u64 = 200_000;

/// How many syncs still go to an I/O thread since one in place let a fiber
/// or a socket wait.
static SYNCS_AWAY: AtomicU32 = AtomicU32::new(0);

/// How many do each time.
const SYNCS_KEPT_AWAY: u32 = 64;

/// Note how long the sync of a file took.
pub fn sync_took(nanos: u64) {
    let mean = SYNC_TOOK.load(Ordering::Relaxed);
    SYNC_TOOK.store(mean - mean / 8 + nanos / 8, Ordering::Relaxed);
}

/// [`offload`] for the sync of a file. Some disks end one in the time it
/// takes to wake an I/O thread and be woken by it. While the last ones did,
/// and nothing else comes for this carrier meanwhile, as in a server with
/// one client at work, the call runs on it. It
/// counts as a foreign call meanwhile, so that another carrier takes over
/// the fibers that become ready here if it runs long after all.
pub fn offload_sync(run: fn(*mut u8), arg: *mut u8) {
    let w = worker();
    // SAFETY: this thread's worker and its running fiber; the length of the
    // queue is a hint.
    unsafe {
        if outside_pool(w)
            || SYNC_TOOK.load(Ordering::Relaxed) >= SYNC_BRIEF
            || core::ptr::read_volatile(&raw const (*w).ready_len) > 0
            || (*w).ffi_depth > 0
            || (*w).in_job
            || (*(*w).current).stack.is_null()
        {
            return offload(run, arg, false);
        }
        let away = SYNCS_AWAY.load(Ordering::Relaxed);
        if away > 0 {
            SYNCS_AWAY.store(away - 1, Ordering::Relaxed);
            return offload(run, arg, false);
        }
        let since = sys::now();
        let here = 0u8;
        (&raw mut (*w).ffi_sp).write_volatile(&raw const here as usize);
        (*(*(*w).current).rest).foreign += 1;
        (*w).ffi_depth += 1;
        (*w).ffi_since = sys::ticks();
        run(arg);
        (*(*(*w).current).rest).foreign -= 1;
        (*w).ffi_depth -= 1;
        crate::counters::count(C::BlockingCalls);
        crate::counters::add(C::BlockingNanos, sys::now().saturating_sub(since));
        let mut waited = core::ptr::read_volatile(&raw const (*w).ready_len) > 0;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if !waited && POLLER >= 0 {
            waited = look_at_parts(w, true);
        }
        if waited {
            SYNCS_AWAY.store(SYNCS_KEPT_AWAY, Ordering::Relaxed);
        }
    }
}

fn offload_now(run: fn(*mut u8), arg: *mut u8) {
    let me = current();
    let mut job = Job { run, arg, fiber: me, next: null_mut() };
    lock();
    // SAFETY: `LOCK` is held; `job` outlives the park, as the fiber resumes
    // only once an I/O thread is done with it.
    unsafe {
        let j = &raw mut job;
        if IO_TAIL.is_null() {
            IO_HEAD = j;
        } else {
            (*IO_TAIL).next = j;
        }
        IO_TAIL = j;
        IO_PENDING += 1;
        IO_QUEUED += 1;
        // A thread for every call that waits: a call may only end once
        // another one runs (a write to a program's input, while that
        // program waits for its output to be read), so a call is never
        // left behind one that blocks. An idle thread stays counted until
        // it wakes, hence the comparison with the whole queue.
        if IO_QUEUED > IO_IDLE + IO_STARTING && IO_THREADS < IO_MAX && sys::thread_spawn(io_main, null_mut()) {
            IO_THREADS += 1;
            IO_STARTING += 1;
        }
        if IO_IDLE > 0 {
            signal_later(IO_COND);
        } else if IO_THREADS == 0 {
            // No thread at all: run it here, blocking the worker.
            IO_HEAD = null_mut();
            IO_TAIL = null_mut();
            IO_PENDING -= 1;
            IO_QUEUED -= 1;
            unlock();
            run(arg);
            return;
        }
    }
    park_locked();
}

/// An I/O thread: it runs queued blocking calls and wakes their fibers.
fn io_main(_: *mut u8) {
    lock();
    // SAFETY: the queue and counts change only with `LOCK` held.
    unsafe {
        IO_STARTING -= 1;
        loop {
            let j = IO_HEAD;
            if j.is_null() {
                if SIGNALS_LEN.0 > 0 {
                    // The carrier woken wants `LOCK` first of all.
                    unlock();
                    lock();
                    continue;
                }
                IO_IDLE += 1;
                stats::releasing();
                sys::cond_wait(IO_COND, LOCK, None);
                stats::acquired(stats::taking(line!()));
                IO_IDLE -= 1;
                continue;
            }
            IO_HEAD = (*j).next;
            if IO_HEAD.is_null() {
                IO_TAIL = null_mut();
            }
            IO_QUEUED -= 1;
            let (run, arg, fiber) = ((*j).run, (*j).arg, (*j).fiber);
            unlock();
            run(arg);
            lock();
            IO_PENDING -= 1;
            make_ready(fiber);
        }
    }
}

// ------------------------------------------------------------ readiness
//
// Sockets are non-blocking. A fiber whose operation would block waits for
// its descriptor here: one poller thread waits in the system's readiness
// interface (kqueue or epoll, see `net::poll`) for every descriptor and
// makes the waiting fibers ready, so a waiting fiber holds no thread.
// Readiness is edge-triggered: each edge is counted on its descriptor, and
// a fiber waits only if none came since it tried, so that none is lost
// between an operation that would block and the wait.

/// What waits on a descriptor, and how often readiness came.
/// Several fibers may wait to read, or to write: lists, through the fibers'
/// `next`, which readiness wakes whole, since it is told once. Those that
/// find nothing left wait again. Each remembers how many times readiness
/// had come when it last tried ([`Waits`]), and does not park if it came
/// again since: one fiber cannot use up what another has not seen.
/// `generation` counts the sockets the descriptor has been: the package
/// holds a socket as its descriptor and generation, so a socket closed
/// twice, or used after it was closed, is found closed rather than taken
/// for the next socket the system gives the same descriptor.
///
/// The two lists change under `busy`, a lock of this socket alone, which
/// may be taken with `LOCK` held and not the other way round; the rest is
/// atomic. So neither an operation nor a wait takes a lock every carrier
/// wants. Each is on a cache line of its own, as neighbours belong to other
/// carriers.
#[repr(align(128))]
struct FdWait {
    reader: *mut Fiber,
    writer: *mut Fiber,
    /// Guards the lists, and what the fibers in them say of their wait.
    busy: AtomicBool,
    /// How many times it became readable, and writable. Only the poller's
    /// events change them, under `busy`.
    edges: [AtomicU32; 2],
    /// One more than `edges[0]` was when a read took all there was: while
    /// it still is, the next read waits before it asks the system
    /// ([`read_all`]).
    dry_at: AtomicU64,
    /// The other side ended its half, or the connection failed: a read says
    /// so at once, whatever came.
    ended: AtomicBool,
    /// The generation, with `SHUT` while the descriptor is no open socket.
    state: AtomicU32,
    /// The system tells of it ([`add_to_part`]). Set under `LOCK`.
    watched: AtomicBool,
    /// One more than the number of the carrier that chose it for its part,
    /// or 0.
    home: AtomicU32,
}

/// In `FdWait::state`: not open. A generation has the bits below it.
const SHUT: u32 = 1 << 31;

impl FdWait {
    const fn new() -> FdWait {
        FdWait {
            reader: null_mut(),
            writer: null_mut(),
            busy: AtomicBool::new(false),
            edges: [const { AtomicU32::new(0) }; 2],
            dry_at: AtomicU64::new(0),
            ended: AtomicBool::new(false),
            state: AtomicU32::new(SHUT),
            watched: AtomicBool::new(false),
            home: AtomicU32::new(0),
        }
    }

    /// How many times it became readable, and writable, so far.
    fn seen(&self) -> [u32; 2] {
        [self.edges[0].load(Ordering::SeqCst), self.edges[1].load(Ordering::SeqCst)]
    }
}

/// The states, by descriptor, in parts that never move once made: the
/// first for the descriptors below `FD_FIRST`, each next one as long as all
/// before it.
static FDS: [AtomicPtr<FdWait>; 27] = [const { AtomicPtr::new(null_mut()) }; 27];
const FD_FIRST: usize = 64;
/// The poller's handle, once started; -1 before.
static mut POLLER: i64 = -1;

/// With more than one carrier each has a part of the sockets, an `epoll` of
/// its own: a busy carrier looks at its own first, so that a connection's
/// fiber and what it works on stay in one processor's cache. The poller's
/// `epoll` holds the parts, and says which of them has something.
#[cfg(any(target_os = "linux", target_os = "android"))]
const FD_PARTS: usize = 64;
#[cfg(any(target_os = "linux", target_os = "android"))]
static FD_PART: [AtomicI64; FD_PARTS] = [const { AtomicI64::new(-1) }; FD_PARTS];

/// Among how many the sockets are shared out: as many as there are carriers
/// when the first comes, and always so many from then on.
#[cfg(any(target_os = "linux", target_os = "android"))]
static FD_PARTS_MADE: AtomicUsize = AtomicUsize::new(0);

/// Whether the carrier of a part looked at it since the napping poller asked
/// last: such a part is left to it, by the poller and by the others.
#[cfg(any(target_os = "linux", target_os = "android"))]
static FD_LOOKED: [Apart<AtomicBool>; FD_PARTS] = [const { Apart(AtomicBool::new(false)) }; FD_PARTS];

/// How many of another carrier's sockets one with nothing to do takes at
/// once: that carrier may be back for the rest in a moment.
#[cfg(any(target_os = "linux", target_os = "android"))]
const FD_PART_TAKEN: usize = 8;

/// Once in so many looks a carrier begins with the others' sockets: one of
/// them may be busy for long, while this one always finds something.
#[cfg(any(target_os = "linux", target_os = "android"))]
const FD_LOOKS: u32 = 32;

/// The connections that carriers chose for their part ([`go_home`]).
#[cfg(any(target_os = "linux", target_os = "android"))]
static FD_HOMES: [Apart<AtomicUsize>; FD_PARTS] = [const { Apart(AtomicUsize::new(0)) }; FD_PARTS];

/// How many more connections than the least loaded carrier one may have
/// before it gives a new one away. One that comes when there are few is
/// served where it was accepted, with no other thread woken for it.
#[cfg(any(target_os = "linux", target_os = "android"))]
const FD_HOMES_MORE: usize = 2;

/// Watch `fd`, whose state is `slot`, from now on: in the part a carrier
/// chose for it, or the one it falls to. False if the system refuses.
/// `LOCK` held.
///
/// Only as a fiber first waits for it: a connection whose one request is
/// there when it is accepted, and which ends with the answer, is never
/// watched. What came before is told at once, as an edge.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn add_to_part(fd: usize, slot: &FdWait) -> bool {
    use crate::net::poll;
    // SAFETY: `LOCK` is held.
    let (top, parts) = unsafe {
        if FD_PARTS_MADE.load(Ordering::Relaxed) == 0 {
            FD_PARTS_MADE.store(COUNT.clamp(1, FD_PARTS), Ordering::Release);
        }
        (POLLER, FD_PARTS_MADE.load(Ordering::Relaxed))
    };
    if parts < 2 {
        return poll::add(top, fd);
    }
    let at = match slot.home.load(Ordering::Relaxed) {
        0 => fd % parts,
        home => home as usize - 1,
    };
    let part = &FD_PART[at];
    let mut handle = part.load(Ordering::Relaxed);
    if handle < 0 {
        handle = poll::create();
        if handle < 0 || !poll::add_part(top, handle, at) {
            // As if there were no parts.
            return poll::add(top, fd);
        }
        part.store(handle, Ordering::Release);
    }
    poll::add(handle, fd)
}

/// What is ready now, of the part of the carrier `w` first and then, when
/// `others`, of the first other that has something: the fibers that wait
/// for it run on `w`. Whether there was something. Without `LOCK`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn look_at_parts(w: *mut Worker, others: bool) -> bool {
    use crate::net::poll;
    let mut events = [(0usize, false, false); 64];
    // SAFETY: this thread's worker; `WORKERS` and `POLLER` stay once sockets
    // are watched.
    let (own, top, begins) = unsafe {
        (*w).looks = (*w).looks.wrapping_add(1);
        let at = (w as usize).wrapping_sub(WORKERS as usize) / core::mem::size_of::<Worker>();
        (at, POLLER, (*w).looks % FD_LOOKS == 0)
    };
    let parts = FD_PARTS_MADE.load(Ordering::Acquire);
    if parts < 2 {
        let n = poll::wait_now(top, &mut events);
        if n > 0 {
            deliver_to(&events[..n], w);
        }
        return n > 0;
    }
    // A carrier beyond the parts, one that stands in for another, has none.
    let has_own = own < parts;
    let first = if has_own { own } else { 0 };
    for i in 0..parts {
        let at = (first + i + usize::from(begins)) % parts;
        let is_own = has_own && at == own;
        if !is_own && !others && !begins {
            return false;
        }
        let handle = FD_PART[at].load(Ordering::Acquire);
        if handle < 0 {
            continue;
        }
        let looked = &FD_LOOKED[at].0;
        if is_own {
            // Written only when it changes: the poller takes it back once a
            // nap.
            if !looked.load(Ordering::Relaxed) {
                looked.store(true, Ordering::Relaxed);
            }
        } else if begins && i == 0 && looked.load(Ordering::Relaxed) {
            continue;
        }
        let most = if is_own { events.len() } else { FD_PART_TAKEN };
        let n = poll::wait_now(handle, &mut events[..most]);
        if n > 0 {
            deliver_to(&events[..n], w);
            return true;
        }
    }
    false
}

/// Choose the carrier that serves the connection `handle` from now on, and
/// go on there: this one, unless it has more than another. Called as a
/// fiber begins to serve a connection, so that all it takes memory for lies
/// with that carrier's other connections, not between those of another one,
/// where each core would wait for lines that the other writes.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn go_home(handle: i64) {
    let w = worker();
    let parts = FD_PARTS_MADE.load(Ordering::Acquire);
    if parts < 2 || handle < 0 || outside_pool(w) {
        return;
    }
    let own = carrier_number();
    let Some(slot) = open_slot(handle) else { return };
    // SAFETY: a state of the table, which is never freed.
    let slot = unsafe { &*slot };
    if own >= parts || slot.home.load(Ordering::Relaxed) != 0 || slot.watched.load(Ordering::Relaxed) {
        return;
    }
    let choose = |part: usize| {
        slot.home.store(part as u32 + 1, Ordering::Relaxed);
        FD_HOMES[part].0.fetch_add(1, Ordering::Relaxed);
    };
    let has = |part: usize| FD_HOMES[part].0.load(Ordering::Relaxed);
    let part = (0..parts).min_by_key(|p| has(*p)).unwrap_or(own);
    let least = has(part);
    // SAFETY: this thread's worker and the fiber it runs; `WORKERS` stays,
    // and what is read of the other worker is a hint.
    unsafe {
        let me = (*w).current;
        let to = WORKERS.add(part);
        if to == w
            || has(own) <= least + FD_HOMES_MORE
            || part >= core::ptr::read_volatile(&raw const STARTED)
            || shunned(to)
            || (*to).pinned
            || !(*w).sim.is_null()
            || (*w).in_job
            || (*me).stack.is_null()
            || (*(*me).rest).pins > 0
            || (*(*me).rest).foreign > 0
            || crate::epoch::inside()
        {
            choose(own);
            return;
        }
        choose(part);
        lock();
        (*(*me).rest).moving = to;
    }
    park_locked();
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn go_home(_handle: i64) {}

/// Whether the Windows poller was woken since it last listed the sockets
/// fibers wait on. Set and cleared under `LOCK`.
#[cfg(windows)]
static POLL_ASKED: AtomicBool = AtomicBool::new(false);

/// The part of the table `fd` is in, where in it, and how long it is.
fn fd_place(fd: usize) -> (usize, usize, usize) {
    if fd < FD_FIRST {
        return (0, fd, FD_FIRST);
    }
    let from = 1usize << fd.ilog2();
    ((from / FD_FIRST).ilog2() as usize + 1, fd - from, from)
}

/// The state of `fd`, or null when no socket had it yet.
fn fd_at(fd: usize) -> *mut FdWait {
    let (part, at, _) = fd_place(fd);
    let Some(table) = FDS.get(part) else { return null_mut() };
    let table = table.load(Ordering::Acquire);
    // SAFETY: a part made has room for every descriptor in it.
    if table.is_null() { table } else { unsafe { table.add(at) } }
}

/// The state of `fd`, its part of the table made if need be. `LOCK` held.
fn fd_slot(fd: usize) -> *mut FdWait {
    let known = fd_at(fd);
    if !known.is_null() {
        return known;
    }
    let (part, at, len) = fd_place(fd);
    // Room for one more, to begin at a whole cache line; never freed.
    let room = crate::raw_alloc((len + 1) * core::mem::size_of::<FdWait>());
    // SAFETY: the memory just taken has room for `len` states from there.
    unsafe {
        let table = room.add(room.align_offset(align_of::<FdWait>())).cast::<FdWait>();
        for i in 0..len {
            table.add(i).write(FdWait::new());
        }
        FDS[part].store(table, Ordering::Release);
        table.add(at)
    }
}

/// `f` was taken out of a socket's list: who did so makes it ready.
///
/// # Safety
/// The lock of the socket's state is held; `f` was in one of its lists.
unsafe fn off_fd(f: *mut Fiber) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        (*f).parked = Park::None;
        (*f).on_fd.store(false, Ordering::SeqCst);
    }
    fd_waits().fetch_sub(1, Ordering::SeqCst);
}

/// Take every fiber out of the list at `waiters`: the first, the others
/// through `next`. Only the caller reaches them then, and makes each ready
/// ([`wake_taken`]).
///
/// # Safety
/// `waiters` is a list of the table's, whose lock is held.
unsafe fn take_waiters(waiters: *mut *mut Fiber) -> *mut Fiber {
    // SAFETY: guaranteed by the caller; a parked fiber lives.
    unsafe {
        let first = core::mem::replace(&mut *waiters, null_mut());
        let mut f = first;
        while !f.is_null() {
            off_fd(f);
            f = (*f).next;
        }
        first
    }
}

/// Make the fibers that [`take_waiters`] gave ready, on the carrier `here`
/// when it is not null and they can move. `locked` as for [`ready`].
///
/// # Safety
/// `f` is what `take_waiters` gave; `here` is null or this thread's worker.
unsafe fn wake_taken(mut f: *mut Fiber, here: *mut Worker, locked: bool) {
    // SAFETY: guaranteed by the caller; nobody else reaches the fibers.
    unsafe {
        while !f.is_null() {
            let next = core::mem::replace(&mut (*f).next, null_mut());
            if !here.is_null() && !(*here).pinned && !(*(*f).worker).pinned && (*f).worker != here && can_move(f) {
                (*f).worker = here;
            }
            ready(f, locked);
            f = next;
        }
    }
}

/// The state of the open socket `handle`, or `None` once it is closed.
/// Without `LOCK` it may close at any time after.
fn open_slot(handle: i64) -> Option<*mut FdWait> {
    if handle < 0 {
        return None;
    }
    let (fd, generation) = split_handle(handle);
    let slot = fd_at(fd);
    // SAFETY: a state of the table, which is never freed.
    (!slot.is_null() && unsafe { (*slot).state.load(Ordering::SeqCst) } == generation).then_some(slot)
}

/// The descriptor and generation of a socket handle.
fn split_handle(handle: i64) -> (usize, u32) {
    ((handle & 0xFFFF_FFFF) as usize, (handle >> 32) as u32)
}

/// Start watching `fd`, a non-blocking descriptor just made: the handle
/// the package keeps for it, or -1 if the system refuses.
pub fn watch_fd(fd: usize) -> i64 {
    lock();
    // SAFETY: `LOCK` is held.
    unsafe {
        if POLLER < 0 {
            let p = crate::net::poll::create();
            if p < 0 || !sys::thread_spawn(poller_main, p as usize as *mut u8) {
                unlock();
                return -1;
            }
            POLLER = p;
            #[cfg(target_os = "linux")]
            crate::net::poll::add_poke(p);
        }
        let slot = fd_slot(fd);
        let generation = (*slot).state.load(Ordering::Relaxed).wrapping_add(1) & !SHUT;
        // No operation is under way on it: the one before it was closed
        // with none left ([`unused_fd`]).
        (*slot).edges[0].store(0, Ordering::Relaxed);
        (*slot).edges[1].store(0, Ordering::Relaxed);
        (*slot).dry_at.store(0, Ordering::Relaxed);
        (*slot).ended.store(false, Ordering::Relaxed);
        (*slot).state.store(generation, Ordering::SeqCst);
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let ok = {
            // As a fiber waits for it.
            (*slot).watched.store(false, Ordering::SeqCst);
            true
        };
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let ok = crate::net::poll::add(POLLER, fd);
        unlock();
        if ok { (i64::from(generation) << 32) | fd as i64 } else { -1 }
    }
}

/// The operations under way on the descriptors of each remainder, alone on
/// its cache line ([`Waits`]).
#[repr(align(128))]
struct Users(AtomicUsize);

const USERS: usize = 128;
static FD_USERS: [Users; USERS] = [const { Users(AtomicUsize::new(0)) }; USERS];

fn users_of(handle: i64) -> &'static AtomicUsize {
    &FD_USERS[split_handle(handle).0 / if cfg!(windows) { 4 } else { 1 } % USERS].0
}

/// An operation on a socket: its handle, and how many times it had become
/// readable and writable before the operation was last tried.
///
/// While one is there and does not wait, the descriptor stays open
/// ([`unused_fd`]): closed under it, its number could already be another
/// connection's, whose bytes the operation would take.
pub struct Waits {
    handle: i64,
    seen: [u32; 2],
    /// Nothing has come since a read took all there was.
    pub dry: bool,
}

impl Waits {
    /// For the socket `handle`, just made.
    pub fn new(handle: i64) -> Waits {
        users_of(handle).fetch_add(1, Ordering::SeqCst);
        Waits { handle, seen: [0; 2], dry: false }
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        users_of(self.handle).fetch_sub(1, Ordering::SeqCst);
    }
}

/// Wait until no operation uses the descriptor of `handle`, which
/// [`forget_fd`] marked closed: those that come later find it closed, and
/// none under way blocks. The caller has no [`Waits`].
pub fn unused_fd(handle: i64) {
    let mut turns = 0u32;
    while users_of(handle).load(Ordering::SeqCst) != 0 {
        turns += 1;
        if turns.is_multiple_of(64) {
            sys::yield_thread();
        } else {
            core::hint::spin_loop();
        }
    }
}

/// The descriptor of a socket handle, or `None` once it is closed.
pub fn fd_of(handle: i64) -> Option<(usize, Waits)> {
    // Counted before the look: a close marks the socket, then counts.
    let mut waits = Waits::new(handle);
    // SAFETY: a state of the table, which is never freed.
    let slot = unsafe { &*open_slot(handle)? };
    waits.seen = slot.seen();
    waits.dry = slot.dry_at.load(Ordering::SeqCst) == u64::from(waits.seen[0]) + 1;
    Some((split_handle(handle).0, waits))
}

/// The system gave less than a read had room for: all there was. Unless
/// something came since the read was tried, the next one need not ask
/// before the socket says that it is readable again, which saves a server
/// a system call for each request. Only where the poller tells when the
/// other side has ended, as `epoll` does.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn read_all(waits: &Waits) {
    if let Some(slot) = open_slot(waits.handle) {
        // SAFETY: a state of the table, which is never freed.
        let slot = unsafe { &*slot };
        // An event that comes meanwhile counts one more in `edges`, so what
        // is written here says nothing then.
        if !slot.ended.load(Ordering::SeqCst) {
            slot.dry_at.store(u64::from(waits.seen[0]) + 1, Ordering::SeqCst);
        }
    }
}

/// In an event of the poller, with the descriptor: the other side ended its
/// half, or the connection failed.
pub const ENDED: usize = 1 << (usize::BITS - 2);

/// Stop watching the socket before its descriptor is closed: fibers still
/// waiting on it wake, and find it closed. False if it was closed already.
pub fn forget_fd(handle: i64) -> bool {
    lock();
    let Some(slot) = open_slot(handle) else {
        unlock();
        return false;
    };
    // SAFETY: `LOCK` is held.
    unsafe {
        short_lock(&(*slot).busy);
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let home @ 1.. = (*slot).home.swap(0, Ordering::Relaxed) {
            FD_HOMES[home as usize - 1].0.fetch_sub(1, Ordering::Relaxed);
        }
        // Shut first: who comes to wait finds it closed.
        (*slot).state.fetch_or(SHUT, Ordering::SeqCst);
        let readers = take_waiters(&raw mut (*slot).reader);
        let writers = take_waiters(&raw mut (*slot).writer);
        (*slot).busy.store(false, Ordering::Release);
        wake_taken(readers, null_mut(), true);
        wake_taken(writers, null_mut(), true);
    }
    unlock();
    true
}

/// How a wait for a descriptor ended.
#[derive(PartialEq, Eq)]
pub enum FdReady {
    Ready,
    /// The fiber was cancelled; it fails at its next check.
    Cancelled,
    /// Another fiber closed the socket meanwhile.
    Closed,
}

/// Wait until the socket of `waits` is readable, or writable when `write`,
/// unless it became so since the operation was last tried.
pub fn wait_fd(waits: &mut Waits, write: bool) -> FdReady {
    let handle = waits.handle;
    let way = usize::from(write);
    let me = current();
    let w = worker();
    // SAFETY: this thread's worker.
    let locked = cfg!(windows)
        || outside_pool(w)
        || unsafe { !(*w).sim.is_null() }
        || GROUPS.load(Ordering::Relaxed)
        || crate::record::on();
    if locked {
        lock();
    }
    let give_up = |result| {
        if locked {
            unlock();
        }
        result
    };
    let Some(slot) = open_slot(handle) else { return give_up(FdReady::Closed) };
    #[cfg(any(target_os = "linux", target_os = "android"))]
    // SAFETY: a state of the table; the operation under way keeps the
    // descriptor open ([`unused_fd`]).
    unsafe {
        if !(*slot).watched.load(Ordering::SeqCst) {
            if !locked {
                lock();
            }
            let ok = (*slot).watched.load(Ordering::SeqCst) || add_to_part(split_handle(handle).0, &*slot);
            (*slot).watched.store(ok, Ordering::SeqCst);
            if !locked {
                unlock();
            }
            if !ok {
                // Nobody could wake it.
                return give_up(FdReady::Closed);
            }
        }
    }
    // SAFETY: `me` is running, in no queue; a state of the table is never
    // freed, and its lists change under its lock, held from here.
    let refused = unsafe {
        short_lock(&(*slot).busy);
        let edges = (*slot).edges[way].load(Ordering::SeqCst);
        // `cancel` is written before who cancels looks at `on_fd`.
        let cancel = AtomicU64::from_ptr(&raw mut (*me).cancel);
        let cancelled = || cancel.load(Ordering::SeqCst) != 0;
        let refused = if cancelled() {
            Some(FdReady::Cancelled)
        } else if open_slot(handle).is_none() {
            Some(FdReady::Closed)
        } else if edges != waits.seen[way] {
            waits.seen[way] = edges;
            Some(FdReady::Ready)
        } else {
            let list = if write { &raw mut (*slot).writer } else { &raw mut (*slot).reader };
            append(list, me);
            (*me).parked = Park::Io(split_handle(handle).0, write);
            fd_waits().fetch_add(1, Ordering::SeqCst);
            (*me).on_fd.store(true, Ordering::SeqCst);
            if cancelled() {
                // Since the first look: who cancels it may not have seen
                // `on_fd`, and is kept out by the lock if it has.
                let mut link = list;
                while *link != me {
                    link = &raw mut (**link).next;
                }
                *link = null_mut();
                off_fd(me);
                Some(FdReady::Cancelled)
            } else {
                None
            }
        };
        (*slot).busy.store(false, Ordering::Release);
        refused
    };
    if let Some(refused) = refused {
        return give_up(refused);
    }
    // The Windows poller asks only about the sockets fibers wait on: it
    // looks again once a round, however many fibers start waiting in it. A
    // wake for each was a system call under `LOCK` for every socket wait,
    // which kept the other carriers waiting for `LOCK`.
    #[cfg(windows)]
    // SAFETY: `LOCK` is held on Windows.
    unsafe {
        if !POLL_ASKED.swap(true, Ordering::AcqRel) {
            crate::net::poll::wake(POLLER);
        }
    }
    // A fiber that waits does not use the descriptor.
    users_of(handle).fetch_sub(1, Ordering::SeqCst);
    // Before the park counts the fiber out.
    let held = hold_groups(true);
    if locked {
        park_locked();
    } else {
        park_free();
    }
    if let Some(held) = held {
        held.release();
    }
    users_of(handle).fetch_add(1, Ordering::SeqCst);
    // SAFETY: the running fiber, which who woke it made ready;
    // a cancellation that comes only now is found at the next wait, as one
    // that comes just after. A state of the table is never freed.
    let result = unsafe {
        if core::ptr::read_volatile(&raw const (*me).cancel) != 0 {
            FdReady::Cancelled
        } else if let Some(slot) = open_slot(handle) {
            waits.seen[way] = (*slot).edges[way].load(Ordering::SeqCst);
            FdReady::Ready
        } else {
            FdReady::Closed
        }
    };
    crate::counters::count(C::ReactorWakeups);
    result
}

/// While every carrier of the pool runs fibers the poller lets them look at
/// the sockets themselves, each as it runs out of ready fibers: a thread
/// woken for each request of a busy server only takes its turn from the
/// carrier that could answer it. It looks every `NAP_NANOS` meanwhile, for
/// carriers that do not run out, and is back on the sockets as soon as a
/// carrier goes to sleep. Guarded by `LOCK`, as the two that follow.
#[cfg(any(target_os = "linux", target_os = "android"))]
static mut POLLER_NAPS: bool = false;
#[cfg(any(target_os = "linux", target_os = "android"))]
static mut NAP_COND: *mut u8 = null_mut();
/// How many times a carrier went to sleep.
#[cfg(any(target_os = "linux", target_os = "android"))]
static mut WENT_IDLE: u64 = 0;
#[cfg(any(target_os = "linux", target_os = "android"))]
const NAP_NANOS: u64 = 1_000_000;
/// It naps after this many looks that found something without a carrier
/// going to sleep in between.
#[cfg(any(target_os = "linux", target_os = "android"))]
const NAP_AFTER: u32 = 8;

/// The carrier `w` has nothing to run: true when the poller naps and there
/// was something on the sockets, whose fibers are ready now. `LOCK` held.
///
/// # Safety
/// `w` is this thread's worker.
#[cfg(any(target_os = "linux", target_os = "android"))]
unsafe fn poll_for_poller(w: *mut Worker, others: bool) -> bool {
    // SAFETY: `LOCK` is held, and guards what is read here.
    unsafe {
        if !POLLER_NAPS || (*w).pinned || !(*w).sim.is_null() || under_foreign(w) {
            return false;
        }
        unlock();
        let found = look_at_parts(w, others);
        lock();
        found
    }
}

/// The idle carrier that sleeps at the sockets, if one does: what comes
/// wakes the thread that answers it. With the poller between, each time a
/// server had nothing to do for a moment took two more switches of
/// threads, and on one processor the poller's turn came before the
/// server's. While there is one the poller sleeps; when it leaves, the
/// poller looks once in `NAP_NANOS`, until a carrier watches again or all
/// sleep otherwise. Guarded by `LOCK`.
#[cfg(target_os = "linux")]
static mut WATCHER: *mut Worker = null_mut();
/// How many times a carrier stopped watching. Guarded by `LOCK`.
#[cfg(target_os = "linux")]
static mut WATCHES: u64 = 0;
/// The poller sleeps with no end, as a carrier watches for long. Guarded
/// by `LOCK`.
#[cfg(target_os = "linux")]
static mut POLLER_SLEEPS: bool = false;
/// It looks once in a slice only, as every carrier runs. Guarded by `LOCK`.
#[cfg(target_os = "linux")]
static mut POLLER_SLOW: bool = false;
/// Signalled to wake the carrier that watches: no condition, its address
/// only.
#[cfg(target_os = "linux")]
static AT_SOCKETS: u8 = 0;

/// Whether the carrier `w`, about to sleep, does so at the sockets; `timed`
/// when it must wake by itself. `LOCK` held.
#[cfg(target_os = "linux")]
fn may_watch(w: *mut Worker, timed: bool) -> bool {
    // SAFETY: `LOCK` is held; `w` is this thread's worker.
    unsafe {
        POLLER >= 0
            && WATCHER.is_null()
            && !(*w).pinned
            && !(*w).spare
            && (*w).sim.is_null()
            && !under_foreign(w)
            && fd_waiting() > 0
            && !GROUPS.load(Ordering::Relaxed)
            && !crate::record::on()
            && crate::net::poll::can_watch(timed)
    }
}

/// Sleep at the sockets until something comes on one, another thread wakes
/// `w`, or `timeout` nanoseconds are over; what came is delivered, and its
/// fibers run here. `w` is marked idle and counted out. `LOCK` held, and
/// again on return.
///
/// # Safety
/// `w` is this thread's worker, and [`may_watch`] said yes.
#[cfg(target_os = "linux")]
unsafe fn watch_sockets(w: *mut Worker, timeout: Option<u64>) {
    // SAFETY: `LOCK` is held but where it is let go.
    unsafe {
        WATCHER = w;
        let top = POLLER;
        unlock();
        let mut events = [(0usize, false, false); 64];
        let n = crate::net::poll::watch(top, &mut events, timeout);
        lock();
        WATCHER = null_mut();
        WATCHES = WATCHES.wrapping_add(1);
        if POLLER_SLEEPS || (POLLER_SLOW && RUNNING + usize::from((*w).idle) < STARTED) {
            // It looks again in a moment, for a carrier sleeps elsewhere
            // while this one is busy.
            POLLER_SLEEPS = false;
            POLLER_SLOW = false;
            signal_later(NAP_COND);
        }
        if n == 0 {
            return;
        }
        if (*w).idle {
            (*w).idle = false;
            *running(w) += 1;
        }
        let own = (w as usize).wrapping_sub(WORKERS as usize) / core::mem::size_of::<Worker>();
        let own_came = events[..n].iter().any(|e| crate::net::poll::part_of(e.0) == Some(own));
        let mut taken = None;
        for event in &events[..n] {
            let Some(part) = crate::net::poll::part_of(event.0) else { continue };
            if taken.is_none() && (part == own || !own_came) {
                taken = Some(part);
            } else if part < STARTED {
                // Its own carrier takes it, woken if it sleeps.
                let other = WORKERS.add(part);
                if (*other).idle && !under_foreign(other) {
                    wake(other);
                }
            }
        }
        unlock();
        for event in &events[..n] {
            if crate::net::poll::part_of(event.0).is_none() {
                deliver_to(core::slice::from_ref(event), w);
            }
        }
        if let Some(part) = taken {
            let mut ready = [(0usize, false, false); 64];
            let most = if part == own { ready.len() } else { FD_PART_TAKEN };
            let m = crate::net::poll::wait_now(FD_PART[part].load(Ordering::Acquire), &mut ready[..most]);
            if m > 0 {
                deliver_to(&ready[..m], w);
            }
        }
        lock();
    }
}

/// A carrier goes to sleep: the poller is needed. `LOCK` held.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn end_nap() {
    // SAFETY: `LOCK` is held.
    unsafe {
        #[cfg(target_os = "linux")]
        if !WATCHER.is_null() {
            return;
        }
        WENT_IDLE = WENT_IDLE.wrapping_add(1);
        if POLLER_NAPS {
            POLLER_NAPS = false;
            signal_later(NAP_COND);
        }
    }
}

/// Deliver `events`, which the poller's `epoll` gave: what is ready in the
/// parts it names, and sockets of its own. While it `naps`, not of a part
/// whose carrier looked at it since the last time.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn deliver_parts(events: &[(usize, bool, bool)], naps: bool) {
    for event in events {
        let Some(part) = crate::net::poll::part_of(event.0) else {
            deliver(core::slice::from_ref(event));
            continue;
        };
        if naps && FD_LOOKED[part].0.swap(false, Ordering::Relaxed) {
            continue;
        }
        let mut ready = [(0usize, false, false); 64];
        let m = crate::net::poll::wait_now(FD_PART[part].load(Ordering::Acquire), &mut ready);
        if m > 0 {
            deliver(&ready[..m]);
        }
    }
}

/// The poller thread: it makes the fibers waiting on descriptors that
/// became ready ready.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn poller_main(handle: *mut u8) {
    let handle = handle as usize as i64;
    let mut events = [(0usize, false, false); 64];
    let (mut seen, mut busy) = (0, 0);
    loop {
        let n = crate::net::poll::wait(handle, &mut events);
        deliver_parts(&events[..n], false);
        lock();
        // SAFETY: `LOCK` is held but inside `cond_wait` and while the
        // sockets are looked at.
        unsafe {
            if WENT_IDLE != seen {
                seen = WENT_IDLE;
                busy = 0;
            }
            busy += 1;
            #[cfg(target_os = "linux")]
            let watched = !WATCHER.is_null();
            #[cfg(not(target_os = "linux"))]
            let watched = false;
            if watched || (busy > NAP_AFTER && RUNNING >= STARTED) {
                busy = 0;
                #[cfg(target_os = "linux")]
                let mut last = WATCHES.wrapping_sub(1);
                if NAP_COND.is_null() {
                    NAP_COND = sys::cond_new();
                }
                POLLER_NAPS = true;
                loop {
                    signal_now();
                    stats::releasing();
                    #[cfg(target_os = "linux")]
                    let nap = {
                        // The same carrier watches since the last look: no
                        // end, until it leaves.
                        POLLER_SLEEPS = !WATCHER.is_null() && WATCHES == last;
                        last = WATCHES;
                        // While every carrier runs fibers one could not take
                        // more before a slice ends: no look sooner, for
                        // each costs the server a little.
                        POLLER_SLOW = RUNNING >= STARTED;
                        (!POLLER_SLEEPS).then_some(if POLLER_SLOW { SLICE } else { NAP_NANOS })
                    };
                    #[cfg(not(target_os = "linux"))]
                    let nap = Some(NAP_NANOS);
                    sys::cond_wait(NAP_COND, LOCK, nap);
                    stats::acquired(stats::taking(line!()));
                    if !POLLER_NAPS {
                        break;
                    }
                    #[cfg(target_os = "linux")]
                    if !WATCHER.is_null() {
                        continue;
                    }
                    unlock();
                    let n = crate::net::poll::wait_now(handle, &mut events);
                    deliver_parts(&events[..n], true);
                    lock();
                }
            }
        }
        unlock();
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
fn poller_main(handle: *mut u8) {
    let handle = handle as usize as i64;
    let mut events = [(0usize, false, false); 64];
    loop {
        let n = crate::net::poll::wait(handle, &mut events);
        deliver(&events[..n]);
    }
}

/// One past the last descriptor the table has room for.
#[cfg(windows)]
fn fds_len() -> usize {
    let parts = (0..FDS.len()).rev().find(|i| !FDS[*i].load(Ordering::Acquire).is_null());
    parts.map_or(0, |last| FD_FIRST << last)
}

/// The poller thread on Windows: each round it asks about the sockets
/// fibers wait on, until one is ready or a fiber starts waiting.
#[cfg(windows)]
fn poller_main(handle: *mut u8) {
    let handle = handle as usize as i64;
    let mut events = [(0usize, false, false); 64];
    let mut wants: *mut (usize, bool, bool) = null_mut();
    let mut cap = 0usize;
    loop {
        lock();
        // Fibers that start waiting from here on are not in this round's
        // list: the first of them wakes the poller.
        POLL_ASKED.store(false, Ordering::Release);
        // SAFETY: `LOCK` is held; `wants` has room for `cap` entries.
        let count = unsafe {
            let most = fds_len();
            if cap < most {
                if !wants.is_null() {
                    crate::raw_free(wants.cast());
                }
                cap = most;
                wants = crate::raw_alloc(cap * core::mem::size_of::<(usize, bool, bool)>()).cast();
            }
            let mut count = 0;
            for fd in 0..most {
                let s = fd_at(fd);
                if s.is_null() {
                    continue;
                }
                let s = &*s;
                if s.state.load(Ordering::SeqCst) & SHUT == 0 && (!s.reader.is_null() || !s.writer.is_null()) {
                    wants.add(count).write((fd, !s.reader.is_null(), !s.writer.is_null()));
                    count += 1;
                }
            }
            count
        };
        unlock();
        // SAFETY: `count` entries were written.
        let list = unsafe { core::slice::from_raw_parts(wants, count) };
        let n = crate::net::poll::wait_for(handle, list, &mut events);
        deliver(&events[..n]);
    }
}

/// Make the fibers waiting on what became ready ready, and count that it
/// did for those that do not wait yet.
fn deliver(events: &[(usize, bool, bool)]) {
    deliver_to(events, null_mut());
}

/// As [`deliver`]; with `here` a carrier of the pool that found the events
/// itself, the fibers that can move run there rather than wake their own.
fn deliver_to(events: &[(usize, bool, bool)], here: *mut Worker) {
    // A thread that is no carrier must not let the program look finished
    // between the count of the waiting fibers and the ready queue.
    let locked = cfg!(windows) || here.is_null() || outside_pool(here) || GROUPS.load(Ordering::Relaxed);
    if locked {
        lock();
    }
    for &(fd, readable, writable) in events {
        let (fd, ended) = (fd & !ENDED, fd & ENDED != 0);
        let slot = fd_at(fd);
        if slot.is_null() {
            continue;
        }
        // SAFETY: a state of the table, never freed; its lists change under
        // its lock.
        unsafe {
            short_lock(&(*slot).busy);
            if readable && ended {
                (*slot).ended.store(true, Ordering::SeqCst);
            }
            let mut taken = [null_mut(); 2];
            for (way, want, waiters) in [(0, readable, &raw mut (*slot).reader), (1, writable, &raw mut (*slot).writer)]
            {
                if want {
                    (*slot).edges[way].fetch_add(1, Ordering::SeqCst);
                    taken[way] = take_waiters(waiters);
                }
            }
            (*slot).busy.store(false, Ordering::Release);
            for f in taken {
                wake_taken(f, here, locked);
            }
        }
    }
    if locked {
        unlock();
    }
}

// --------------------------------------------------------------- lazy let
//
// A `lazy let` (chapter 3.1) is computed by the first fiber that reads it.
// Its state lives in a cell of static memory the compiler zeroes; the
// fibers that read it while it is computed park until it is done.

/// The cell of a `lazy let`: [`dovy_mir::GLOBAL_BYTES`] long.
#[repr(C)]
pub struct Once {
    /// 0: never read; 1: being computed, or about to be released
    /// ([`close_to_readers`]); 2: computed; 3: failed; 4: computed, and the
    /// value may hold a task.
    state: core::sync::atomic::AtomicU64,
    /// The fiber computing it.
    owner: *mut Fiber,
    /// The fibers waiting for it.
    queue: *mut Fiber,
    /// The heap cell holding the value, or the failure; while it is
    /// computed, [`HOLDS_TASKS`] or null.
    value: *mut u8,
    /// The next computed cell, for the release at exit.
    next: *mut Once,
}

/// The cells computed or failed, most recent first.
static mut ONCES: *mut Once = null_mut();

/// The cells left of a pass of the end of the program over [`ONCES`],
/// while tasks still run ([`next_once`]).
static mut PASS: *mut Once = null_mut();

/// What the name of a `lazy let` starts with when its value may hold a task.
const TASKS_MARK: u8 = 1;

/// The value of such a cell while it is computed: no block's address.
const HOLDS_TASKS: *mut u8 = core::ptr::without_provenance_mut(1);

/// The name the program gave to a `lazy let`, and whether it is marked.
///
/// # Safety
/// `name` is a C string.
unsafe fn once_name(name: *const u8) -> (&'static [u8], bool) {
    // SAFETY: guaranteed by the caller; the names are in the program's data.
    let text = unsafe { core::ffi::CStr::from_ptr(name.cast()) }.to_bytes();
    match text.strip_prefix(&[TASKS_MARK]) {
        Some(text) => (text, true),
        None => (text, false),
    }
}

/// Whether the caller computes the value: the first reader. Parks while
/// another fiber computes it. A fiber reading the value its own
/// computation needs fails: the initializer depends on itself.
///
/// # Safety
/// `o` is the cell of a `lazy let`; `name` a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_once_begin(o: *mut Once, name: *const u8) -> u8 {
    // SAFETY: guaranteed by the caller; the fields change under `LOCK`.
    unsafe {
        let recorded = crate::record::on();
        // The end of the program releases what may hold tasks while these
        // still read it, so a recording holds each reading of it.
        let holds = recorded && once_name(name).1;
        if !holds && (*o).state.load(Ordering::Acquire) >= 2 {
            return 0;
        }
        let me = current();
        let named = o.cast::<u8>();
        if holds && (*o).owner != me && crate::record::replaying() {
            match crate::record::once_look(named) {
                Some(true) => {
                    lock();
                    note_root_scope(o, name);
                    (*o).state.store(1, Ordering::Release);
                    (*o).owner = me;
                    (*(*me).rest).held += 1;
                    unlock();
                    return 1;
                }
                Some(false) => return 0,
                None => {}
            }
        }
        loop {
            if crate::record::replaying() && (*o).state.load(Ordering::Acquire) < 2 && (*o).owner != me {
                // A replay computes the value in the fiber the recording
                // names, when it says so; a fiber that found the value
                // computed, or waited for it, waits here until it is.
                if (*o).state.load(Ordering::Acquire) == 0 && crate::record::once_turn(named, &(*o).state) {
                    lock();
                    note_root_scope(o, name);
                    (*o).state.store(1, Ordering::Release);
                    (*o).owner = me;
                    (*(*me).rest).held += 1;
                    unlock();
                    return 1;
                }
                if (*o).state.load(Ordering::Acquire) == 1 {
                    crate::record::once_wait(&(*o).state);
                }
                continue;
            }
            lock();
            match (*o).state.load(Ordering::Acquire) {
                0 => {
                    note_root_scope(o, name);
                    (*o).state.store(1, Ordering::Release);
                    (*o).owner = me;
                    (*(*me).rest).held += 1;
                    if recorded {
                        crate::record::result_on(crate::record::ONCE_BEGIN, named, 0, 0);
                    }
                    unlock();
                    return 1;
                }
                1 if (*o).owner == me => {
                    unlock();
                    sys::write_stderr(b"failure: `");
                    sys::write_stderr(once_name(name).0);
                    sys::write_stderr(
                        b"` is read while its `lazy let` is computed: its initializer depends on itself\n",
                    );
                    sys::exit(70);
                }
                1 => {
                    append(&raw mut (*o).queue, me);
                    park_locked();
                }
                _ => {
                    if holds {
                        crate::record::result_on(crate::record::ONCE_READ, named, 0, 0);
                    }
                    unlock();
                    return 0;
                }
            }
        }
    }
}

/// Finish a cell: keep `value` (a reference the caller gives), wake the
/// fibers waiting for it.
///
/// # Safety
/// The current fiber computes `o`.
unsafe fn once_finish(o: *mut Once, value: *mut u8, state: u64) {
    let recorded = crate::record::on();
    let named = o.cast::<u8>();
    let want = if recorded { crate::record::turn_on(crate::record::ONCE_DONE, named) } else { 0 };
    lock();
    if recorded {
        crate::record::result_on(crate::record::ONCE_DONE, named, state, want);
    }
    // SAFETY: guaranteed by the caller; `LOCK` is held.
    let me = unsafe {
        let me = (*o).owner;
        let state = if state == 2 && (*o).value == HOLDS_TASKS { 4 } else { state };
        (*o).value = value;
        (*o).owner = null_mut();
        (*o).next = ONCES;
        ONCES = o;
        (*o).state.store(state, Ordering::Release);
        while !(*o).queue.is_null() {
            let f = (*o).queue;
            (*o).queue = (*f).next;
            make_ready(f);
        }
        me
    };
    unlock();
    if crate::record::replaying() {
        // The fibers of a replay that wait for this value look again.
        crate::record::wake_all();
    }
    // SAFETY: the running fiber computed the value.
    unsafe { let_go(me) };
}

/// # Safety
/// The current fiber computes `o`; `value` is a heap cell it gives.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_once_done(o: *mut Once, value: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { once_finish(o, value, 2) }
}

/// # Safety
/// The current fiber computes `o`; it gives a reference to `failure`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_once_fail(o: *mut Once, failure: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        crate::make_atomic(failure);
        once_finish(o, failure, 3);
    }
}

/// # Safety
/// `o` is computed or failed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_once_failed(o: *mut Once) -> u8 {
    // SAFETY: guaranteed by the caller.
    // One that failed may be about to be released since the caller found it
    // so: its owner says it then.
    unsafe {
        let state = (*o).state.load(Ordering::Acquire);
        u8::from(state == 3 || state == 1 && (*o).owner == FAILED_BEFORE)
    }
}

/// # Safety
/// `o` failed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_once_failure(o: *mut Once) -> *mut u8 {
    // SAFETY: guaranteed by the caller; the failure is shared by readers.
    unsafe {
        let f = (*o).value;
        crate::dovy_rt_retain(f);
        f
    }
}

/// # Safety
/// `o` is computed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_once_value(o: *mut Once) -> *mut u8 {
    // SAFETY: guaranteed by the caller.
    unsafe { (*o).value }
}

/// The cell of the program's root scope (chapter 11.2), once a fiber
/// computed it.
static ROOT_SCOPE: AtomicPtr<Once> = AtomicPtr::new(null_mut());

/// How many times in a row the end of the program closes a root scope that
/// the tasks of the last one computed again, before it says that they never
/// stop.
const ROOT_SCOPES: u32 = 100;

/// The root scopes closed in a row at the end of the program.
static ROOT_ENDS: AtomicU32 = AtomicU32::new(0);

/// The name of the `lazy let` that holds the root scope, in the prelude.
const ROOT_SCOPE_NAME: &[u8] = b"__rootScope";

/// Keeps the cell `o`, about to be computed, when it is the root scope's,
/// and in it whether its value may hold a task.
///
/// # Safety
/// `name` is a C string.
unsafe fn note_root_scope(o: *mut Once, name: *const u8) {
    // SAFETY: guaranteed by the caller, which holds `LOCK`.
    let name = unsafe {
        let (name, holds) = once_name(name);
        (*o).value = if holds { HOLDS_TASKS } else { null_mut() };
        name
    };
    if name == ROOT_SCOPE_NAME {
        ROOT_SCOPE.store(o, Ordering::Relaxed);
    }
}

/// At the end of the program: close the root scope, whose tasks may still
/// run, and wait for them. They read `lazy let`s, those computed after the
/// root scope too, so it ends before any other value is released. A task
/// that starts another one as it ends computes the root scope again: that
/// one is closed too, until there is none.
pub fn release_root_scope() {
    while release_once(true) {}
}

/// Moves the root scope's cell, when it is on the list, to its front.
///
/// # Safety
/// `LOCK` is held.
unsafe fn first_root_scope() {
    let root = ROOT_SCOPE.load(Ordering::Relaxed);
    // SAFETY: guaranteed by the caller; the cells live for the whole program.
    unsafe {
        let mut at = &raw mut ONCES;
        while !(*at).is_null() && *at != root {
            at = &raw mut (**at).next;
        }
        if !(*at).is_null() {
            *at = (*root).next;
            (*root).next = ONCES;
            ONCES = root;
        }
    }
}

/// At the end of the program: release every `lazy let`'s value, most
/// recent first, so that the leak check sees only real leaks; whether
/// there was any. The root scope, which a release may compute again to
/// start a task, always goes first.
pub fn release_onces() -> bool {
    let mut any = false;
    while release_once(false) {
        any = true;
    }
    any
}

/// Whether tasks still run that a `lazy let` holds, at the end of the
/// program.
pub fn tasks_held() -> bool {
    use crate::record;
    if !record::crowd() {
        return others_live() && onces_left();
    }
    if record::replaying() {
        return record::turn(record::LET_GO, 0) != 0;
    }
    let held = others_live() && onces_left();
    record::result(record::LET_GO, 0, u64::from(held), 0);
    held
}

/// Whether a `lazy let` is left to release.
fn onces_left() -> bool {
    lock();
    // SAFETY: `LOCK` is held.
    let left = unsafe { !ONCES.is_null() || !PASS.is_null() };
    unlock();
    left
}

/// Whether a fiber other than the program's first has not ended.
fn others_live() -> bool {
    short_lock(&LISTED_BUSY);
    let mut live = false;
    // SAFETY: the list's lock is held, so what it holds is not freed.
    unsafe {
        let mut f = dovy_debug_fibers.head;
        while !f.is_null() && !live {
            live = !done(f).load(Ordering::Acquire);
            f = (*f).listed_next;
        }
    }
    LISTED_BUSY.store(false, Ordering::Release);
    live
}

/// How long [`readers_left`] waits at most, in nanoseconds: a carrier in
/// a long loop without a poll, or in a C call the runtime was not told of,
/// must not keep the program from ending.
const READERS_WAIT: u64 = 1_000_000_000;

/// Wait until no carrier can still be reading a `lazy let` in the state it
/// had before this call. A read finds the value and counts a reference to
/// it without a switch or a poll in between: so a carrier has left it once
/// it sleeps, runs C, switched to another fiber or reached a poll.
fn readers_left() {
    let here = worker();
    let switches = |w: *mut Worker| {
        // SAFETY: a worker lives as long as the program.
        unsafe { (&raw const (*w).counters).as_ref() }.map_or(0, |c| c[C::Switches as usize].load(Ordering::SeqCst))
    };
    let until = sys::now().saturating_add(READERS_WAIT);
    let mut first = true;
    core::sync::atomic::fence(Ordering::SeqCst);
    loop {
        let mut wait = false;
        lock();
        // SAFETY: `LOCK` is held; the workers live as long as the program.
        unsafe {
            let mut pinned = PINNED;
            let outside = core::iter::from_fn(|| {
                let w = pinned;
                if w.is_null() {
                    return None;
                }
                pinned = (*w).next_pinned;
                Some(w)
            });
            for w in carriers().chain(outside).filter(|w| *w != here) {
                if first {
                    (*w).switches = switches(w);
                    (*w).polled.store(false, Ordering::SeqCst);
                    (*w).reading = true;
                }
                // Dovy code that C called runs with a pin: read before the
                // depth, it says that the carrier was in no such code.
                let current = core::ptr::read_volatile(&raw const (*w).current);
                // The fiber may end meanwhile: its memory stays readable, and
                // `switches` tells.
                let rest =
                    if current.is_null() { null_mut() } else { core::ptr::read_volatile(&raw const (*current).rest) };
                let called = !rest.is_null() && core::ptr::read_volatile(&raw const (*rest).pins) > 0;
                let in_c = !called && core::ptr::read_volatile(&raw const (*w).ffi_depth) > 0;
                if (*w).idle || in_c || (*w).polled.load(Ordering::SeqCst) || switches(w) != (*w).switches {
                    (*w).reading = false;
                }
                wait |= (*w).reading;
            }
        }
        if wait {
            // Polls take their slow path, until the ticker looks again.
            dovy_rt_preempt.store(1, Ordering::SeqCst);
        }
        unlock();
        first = false;
        if !wait || sys::now() >= until {
            return;
        }
        sys::nap();
    }
}

/// The owner of a cell that failed, while it is about to be released: no
/// fiber's address.
const FAILED_BEFORE: *mut Fiber = core::ptr::without_provenance_mut(1);

/// How many times [`next_once`] put cells computed meanwhile before the
/// others of a pass, since they may hold tasks: at most [`ROOT_SCOPES`]
/// times, for tasks that always start others.
static mut JOINS: u32 = 0;

/// The link of `list` to its first cell whose value may hold a task, or to
/// its end.
///
/// # Safety
/// `LOCK` is held; `list` is a list of cells.
unsafe fn first_holding(list: *mut *mut Once) -> *mut *mut Once {
    // SAFETY: guaranteed by the caller; the cells live for the whole program.
    unsafe {
        let mut at = list;
        while !(*at).is_null() && (**at).state.load(Ordering::Relaxed) != 4 {
            at = &raw mut (**at).next;
        }
        at
    }
}

/// Take the next cell to release off its list; null when none is left.
///
/// The most recent goes first. While tasks still run (`shared`), they read
/// the others: the values that may hold tasks go before these, and end them.
/// The tasks may also compute at once what was released, again and again:
/// each cell is then released once before any that was computed meanwhile,
/// so that every one has its turn.
///
/// # Safety
/// `LOCK` is held, and the root scope's cell is not on [`ONCES`].
unsafe fn next_once(shared: bool) -> *mut Once {
    // SAFETY: guaranteed by the caller; the cells live for the whole program.
    unsafe {
        let mut from = first_holding(&raw mut PASS);
        let more = PASS.is_null() || JOINS < ROOT_SCOPES && !(*first_holding(&raw mut ONCES)).is_null();
        if !shared || (*from).is_null() && more {
            JOINS += u32::from(shared && !PASS.is_null());
            // What was computed since is the most recent.
            let mut end = &raw mut ONCES;
            while !(*end).is_null() {
                end = &raw mut (**end).next;
            }
            *end = PASS;
            PASS = core::ptr::replace(&raw mut ONCES, null_mut());
            from = first_holding(&raw mut PASS);
        }
        if !shared || (*from).is_null() {
            from = &raw mut PASS;
        }
        let o = *from;
        if !o.is_null() {
            *from = (*o).next;
            (*o).next = null_mut();
        }
        o
    }
}

/// Releases the first value of the list; whether there was one. The tasks
/// of a `TaskScope` that another `lazy let` holds may still run and read
/// this one: its value goes once none of them is reading it. With
/// `root_only`, only the root scope's value goes, when there is one.
///
/// In a recorded run where a fiber was started, each choice is an operation
/// of the recording, made with the same order whether tasks still run or
/// not: a replay cannot tell when the last of them ended.
fn release_once(root_only: bool) -> bool {
    use crate::record;
    let recorded = record::crowd();
    let want = if recorded { record::turn(record::LET_GO, record::ANY) } else { 0 };
    // A replay runs its fibers in turn, on one thread at a time.
    let shared = !record::replaying() && others_live();
    lock();
    // SAFETY: `LOCK` is held; the cells live for the whole program.
    let o = unsafe {
        first_root_scope();
        let first = ONCES;
        let root = !first.is_null() && first == ROOT_SCOPE.load(Ordering::Relaxed);
        if root || !root_only {
            let row = if root { ROOT_ENDS.load(Ordering::Relaxed) + 1 } else { 0 };
            ROOT_ENDS.store(row, Ordering::Relaxed);
            if row > ROOT_SCOPES {
                unlock();
                crate::fail_plain(
                    b"the root scope does not end: a task that is cancelled starts another one each time",
                );
            }
        }
        if root {
            ONCES = (*first).next;
            (*first).next = null_mut();
            first
        } else if root_only {
            null_mut()
        } else {
            next_once(shared || recorded)
        }
    };
    if recorded {
        if o.is_null() {
            record::result(record::LET_GO, 0, 0, want);
        } else {
            record::result_on(record::LET_GO, o.cast(), 1, want);
        }
    }
    if o.is_null() {
        unlock();
        return false;
    }
    if shared {
        // Keep every fiber from the value, and wait for those that read it
        // now. Until it is released, a fiber that reads the `lazy let`
        // waits as while it is computed.
        // SAFETY: as above; taken off the list by this fiber.
        unsafe {
            (*o).owner = if (*o).state.load(Ordering::Acquire) == 3 { FAILED_BEFORE } else { null_mut() };
            (*o).state.store(1, Ordering::SeqCst);
        }
        unlock();
        readers_left();
        lock();
    }
    // SAFETY: `LOCK` is held; the cells live for the whole program.
    // The cell is reset before its value goes: what that release
    // runs (a `close()` of an object it held) may read the `lazy
    // let` again, or another one released already, and then computes
    // it afresh, which puts it back on the list, instead of reading
    // a freed value.
    let v = unsafe {
        let v = core::mem::replace(&mut (*o).value, null_mut());
        (*o).owner = null_mut();
        (*o).state.store(0, Ordering::Release);
        while !(*o).queue.is_null() {
            let f = (*o).queue;
            (*o).queue = (*f).next;
            make_ready(f);
        }
        v
    };
    unlock();
    // SAFETY: a computed cell owned its value or failure.
    unsafe { crate::dovy_rt_release(v) };
    true
}
