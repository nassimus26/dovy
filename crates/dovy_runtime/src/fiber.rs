// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fibers and their scheduler (chapter 11.1).
//!
//! A fiber is a stack of its own and the registers saved when it last
//! stopped. Switching fibers saves the callee-saved registers on the
//! current stack, stores the stack pointer, and loads the other fiber's.
//!
//! This first scheduler runs every fiber on the thread that runs `main`:
//! a fiber runs until it parks (awaiting a task, sleeping), then the next
//! ready fiber runs. When no fiber is ready, the thread sleeps until the
//! first timer. The pool of threads comes next; the interface compiled
//! code sees stays the same.

use core::ptr::null_mut;

use crate::sys;

/// The bytes of a fiber's stack, guard page included.
const STACK_SIZE: usize = 256 * 1024;

pub struct Fiber {
    /// The stack pointer saved when the fiber last stopped.
    sp: *mut u8,
    /// The stack, null for the thread's own.
    stack: *mut u8,
    /// What the fiber runs, and its argument.
    entry: extern "C" fn(*mut u8),
    arg: *mut u8,
    done: bool,
    /// The fiber waiting for this one to finish.
    waiter: *mut Fiber,
    /// The next fiber in the ready queue or among the sleepers.
    next: *mut Fiber,
    /// When a sleeping fiber wakes, on `sys::now`'s clock.
    wake_at: u64,
    /// How many times it holds the lock it waits for, once it gets it.
    depth: usize,
}

extern "C" fn no_entry(_: *mut u8) {}

/// The thread's own fiber: `main` and what it calls.
static mut MAIN: Fiber = Fiber {
    sp: null_mut(),
    stack: null_mut(),
    entry: no_entry,
    arg: null_mut(),
    done: false,
    waiter: null_mut(),
    next: null_mut(),
    wake_at: 0,
    depth: 0,
};
static mut CURRENT: *mut Fiber = null_mut();
static mut READY_HEAD: *mut Fiber = null_mut();
static mut READY_TAIL: *mut Fiber = null_mut();
static mut SLEEPERS: *mut Fiber = null_mut();

fn current() -> *mut Fiber {
    // SAFETY: the scheduler runs on one thread.
    unsafe {
        if CURRENT.is_null() {
            CURRENT = &raw mut MAIN;
        }
        CURRENT
    }
}

fn make_ready(f: *mut Fiber) {
    // SAFETY: one thread; `f` is a live fiber in no queue.
    unsafe {
        (*f).next = null_mut();
        if READY_TAIL.is_null() {
            READY_HEAD = f;
        } else {
            (*READY_TAIL).next = f;
        }
        READY_TAIL = f;
    }
}

fn pop_ready() -> *mut Fiber {
    // SAFETY: one thread.
    unsafe {
        let f = READY_HEAD;
        if !f.is_null() {
            READY_HEAD = (*f).next;
            if READY_HEAD.is_null() {
                READY_TAIL = null_mut();
            }
            (*f).next = null_mut();
        }
        f
    }
}

/// Move the sleepers whose time has come to the ready queue; the time the
/// next one wakes, if any.
fn wake_sleepers() -> Option<u64> {
    let now = sys::now();
    let mut first = None;
    // SAFETY: one thread; the list holds live fibers.
    unsafe {
        let mut link = &raw mut SLEEPERS;
        while !(*link).is_null() {
            let f = *link;
            if (*f).wake_at <= now {
                *link = (*f).next;
                make_ready(f);
            } else {
                first = Some(first.map_or((*f).wake_at, |t: u64| t.min((*f).wake_at)));
                link = &raw mut (*f).next;
            }
        }
    }
    first
}

/// Stop the current fiber, which something else makes ready again, and
/// run the next one.
fn park() {
    let me = current();
    let next = loop {
        let f = pop_ready();
        if !f.is_null() {
            break f;
        }
        match wake_sleepers() {
            Some(t) if READY_EMPTY() => sys::sleep(t.saturating_sub(sys::now())),
            Some(_) => {}
            None if READY_EMPTY() => crate::fail_plain(b"deadlock: every fiber is waiting, and nothing can wake one"),
            None => {}
        }
    };
    if next != me {
        switch_to(me, next);
    }
}

#[allow(non_snake_case)]
fn READY_EMPTY() -> bool {
    // SAFETY: one thread.
    unsafe { READY_HEAD.is_null() }
}

