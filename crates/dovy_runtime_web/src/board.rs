// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the runtime asks of a microcontroller (chapter 23.8), a Cortex-M
//! with no operating system: the vector table and the start of the
//! program, a clock counted by SysTick, and a console through the debug
//! probe or the emulator (semihosting). The same functions as `host.rs`
//! asks of a page.
//!
//! The linker's script (`dovy_cli`: `board.rs`) gives the addresses.

use crate::fiber;
use alloc::collections::VecDeque;
use core::arch::{asm, global_asm};
use core::ptr::null_mut;

unsafe extern "C" {
    /// The processor's clock in hertz, as the address of a symbol.
    static __dovy_clock: u8;
    fn main(argc: i32, argv: usize) -> i32;
    /// The compiler's `ENTRY_SYMBOL`, which runs `fun main`.
    fn dovy_entry();
    /// The function marked `@PanicHandler`, or one that does nothing.
    fn dovy_board_panic();
}

/// The interrupt lines the processor has room for.
#[cfg(cortex = "v6m")]
const LINES: usize = 32;
#[cfg(not(cortex = "v6m"))]
const LINES: usize = 240;

// The end of a function that goes on at `$to`, which may be out of reach of
// a Cortex-M0's jump.
#[cfg(cortex = "v6m")]
macro_rules! go_to {
    ($to:literal) => {
        concat!("ldr r0, =", $to, "\nbx r0\n.ltorg")
    };
}
#[cfg(not(cortex = "v6m"))]
macro_rules! go_to {
    ($to:literal) => {
        concat!("b ", $to)
    };
}

// Take away the limit a Cortex-M33 holds the stack to.
#[cfg(cortex = "v8m")]
macro_rules! no_limit {
    () => {
        "movs r1, #0\nmsr msplim, r1"
    };
}
#[cfg(not(cortex = "v8m"))]
macro_rules! no_limit {
    () => {
        ""
    };
}

// The instructions below are those of every Cortex-M, the M0 included.
//
// The first word of the table is the stack, the second where the processor
// starts. The stack stands at the start of the memory, below the data, so
// that one that overflows faults instead of writing over the data.
global_asm!(
    ".section .vectors, \"a\"",
    ".p2align 2",
    ".word __stack_top",
    ".word dovy_board_reset",
    ".word dovy_board_fault_entry", // NMI
    ".word dovy_board_fault_entry", // hard fault
    ".word dovy_board_fault_entry", // memory
    ".word dovy_board_fault_entry", // bus
    ".word dovy_board_fault_entry", // usage
    ".word 0, 0, 0, 0",
    ".word dovy_board_fault_entry", // SVCall
    ".word dovy_board_fault_entry", // debug monitor
    ".word 0",
    ".word dovy_board_fault_entry", // PendSV
    ".word dovy_board_tick",
    // A function of the program marked `@Interrupt(n)` is called
    // `dovy_board_irq_n`, and takes the place of what stands here for it.
    ".global dovy_board_lines",
    "dovy_board_lines:",
    ".altmacro",
    ".macro line n",
    ".weak dovy_board_irq_\\n",
    ".thumb_set dovy_board_irq_\\n, dovy_board_unserved",
    ".word dovy_board_irq_\\n",
    ".endm",
    ".set line_number, 0",
    ".rept {lines}",
    "line %line_number",
    ".set line_number, line_number + 1",
    ".endr",
    ".noaltmacro",
    ".section .text.dovy_board_unserved, \"ax\"",
    ".type dovy_board_unserved, %function",
    ".global dovy_board_unserved",
    ".thumb_func",
    "dovy_board_unserved:",
    go_to!("dovy_board_line"),
    // The program's `@PanicHandler` takes the place of this one.
    ".section .text.dovy_board_quiet, \"ax\"",
    ".type dovy_board_quiet, %function",
    ".thumb_func",
    "dovy_board_quiet:",
    "bx lr",
    ".weak dovy_board_panic",
    ".thumb_set dovy_board_panic, dovy_board_quiet",
    ".section .text.dovy_board_reset, \"ax\"",
    ".global dovy_board_reset",
    ".type dovy_board_reset, %function",
    ".thumb_func",
    "dovy_board_reset:",
    "ldr r0, =__data_start",
    "ldr r1, =__data_end",
    "ldr r2, =__data_load",
    "b 2f",
    "1: ldm r2!, {{r3}}",
    "stm r0!, {{r3}}",
    "2: cmp r0, r1",
    "blo 1b",
    "ldr r0, =__bss_start",
    "ldr r1, =__bss_end",
    "movs r3, #0",
    "b 4f",
    "3: stm r0!, {{r3}}",
    "4: cmp r0, r1",
    "blo 3b",
    // `dovy_board_start`, or `dovy_board_bare` for a program with no heap
    // and no tasks: the linker's script says which, and leaves the other
    // out with all it needs.
    "ldr r0, =__dovy_start",
    "movs r1, #1",
    "orrs r0, r1",
    "blx r0",
    "udf #0",
    ".ltorg",
    // With no debugger attached, the breakpoint that asks for the console
    // is a fault: it then answers -1, and the program goes on.
    ".section .text.dovy_board_fault_entry, \"ax\"",
    ".global dovy_board_fault_entry",
    ".type dovy_board_fault_entry, %function",
    ".thumb_func",
    "dovy_board_fault_entry:",
    "mrs r0, msp",
    // A stack that left the memory has nothing to read.
    "ldr r1, =__ram_start",
    "cmp r0, r1",
    "blo 1f",
    "ldr r1, =dovy_board_ask_at",
    "movs r2, #1",
    "bics r1, r2",
    "ldr r2, [r0, #24]",
    "cmp r1, r2",
    "bne 1f",
    "adds r2, #2",
    "str r2, [r0, #24]",
    "movs r2, #0",
    "mvns r2, r2",
    "str r2, [r0]",
    "bx lr",
    "1:",
    no_limit!(),
    "ldr r0, =__stack_top",
    "mov sp, r0",
    "bl dovy_board_fault",
    ".ltorg",
    ".section .text.dovy_board_ask, \"ax\"",
    ".global dovy_board_ask",
    ".type dovy_board_ask, %function",
    ".thumb_func",
    "dovy_board_ask:",
    ".global dovy_board_ask_at",
    "dovy_board_ask_at:",
    "bkpt #0xab",
    "bx lr",
    lines = const LINES,
);

