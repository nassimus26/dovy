// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What depends on the processor, for a Cortex-M: the vector table and the
//! start of the program, a clock counted by SysTick, the change of task,
//! the interrupt controller, and what stops a stack that overflows.

use core::arch::{asm, global_asm};

/// The interrupt lines the processor has room for.
#[cfg(cortex = "v6m")]
pub(super) const LINES: usize = 32;
#[cfg(not(cortex = "v6m"))]
pub(super) const LINES: usize = 240;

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
    // The lines come sixteen by sixteen, each group in a section of its own:
    // the linker's script takes those the chip has.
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
    ".macro group n",
    ".section .vectors.\\n, \"a\"",
    ".rept 16",
    "line %line_number",
    ".set line_number, line_number + 1",
    ".endr",
    ".endm",
    ".set group_number, 0",
    ".rept {lines} / 16",
    "group %group_number",
    ".set group_number, group_number + 1",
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
    ".global dovy_board_quiet",
    ".thumb_func",
    "dovy_board_quiet:",
    "bx lr",
    ".weak dovy_board_panic",
    ".thumb_set dovy_board_panic, dovy_board_quiet",
    // As do its `@Allocate` and its `@Deallocate`.
    ".weak dovy_board_allocate",
    ".thumb_set dovy_board_allocate, dovy_board_quiet",
    ".weak dovy_board_deallocate",
    ".thumb_set dovy_board_deallocate, dovy_board_quiet",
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

/// Stop the processor until the next interrupt.
pub fn rest() {
    // SAFETY: the clock's interrupt comes each millisecond.
    unsafe { asm!("wfi", options(nomem, nostack)) }
}

/// Mask the interrupts: whether they were already.
pub(super) fn mask() -> bool {
    let mask: u32;
    // SAFETY: the caller puts the mask back.
    unsafe { asm!("mrs {}, primask", "cpsid i", out(reg) mask, options(nostack)) };
    mask & 1 != 0
}

/// Put the mask back as [`mask`] found it.
pub(super) fn unmask(before: bool) {
    if !before {
        // SAFETY: as they were.
        unsafe { asm!("cpsie i", options(nostack)) };
    }
}

/// Run `f` with no interrupt in the middle of it.
pub(super) fn critical<R>(f: impl FnOnce() -> R) -> R {
    let before = mask();
    let r = f();
    unmask(before);
    r
}

/// Whether the running code may give way to another fiber: not in an
/// interrupt handler, nor with interrupts masked.
pub fn may_wait() -> bool {
    let (mask, handler): (u32, u32);
    // SAFETY: two registers of the processor, read.
    unsafe { asm!("mrs {}, primask", "mrs {}, ipsr", out(reg) mask, out(reg) handler, options(nomem, nostack)) };
    mask & 1 == 0 && handler & 0x1ff == 0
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
    (&raw const super::__dovy_clock as u32 / 1000).max(1)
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
    // In two steps, each within 32 bits: a division of 64 is 900 bytes.
    let part = (per_tick() - 1 - left.min(per_tick() - 1)) * 1000;
    let (micros, rest) = (part / per_tick(), part % per_tick());
    ticks * 1_000_000 + u64::from(micros * 1000 + rest * 1000 / per_tick())
}

/// Count the milliseconds from now on.
pub(super) fn start_clock() {
    // SAFETY: the timer's registers, before anything else runs.
    unsafe {
        TICK_RELOAD.write_volatile(per_tick() - 1);
        TICK_VALUE.write_volatile(0);
        TICK_CONTROL.write_volatile(7);
    }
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

global_asm!(
    ".section .text.dovy_board_switch, \"ax\"",
    ".global dovy_board_switch",
    ".type dovy_board_switch, %function",
    ".thumb_func",
    "dovy_board_switch:",
    change_stack!(),
);

/// The words `dovy_board_switch` leaves on a stack, the address it goes on
/// at the last.
pub(super) const SAVED: usize = 10;

/// Make the lowest bytes of the running task's stack read-only, so that one
/// that overflows faults instead of writing over the heap. The stack of
/// `main` (0) is at the start of the memory and needs none. A processor
/// with no memory protection unit has the check of `fiber::check_stack`
/// alone, when a task waits.
#[cfg(not(cortex = "v8m"))]
pub(super) fn guard(stack: usize) {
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

/// A Cortex-M33 has a limit for the stack: `dovy_board_switch` sets it.
#[cfg(cortex = "v8m")]
pub(super) fn guard(_stack: usize) {}

// -------------------------------------------------------------- interrupts

const LINE_ON: usize = 0xe000_e100;
const LINE_OFF: usize = 0xe000_e180;

pub(super) fn line_on(n: usize) {
    // SAFETY: the registers of the interrupt controller.
    unsafe { ((LINE_ON + n / 32 * 4) as *mut u32).write_volatile(1 << (n % 32)) };
}

pub(super) fn line_off(n: usize) {
    // SAFETY: as above; the line is off when this returns.
    unsafe {
        ((LINE_OFF + n / 32 * 4) as *mut u32).write_volatile(1 << (n % 32));
        asm!("dsb", options(nostack));
    }
}

/// The handler of every line: turn it off, since its device goes on asking
/// until the program answers it, and note it.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_line() {
    let number: u32;
    // SAFETY: the number of the running exception, 16 for the line 0.
    unsafe { asm!("mrs {}, ipsr", out(reg) number, options(nomem, nostack)) };
    let n = (number & 0x1ff) as usize - 16;
    line_off(n);
    super::asked(n);
}