fn switch_to(from: *mut Fiber, to: *mut Fiber) {
    // SAFETY: one thread; `to` was stopped by `switch` or prepared by
    // `start`, and `from` is the running fiber.
    unsafe {
        CURRENT = to;
        switch(&raw mut (*from).sp, (*to).sp);
    }
}

/// Where every new fiber starts: run its entry, wake its waiter, and run
/// something else for good.
extern "C" fn fiber_main(f: *mut Fiber) -> ! {
    // SAFETY: `f` is the fiber running this.
    unsafe {
        ((*f).entry)((*f).arg);
        (*f).done = true;
        if !(*f).waiter.is_null() {
            make_ready((*f).waiter);
            (*f).waiter = null_mut();
        }
    }
    park();
    unreachable!("a finished fiber was resumed")
}

/// Start a fiber running `entry(arg)`. It runs once the current one parks.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_start(entry: extern "C" fn(*mut u8), arg: *mut u8) -> *mut Fiber {
    let stack = sys::stack_alloc(STACK_SIZE);
    if stack.is_null() {
        crate::fail_plain(b"out of memory for a fiber's stack");
    }
    let f = crate::raw_alloc(core::mem::size_of::<Fiber>()).cast::<Fiber>();
    // SAFETY: `f` is fresh memory for a `Fiber`, and the top of the new
    // stack is ours to lay out.
    unsafe {
        f.write(Fiber {
            sp: null_mut(),
            stack,
            entry,
            arg,
            done: false,
            waiter: null_mut(),
            next: null_mut(),
            wake_at: 0,
            depth: 0,
        });
        (*f).sp = initial_frame(stack, stack.add(STACK_SIZE), f);
        valgrind_stack(stack, stack.add(STACK_SIZE));
    }
    make_ready(f);
    f
}

/// Wait until the fiber has finished.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_wait(f: *mut Fiber) {
    // SAFETY: `f` came from `dovy_fiber_start` and is not freed yet.
    unsafe {
        if (*f).done {
            return;
        }
        (*f).waiter = current();
    }
    park();
}

/// Wait until the fiber has finished, then free it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fiber_join(f: *mut Fiber) {
    if f.is_null() {
        return;
    }
    dovy_rt_fiber_wait(f);
    // SAFETY: the fiber has finished, so nothing uses its stack again.
    unsafe {
        sys::stack_free((*f).stack, STACK_SIZE);
        crate::raw_free(f.cast());
    }
}

/// Let the other ready fibers run.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_yield() {
    make_ready(current());
    park();
}

/// Park the current fiber for `nanos` nanoseconds.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_sleep(nanos: i64) {
    if nanos <= 0 {
        return dovy_rt_yield();
    }
    let me = current();
    // SAFETY: one thread; `me` is running, so it is in no queue.
    unsafe {
        (*me).wake_at = sys::now().saturating_add(nanos as u64);
        (*me).next = SLEEPERS;
        SLEEPERS = me;
    }
    park();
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

// ----------------------------------------------------------------- locks

/// The lock of a `shared class` instance, the first bytes of its fields
/// (chapter 11.6): re-entrant, and a fiber that waits for it parks.
#[repr(C)]
struct Monitor {
    owner: *mut Fiber,
    depth: usize,
    /// Fibers waiting for the lock, in order.
    queue: *mut Fiber,
    /// Fibers in `waitUntil`, which check their condition again once a
    /// method of the object returns.
    waiting: *mut Fiber,
}

/// # Safety
/// `obj` must be a live instance of a `shared class` with `var` fields.
unsafe fn monitor(obj: *mut u8) -> *mut Monitor {
    // SAFETY: the lock follows the 16-byte header.
    unsafe { obj.add(16).cast() }
}

/// Append `f` to the list starting at `*head`.
///
/// # Safety
/// `f` must be a live fiber in no list.
unsafe fn append(head: *mut *mut Fiber, f: *mut Fiber) {
    // SAFETY: guaranteed by the caller; the list holds live fibers.
    unsafe {
        (*f).next = null_mut();
        let mut link = head;
        while !(*link).is_null() {
            link = &raw mut (**link).next;
        }
        *link = f;
    }
}