unsafe extern "C" {
    /// Ask the debugger or the emulator for the operation `op`.
    fn dovy_board_ask(op: u32, block: *const u32) -> i32;
}

const OPEN: u32 = 0x01;
const WRITE: u32 = 0x05;
const EXIT: u32 = 0x20;
/// `ADP_Stopped_ApplicationExit`.
const FINISHED: u32 = 0x20026;

/// The console's two files, open once asked for: 0 before, -1 for none.
static mut CONSOLE: [i32; 2] = [0; 2];

pub fn write(fd: i32, text: &[u8]) {
    let k = usize::from(fd == 2);
    // SAFETY: one thread; the blocks are what the operations read.
    unsafe {
        if CONSOLE[k] == 0 {
            // `:tt` opened to write is the output, to append the errors.
            let block = [c":tt".as_ptr() as u32, if k == 0 { 4 } else { 8 }, 3];
            CONSOLE[k] = dovy_board_ask(OPEN, block.as_ptr());
        }
        if CONSOLE[k] > 0 && !text.is_empty() {
            let block = [CONSOLE[k] as u32, text.as_ptr() as u32, text.len() as u32];
            dovy_board_ask(WRITE, block.as_ptr());
        }
    }
}

/// The end of the program: the emulator stops with `status`, a board stays
/// here. One that failed calls its `@PanicHandler` first, with interrupts
/// masked, and once: that function may fail too.
pub fn exit(status: i32) -> ! {
    static mut FAILED: bool = false;
    // SAFETY: one thread, and no interrupt once it is set.
    unsafe {
        if status == crate::FAILURE_STATUS && !FAILED {
            asm!("cpsid i", options(nomem, nostack));
            FAILED = true;
            dovy_board_panic();
        }
    }
    let block = [FINISHED, status as u32];
    // SAFETY: the block is what the operation reads.
    unsafe { dovy_board_ask(EXIT, block.as_ptr()) };
    loop {
        rest();
    }
}

/// Stop the processor until the next interrupt.
pub fn rest() {
    // SAFETY: the clock's interrupt comes each millisecond.
    unsafe { asm!("wfi", options(nomem, nostack)) }
}

/// Run `f` with no interrupt in the middle of it.
pub fn critical<R>(f: impl FnOnce() -> R) -> R {
    let mask: u32;
    // SAFETY: the mask is put back as it was.
    unsafe { asm!("mrs {}, primask", "cpsid i", out(reg) mask, options(nostack)) };
    let r = f();
    if mask & 1 == 0 {
        // SAFETY: as above.
        unsafe { asm!("cpsie i", options(nostack)) };
    }
    r
}

// ------------------------------------------------------------------- clock

const TICK_CONTROL: *mut u32 = 0xe000_e010 as *mut u32;
const TICK_RELOAD: *mut u32 = 0xe000_e014 as *mut u32;
const TICK_VALUE: *mut u32 = 0xe000_e018 as *mut u32;

/// Milliseconds since the start.
static mut TICKS: u64 = 0;

#[unsafe(no_mangle)]
extern "C" fn dovy_board_tick() {
    // SAFETY: only this handler writes it.
    unsafe { TICKS += 1 };
}

fn per_tick() -> u32 {
    (&raw const __dovy_clock as u32 / 1000).max(1)
}

/// Nanoseconds since the start.
pub fn now() -> u64 {
    // SAFETY: reads the timer's registers.
    let (ticks, left) = critical(|| unsafe {
        let mut left = TICK_VALUE.read_volatile();
        let mut ticks = (&raw const TICKS).read_volatile();
        // The timer went round and its interrupt waits: `PENDSTSET`.
        if (0xe000_ed04 as *const u32).read_volatile() & 1 << 26 != 0 {
            left = TICK_VALUE.read_volatile();
            ticks += 1;
        }
        (ticks, left)
    });
    let part = u64::from(per_tick() - 1 - left.min(per_tick() - 1));
    ticks * 1_000_000 + part * 1_000_000 / u64::from(per_tick())
}

/// A microcontroller has no calendar: the time since the start.
pub fn wall_now() -> i64 {
    now() as i64
}

// ------------------------------------------------------------------- start

#[unsafe(no_mangle)]
extern "C" fn dovy_board_start() -> ! {
    // SAFETY: before anything else runs; the registers are the core's own.
    unsafe {
        TICK_RELOAD.write_volatile(per_tick() - 1);
        TICK_VALUE.write_volatile(0);
        TICK_CONTROL.write_volatile(7);
        crate::dovy_web_init();
        let f = fiber::dovy_web_fiber() as *mut _;
        fiber::dovy_web_enter(f);
        lines_on();
        let status = main(0, 0);
        fiber::dovy_web_leave(f);
        exit(status)
    }
}

/// The lines the program handles are on from the start.
fn lines_on() {
    for n in (0..240).filter(|n| served(*n)) {
        // SAFETY: the registers of the interrupt controller.
        unsafe { ((LINE_ON + n / 32 * 4) as *mut u32).write_volatile(1 << (n % 32)) };
    }
}

/// The start of a `freestanding` program, which the compiler proved to
/// allocate nothing and to wait for nothing. The clock runs, so that a
/// `rest` ends within a millisecond.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_bare() -> ! {
    // SAFETY: as in `dovy_board_start`.
    unsafe {
        TICK_RELOAD.write_volatile(per_tick() - 1);
        TICK_VALUE.write_volatile(0);
        TICK_CONTROL.write_volatile(7);
        lines_on();
        dovy_entry();
        exit(crate::EXIT_STATUS)
    }
}

// What a `freestanding` program has instead of the runtime's own functions
// (`dovy_cli`: `BARE` of `board.rs`): a failure is a message and the end,
// and nothing is counted, since nothing was allocated.