/// Give the lock to the first fiber waiting for it, or free it.
///
/// # Safety
/// `m` must be a lock the current fiber no longer holds.
unsafe fn hand_over(m: *mut Monitor) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let f = (*m).queue;
        if f.is_null() {
            (*m).owner = null_mut();
            (*m).depth = 0;
        } else {
            (*m).queue = (*f).next;
            (*m).owner = f;
            (*m).depth = (*f).depth;
            make_ready(f);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_enter(obj: *mut u8) {
    let me = current();
    // SAFETY: guaranteed by the caller.
    unsafe {
        let m = monitor(obj);
        if (*m).owner.is_null() {
            (*m).owner = me;
            (*m).depth = 1;
        } else if (*m).owner == me {
            (*m).depth += 1;
        } else {
            (*me).depth = 1;
            append(&raw mut (*m).queue, me);
            // `hand_over` makes this fiber the owner before it runs again.
            park();
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_exit(obj: *mut u8) {
    // SAFETY: guaranteed by the caller; the current fiber holds the lock.
    unsafe {
        let m = monitor(obj);
        (*m).depth -= 1;
        if (*m).depth > 0 {
            return;
        }
        // The object may have changed: the waiting conditions are checked
        // again, each under the lock in turn.
        while !(*m).waiting.is_null() {
            let f = (*m).waiting;
            (*m).waiting = (*f).next;
            append(&raw mut (*m).queue, f);
        }
        hand_over(m);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_monitor_wait(obj: *mut u8) {
    let me = current();
    // SAFETY: guaranteed by the caller; the current fiber holds the lock.
    unsafe {
        let m = monitor(obj);
        (*me).depth = (*m).depth;
        append(&raw mut (*m).waiting, me);
        hand_over(m);
    }
    park();
}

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
        let sp = top.sub(words * 8).cast::<usize>();
        for i in 0..words {
            sp.add(i).write(0);
        }
        sp.add(FIBER_SLOT).write(f as usize);
        sp.add(RETURN_SLOT).write(start as *const () as usize);
        stack_limits(sp, bottom, top);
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

    pub unsafe fn stack_limits(_: *mut usize, _: *mut u8, _: *mut u8) {}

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
    /// Saved: xmm6 to xmm15 (20 words), the stack limit and base from the
    /// thread information block, rsi, rdi, rbx, rbp, r12 to r15, then the
    /// return address.
    pub const FRAME_WORDS: usize = 30;
    /// rbx, which `start` reads.
    pub const FIBER_SLOT: usize = 24;
    pub const RETURN_SLOT: usize = 30;

    /// The thread information block's view of the stack, which stack
    /// probes and the system's unwinder check.
    pub unsafe fn stack_limits(sp: *mut usize, bottom: *mut u8, top: *mut u8) {
        // SAFETY: inside the frame `initial_frame` laid out.
        unsafe {
            sp.add(20).write(bottom.add(crate::sys::GUARD) as usize);
            sp.add(21).write(top as usize);
        }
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
    /// Windows the thread environment block's stack limit and base.
    pub const FRAME_WORDS: usize = 22;
    /// x19, which `start` reads.
    pub const FIBER_SLOT: usize = 0;
    /// x30: `switch` returns there.
    pub const RETURN_SLOT: usize = 11;

    #[cfg(not(windows))]
    pub unsafe fn stack_limits(_: *mut usize, _: *mut u8, _: *mut u8) {}

    #[cfg(windows)]
    pub unsafe fn stack_limits(sp: *mut usize, bottom: *mut u8, top: *mut u8) {
        // SAFETY: inside the frame `initial_frame` laid out.
        unsafe {
            sp.add(20).write(bottom.add(crate::sys::GUARD) as usize);
            sp.add(21).write(top as usize);
        }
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
            "ldr x9, [x18, #0x10]\nldr x10, [x18, #0x08]\nstp x9, x10, [sp, #160]"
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
            "ldp x9, x10, [sp, #160]\nstr x9, [x18, #0x10]\nstr x10, [x18, #0x08]"
        };
    }

    #[unsafe(naked)]
    pub unsafe extern "C" fn switch(save: *mut *mut u8, to: *mut u8) {
        core::arch::naked_asm!(
            "sub sp, sp, #176",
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
            "add sp, sp, #176",
            "ret",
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

use arch::{FIBER_SLOT, FRAME_WORDS, RETURN_SLOT, stack_limits, start, switch};