fn stopped(message: &[u8], site: &[u8]) -> ! {
    for t in [b"failure: ".as_slice(), message, b"\n  at ", site, b"\n"] {
        write(2, t);
    }
    exit(crate::FAILURE_STATUS)
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_rt_trap_value(kind: u32, site: crate::W, len: i64) -> ! {
    stopped(crate::fail::trap_text(kind), crate::bytes_at(site, len))
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_rt_fail_value(message: crate::W, site: crate::W, len: i64) -> ! {
    stopped(crate::Str::at(message).bytes(), crate::bytes_at(site, len))
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_rt_uncaught() -> ! {
    exit(crate::FAILURE_STATUS)
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_dovy_rt_callback_failed() -> ! {
    exit(crate::FAILURE_STATUS)
}

macro_rules! uncounted {
    ($($name:ident)*) => {$(
        #[unsafe(no_mangle)]
        extern "C" fn $name() {}
    )*};
}

uncounted! {
    __wrap_dovy_rt_retain __wrap_dovy_rt_release
    __wrap_dovy_rt_retain_str __wrap_dovy_rt_release_str
    __wrap_dovy_rt_retain_dyn __wrap_dovy_rt_release_dyn
    // No other task waits for its turn.
    __wrap_dovy_rt_preempt_poll
}

/// `board.rest()`.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_rest() {
    rest();
}

#[unsafe(no_mangle)]
extern "C" fn dovy_board_fault() -> ! {
    write(2, b"failure: the processor stopped the program: an address that does not exist, or a stack overflow\n");
    exit(crate::FAILURE_STATUS)
}

// ------------------------------------------------------------------- tasks

// Leave the registers a function keeps on this stack, its pointer in the
// first argument, and take those of the stack in the second one.
#[cfg(cortex = "v7m")]
macro_rules! change_stack {
    () => {
        "push {{r3-r11, lr}}
        mov r3, sp
        str r3, [r0]
        mov sp, r1
        pop {{r3-r11, pc}}"
    };
}
// A Cortex-M0 pushes and pops the low registers only.
#[cfg(cortex = "v6m")]
macro_rules! change_stack {
    () => {
        "push {{r3-r7, lr}}
        mov r4, r8
        mov r5, r9
        mov r6, r10
        mov r7, r11
        push {{r4-r7}}
        mov r3, sp
        str r3, [r0]
        mov sp, r1
        pop {{r4-r7}}
        mov r8, r4
        mov r9, r5
        mov r10, r6
        mov r11, r7
        pop {{r3-r7, pc}}"
    };
}
// A Cortex-M33 checks each move of the stack against its limit, which is
// therefore changed between the two stacks.
#[cfg(cortex = "v8m")]
macro_rules! change_stack {
    () => {
        "push {{r3-r11, lr}}
        mov r3, sp
        str r3, [r0]
        movs r3, #0
        msr msplim, r3
        mov sp, r1
        msr msplim, r2
        pop {{r3-r11, pc}}"
    };
}

// A task has a stack of its own and runs until it parks: `switch` then
// leaves its registers on that stack and takes those of the next one.
// Everything runs on the main stack pointer, handlers included.
global_asm!(
    ".section .text.dovy_board_switch, \"ax\"",
    ".global dovy_board_switch",
    ".type dovy_board_switch, %function",
    ".thumb_func",
    "dovy_board_switch:",
    change_stack!(),
);

unsafe extern "C" {
    /// Leave this stack, whose pointer goes to `from`, for the stack `to`,
    /// whose lowest address is `limit`, or 0 for that of `main`.
    fn dovy_board_switch(from: *mut usize, to: usize, limit: usize);
}

/// The words `dovy_board_switch` leaves on a stack.
const SAVED: usize = 10;

/// The fibers that may go on, and the tasks to start (`true`), in turn.
static mut TURNS: VecDeque<(usize, bool)> = VecDeque::new();
/// When `dovy_web_tick` is to be called; 0 for never.
static mut ALARM: u64 = 0;
/// Where the stack pointer of a task that is over goes.
static mut OVER: usize = 0;

fn turns() -> &'static mut VecDeque<(usize, bool)> {
    // SAFETY: one thread, never held across a call, and no handler uses it.
    unsafe { &mut *(&raw mut TURNS) }
}

pub fn can_park() -> bool {
    true
}

/// Stop until `fiber`, the running one, is woken.
pub fn park(fiber: usize) {
    // SAFETY: the running fiber lives.
    others(fiber, unsafe { fiber::saved(fiber) });
}

pub fn wake(fiber: usize, _soon: bool) {
    turns().push_back((fiber, false));
}

pub fn start(fiber: usize) {
    turns().push_back((fiber, true));
}

pub fn alarm(at: Option<u64>) {
    // SAFETY: one thread.
    unsafe { ALARM = at.map_or(0, |at| at.max(1)) };
}

/// Run what is next, from the stack of `from`, whose pointer is kept in
/// `kept`; comes back when it is the turn of `from`.
fn others(from: usize, kept: *mut usize) {
    if !may_wait() {
        crate::fail::fail_plain(b"a wait inside `critical` or an interrupt handler");
    }
    // SAFETY: one thread; a fiber in `TURNS` lives, and is parked at `kept`
    // or was never started.
    unsafe {
        loop {
            answer();
            if ALARM != 0 && now() >= ALARM {
                ALARM = 0;
                fiber::dovy_web_enter(null_mut());
                fiber::dovy_web_tick();
            }
            match turns().pop_front() {
                Some((f, false)) if f == from => return,
                Some((f, false)) => {
                    guard(fiber::stack_of(f));
                    dovy_board_switch(kept, *fiber::saved(f), fiber::stack_of(f));
                    return fiber::stack_left();
                }
                Some((f, true)) => {
                    let top = fiber::dovy_web_begin(f as *mut _);
                    if top == 0 {
                        continue;
                    }
                    let at = (top - SAVED * 4) as *mut usize;
                    at.write_bytes(0, SAVED);
                    at.add(SAVED - 1).write(task as extern "C" fn() -> ! as usize);
                    guard(fiber::stack_of(f));
                    dovy_board_switch(kept, at as usize, fiber::stack_of(f));
                    return fiber::stack_left();
                }
                None if ALARM != 0 || fiber::listening() => rest_unless_asked(),
                None => {
                    write(2, b"failure: deadlock: every fiber waits for another\n");
                    exit(crate::FAILURE_STATUS)
                }
            }
        }
    }
}

/// Where a task starts: on its own stack, as the running fiber.
extern "C" fn task() -> ! {
    fiber::stack_left();
    let f = fiber::dovy_web_current();
    fiber::dovy_web_run(f as *mut _);
    fiber::leave_stack(f);
    others(0, &raw mut OVER);
    unreachable!()
}

/// Make the lowest bytes of the running task's stack read-only, so that one
/// that overflows faults instead of writing over the heap. The stack of
/// `main` (0) is at the start of the memory and needs none. A processor
/// with no memory protection unit has the check of `fiber::check_stack`
/// alone, when a task waits.
#[cfg(not(cortex = "v8m"))]
fn guard(stack: usize) {
    const KIND: *const u32 = 0xe000_ed90 as *const u32;
    const CONTROL: *mut u32 = 0xe000_ed94 as *mut u32;
    const NUMBER: *mut u32 = 0xe000_ed98 as *mut u32;
    const BASE: *mut u32 = 0xe000_ed9c as *mut u32;
    const SIZE: *mut u32 = 0xe000_eda0 as *mut u32;
    // SAFETY: the memory protection unit's registers; a stack starts at a
    // multiple of 512 bytes. The rest of the memory stays as it is.
    unsafe {
        if KIND.read_volatile() >> 8 & 0xff == 0 {
            return;
        }
        NUMBER.write_volatile(0);
        SIZE.write_volatile(0);
        if stack != 0 {
            BASE.write_volatile(stack as u32);
            // 256 bytes, read-only, no code, normal memory.
            SIZE.write_volatile(1 << 28 | 0b110 << 24 | 1 << 19 | 7 << 1 | 1);
        }
        CONTROL.write_volatile(0b101);
        asm!("dsb", "isb", options(nostack));
    }
}

// -------------------------------------------------- registers and interrupts

// What `std/board` calls. Each access is one instruction, made in the order
// of the program.
macro_rules! register {
    ($($read:ident $write:ident $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $read(address: i64) -> $t {
            // SAFETY: the program says that a register is there.
            unsafe { (address as usize as *const $t).read_volatile() }
        }

        #[unsafe(no_mangle)]
        unsafe extern "C" fn $write(address: i64, value: $t) {
            // SAFETY: as above.
            unsafe { (address as usize as *mut $t).write_volatile(value) }
        }
    )*};
}

register! {
    dovy_board_read8 dovy_board_write8 u8;
    dovy_board_read16 dovy_board_write16 u16;
    dovy_board_read32 dovy_board_write32 u32;
}

/// Whether the running code may give way to another fiber: not in an
/// interrupt handler, nor with interrupts masked.
pub fn may_wait() -> bool {
    let (mask, handler): (u32, u32);
    // SAFETY: two registers of the processor, read.
    unsafe { asm!("mrs {}, primask", "mrs {}, ipsr", out(reg) mask, out(reg) handler, options(nomem, nostack)) };
    mask & 1 == 0 && handler & 0x1ff == 0
}

/// A Cortex-M33 has a limit for the stack: `dovy_board_switch` sets it.
#[cfg(cortex = "v8m")]
fn guard(_stack: usize) {}

/// Mask the interrupts: 1 when they were already, for [`dovy_board_unmask`].
#[unsafe(no_mangle)]
extern "C" fn dovy_board_mask() -> i64 {
    let mask: u32;
    // SAFETY: `critical` of the `board` package puts the mask back.
    unsafe { asm!("mrs {}, primask", "cpsid i", out(reg) mask, options(nostack)) };
    i64::from(mask & 1)
}

#[unsafe(no_mangle)]
extern "C" fn dovy_board_unmask(before: i64) {
    if before == 0 {
        // SAFETY: as they were at `dovy_board_mask`.
        unsafe { asm!("cpsie i", options(nostack)) };
    }
}

unsafe extern "C" {
    /// The handlers of the lines, in the table the processor reads.
    static dovy_board_lines: [usize; LINES];
    fn dovy_board_unserved();
}

/// Whether the program has a function for the line `n`.
fn served(n: usize) -> bool {
    if n >= LINES {
        return false;
    }
    // SAFETY: a constant table of `LINES` words, read past the optimizer, which
    // does not know what the linker puts there.
    unsafe {
        (&raw const dovy_board_lines).cast::<usize>().add(n).read_volatile() | 1
            != dovy_board_unserved as *const () as usize | 1
    }
}

/// The numbers of the `SharedInt`s.
static mut SHARED: [i64; 64] = [0; 64];

/// Add `n` to the number at `place`, from 0 to 63: the new number.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_shared_add(place: i64, n: i64) -> i64 {
    // SAFETY: `std/board` checked `place`; no interrupt comes in between.
    critical(|| unsafe {
        let at = (&raw mut SHARED).cast::<i64>().add(place as usize);
        at.write_volatile(at.read_volatile().wrapping_add(n));
        at.read_volatile()
    })
}

/// Give `value` to the number at `place`: the one it replaces.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_shared_swap(place: i64, value: i64) -> i64 {
    // SAFETY: as above.
    critical(|| unsafe {
        let at = (&raw mut SHARED).cast::<i64>().add(place as usize);
        let had = at.read_volatile();
        at.write_volatile(value);
        had
    })
}

/// The lines [`dovy_board_wake`] was called for while no fiber waited.
static mut WOKEN: [u32; 8] = [0; 8];

/// Let the fiber that waits for the line `n` go on, or the next one that
/// will: called by the program's handler of the line.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_wake(n: i64) {
    let n = n as usize;
    // SAFETY: as in `answer`; `n` is from 0 to 239.
    critical(|| unsafe {
        let word = (&raw mut ASKED).cast::<u32>().add(n / 32);
        word.write_volatile(word.read_volatile() | 1 << (n % 32));
    });
}

/// The interrupt lines that asked, one bit each, set by the handler and
/// cleared by the scheduler.
static mut ASKED: [u32; 8] = [0; 8];

const LINE_ON: usize = 0xe000_e100;
const LINE_OFF: usize = 0xe000_e180;

/// The handler of every line: turn it off, since its device goes on asking
/// until the program answers it, and note it.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_line() {
    let number: u32;
    // SAFETY: the number of the running exception, 16 for the line 0; the
    // scheduler reads the bits with interrupts masked.
    unsafe {
        asm!("mrs {}, ipsr", out(reg) number, options(nomem, nostack));
        let n = (number & 0x1ff) as usize - 16;
        ((LINE_OFF + n / 32 * 4) as *mut u32).write_volatile(1 << (n % 32));
        asm!("dsb", options(nostack));
        let word = (&raw mut ASKED).cast::<u32>().add(n / 32);
        word.write_volatile(word.read_volatile() | 1 << (n % 32));
    }
}

/// Wait for the line `n`, from 0 to 239: 0, or 1 when another fiber waits
/// for it. A cancellation ends the wait too.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_wait(n: i64) -> i64 {
    let n = n as usize;
    let own = served(n);
    if own {
        answer();
        // SAFETY: only fibers use it.
        unsafe {
            let word = &mut *(&raw mut WOKEN).cast::<u32>().add(n / 32);
            if *word >> (n % 32) & 1 != 0 {
                *word &= !(1 << (n % 32));
                return 0;
            }
        }
    }
    if !fiber::listen(n) {
        return 1;
    }
    if own {
        fiber::park_listening();
        return 0;
    }
    // SAFETY: the registers of the interrupt controller.
    unsafe { ((LINE_ON + n / 32 * 4) as *mut u32).write_volatile(1 << (n % 32)) };
    fiber::park_listening();
    // SAFETY: as above.
    unsafe { ((LINE_OFF + n / 32 * 4) as *mut u32).write_volatile(1 << (n % 32)) };
    0
}

/// Let the fibers go on whose line asked.
fn answer() {
    for k in 0..8 {
        // SAFETY: the handler writes the bits.
        let mut bits = critical(|| unsafe {
            let word = (&raw mut ASKED).cast::<u32>().add(k);
            let bits = word.read_volatile();
            word.write_volatile(0);
            bits
        });
        while bits != 0 {
            let bit = bits.trailing_zeros() as usize;
            if !fiber::heard(k * 32 + bit) && served(k * 32 + bit) {
                // SAFETY: only fibers use it.
                unsafe { *(&raw mut WOKEN).cast::<u32>().add(k) |= 1 << bit };
            }
            bits &= bits - 1;
        }
    }
}

/// Stop the processor until the next interrupt, unless a line asked since
/// [`answer`]: one masked interrupt is enough to wake it.
fn rest_unless_asked() {
    critical(|| {
        // SAFETY: as in `answer`.
        if unsafe { (&raw const ASKED).read_volatile() } == [0; 8] {
            rest();
        }
    });
}

// ----------------------------------------------------- 64-bit atomic steps

// The processor has them up to 32 bits; the compiler calls these for the
// counts of 64. An interrupt is the only thing that could come between.
macro_rules! step {
    ($($name:ident $f:expr;)*) => {$(
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(at: *mut u64, v: u64, _: i32) -> u64 {
            critical(|| {
                // SAFETY: compiled code passes the address of a count.
                unsafe {
                    let old = at.read_volatile();
                    let f: fn(u64, u64) -> u64 = $f;
                    at.write_volatile(f(old, v));
                    old
                }
            })
        }
    )*};
}

step! {
    __atomic_exchange_8 |_, v| v;
    __atomic_fetch_add_8 |a, v| a.wrapping_add(v);
    __atomic_fetch_sub_8 |a, v| a.wrapping_sub(v);
    __atomic_fetch_and_8 |a, v| a & v;
    __atomic_fetch_or_8 |a, v| a | v;
    __atomic_fetch_xor_8 |a, v| a ^ v;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __atomic_load_8(at: *const u64, _: i32) -> u64 {
    // SAFETY: as above.
    critical(|| unsafe { at.read_volatile() })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __atomic_store_8(at: *mut u64, v: u64, _: i32) {
    // SAFETY: as above.
    critical(|| unsafe { at.write_volatile(v) })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __atomic_compare_exchange_8(at: *mut u64, seen: *mut u64, v: u64, _: i32, _: i32) -> bool {
    // SAFETY: as above, and `seen` is a place of the caller's.
    critical(|| unsafe {
        let old = at.read_volatile();
        if old == *seen {
            at.write_volatile(v);
            return true;
        }
        *seen = old;
        false
    })
}
