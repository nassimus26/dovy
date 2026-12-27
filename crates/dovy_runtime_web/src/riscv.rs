// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What depends on the processor, for a 32-bit RISC-V in machine mode: the
//! start of the program and its one trap handler, the machine timer, the
//! change of task, and the platform's interrupt controller (PLIC). The
//! timer and the controller are where SiFive's chips have them.

use core::arch::{asm, global_asm};

/// The interrupt lines the controller has room for here.
pub(super) const LINES: usize = 128;

// The program starts at the first address of the flash. The stack stands at
// the start of the memory, below the data, so that one that overflows faults
// instead of writing over the data.
global_asm!(
    ".attribute arch, \"rv32imac_zicsr\"",
    ".section .vectors, \"ax\"",
    ".global dovy_board_reset",
    ".type dovy_board_reset, @function",
    "dovy_board_reset:",
    "csrw mie, zero",
    "la sp, __stack_top",
    "la t0, dovy_board_trap_entry",
    "csrw mtvec, t0",
    // The program is read and run, and never written: a stack that leaves
    // the memory for it faults too, where both are in one memory.
    "la t0, __flash_start",
    "srli t0, t0, 2",
    "csrw pmpaddr0, t0",
    "la t0, __flash_end",
    "srli t0, t0, 2",
    "csrw pmpaddr1, t0",
    "li t0, 0x8d00",
    "csrw pmpcfg0, t0",
    "la a0, __data_start",
    "la a1, __data_end",
    "la a2, __data_load",
    "j 2f",
    "1: lw a3, 0(a2)",
    "sw a3, 0(a0)",
    "addi a2, a2, 4",
    "addi a0, a0, 4",
    "2: bltu a0, a1, 1b",
    "la a0, __bss_start",
    "la a1, __bss_end",
    "j 4f",
    "3: sw zero, 0(a0)",
    "addi a0, a0, 4",
    "4: bltu a0, a1, 3b",
    "la t0, __ram_start",
    "addi t0, t0, 160",
    "la t1, dovy_board_limit",
    "sw t0, 0(t1)",
    // `dovy_board_start`, or `dovy_board_bare` for a program with no heap
    // and no tasks: the linker's script says which, and leaves the other
    // out with all it needs.
    "la t0, __dovy_start",
    "jalr t0",
    "5: j 5b",
    // The functions of the program marked `@Interrupt(n)` are called
    // `dovy_board_irq_n`, and take the place of what stands here for them.
    ".section .rodata.dovy_board_lines, \"a\"",
    ".p2align 2",
    ".global dovy_board_lines",
    "dovy_board_lines:",
    ".altmacro",
    ".macro line n",
    ".weak dovy_board_irq_\\n",
    ".set dovy_board_irq_\\n, dovy_board_unserved",
    ".word dovy_board_irq_\\n",
    ".endm",
    ".set line_number, 0",
    ".rept {lines}",
    "line %line_number",
    ".set line_number, line_number + 1",
    ".endr",
    ".noaltmacro",
    // The program's `@PanicHandler` takes the place of this one.
    ".section .text.dovy_board_unserved, \"ax\"",
    ".type dovy_board_unserved, @function",
    ".global dovy_board_unserved",
    "dovy_board_unserved:",
    "ret",
    ".section .text.dovy_board_quiet, \"ax\"",
    ".type dovy_board_quiet, @function",
    ".global dovy_board_quiet",
    "dovy_board_quiet:",
    "ret",
    ".weak dovy_board_panic",
    ".set dovy_board_panic, dovy_board_quiet",
    // As do its `@Allocate` and its `@Deallocate`.
    ".weak dovy_board_allocate",
    ".set dovy_board_allocate, dovy_board_quiet",
    ".weak dovy_board_deallocate",
    ".set dovy_board_deallocate, dovy_board_quiet",
    // Every interrupt and every fault, on the stack of what it comes in the
    // middle of, unless that one is at its end.
    ".section .text.dovy_board_trap_entry, \"ax\"",
    ".type dovy_board_trap_entry, @function",
    ".p2align 2",
    "dovy_board_trap_entry:",
    "csrw mscratch, t0",
    "la t0, dovy_board_limit",
    "lw t0, 0(t0)",
    "bltu sp, t0, 1f",
    // The limit itself may have been written over.
    "la t0, __ram_start + 160",
    "bltu sp, t0, 1f",
    "csrr t0, mscratch",
    "addi sp, sp, -80",
    "sw ra, 0(sp)",
    "sw t0, 4(sp)",
    "sw t1, 8(sp)",
    "sw t2, 12(sp)",
    "sw t3, 16(sp)",
    "sw t4, 20(sp)",
    "sw t5, 24(sp)",
    "sw t6, 28(sp)",
    "sw a0, 32(sp)",
    "sw a1, 36(sp)",
    "sw a2, 40(sp)",
    "sw a3, 44(sp)",
    "sw a4, 48(sp)",
    "sw a5, 52(sp)",
    "sw a6, 56(sp)",
    "sw a7, 60(sp)",
    // A trap inside this one changes them.
    "csrr t0, mstatus",
    "sw t0, 64(sp)",
    "csrr a0, mcause",
    "csrr a1, mepc",
    "addi a2, sp, 32",
    "call dovy_board_trap",
    "csrw mepc, a0",
    "lw t0, 64(sp)",
    "csrw mstatus, t0",
    "lw ra, 0(sp)",
    "lw t0, 4(sp)",
    "lw t1, 8(sp)",
    "lw t2, 12(sp)",
    "lw t3, 16(sp)",
    "lw t4, 20(sp)",
    "lw t5, 24(sp)",
    "lw t6, 28(sp)",
    "lw a0, 32(sp)",
    "lw a1, 36(sp)",
    "lw a2, 40(sp)",
    "lw a3, 44(sp)",
    "lw a4, 48(sp)",
    "lw a5, 52(sp)",
    "lw a6, 56(sp)",
    "lw a7, 60(sp)",
    "addi sp, sp, 80",
    "mret",
    "1: la t0, dovy_board_limit",
    "sw zero, 0(t0)",
    "la sp, __stack_top",
    "call dovy_board_fault",
    // The debugger and the emulator know these three instructions, of 32
    // bits each, for a request.
    ".section .text.dovy_board_ask, \"ax\"",
    ".global dovy_board_ask",
    ".type dovy_board_ask, @function",
    ".p2align 4",
    ".option push",
    ".option norvc",
    "dovy_board_ask:",
    "slli zero, zero, 0x1f",
    ".global dovy_board_ask_at",
    "dovy_board_ask_at:",
    "ebreak",
    "srai zero, zero, 7",
    "ret",
    ".option pop",
    ".section .text.dovy_board_switch, \"ax\"",
    ".global dovy_board_switch",
    ".type dovy_board_switch, @function",
    "dovy_board_switch:",
    "addi sp, sp, -64",
    "sw s0, 0(sp)",
    "sw s1, 4(sp)",
    "sw s2, 8(sp)",
    "sw s3, 12(sp)",
    "sw s4, 16(sp)",
    "sw s5, 20(sp)",
    "sw s6, 24(sp)",
    "sw s7, 28(sp)",
    "sw s8, 32(sp)",
    "sw s9, 36(sp)",
    "sw s10, 40(sp)",
    "sw s11, 44(sp)",
    "sw ra, 60(sp)",
    "sw sp, 0(a0)",
    "bnez a2, 1f",
    "la a2, __ram_start",
    "1: addi a2, a2, 160",
    // No limit between the two stacks.
    "la t0, dovy_board_limit",
    "sw zero, 0(t0)",
    "mv sp, a1",
    "sw a2, 0(t0)",
    "lw s0, 0(sp)",
    "lw s1, 4(sp)",
    "lw s2, 8(sp)",
    "lw s3, 12(sp)",
    "lw s4, 16(sp)",
    "lw s5, 20(sp)",
    "lw s6, 24(sp)",
    "lw s7, 28(sp)",
    "lw s8, 32(sp)",
    "lw s9, 36(sp)",
    "lw s10, 40(sp)",
    "lw s11, 44(sp)",
    "lw ra, 60(sp)",
    "addi sp, sp, 64",
    "ret",
    lines = const LINES,
);

/// The words `dovy_board_switch` leaves on a stack, the address it goes on
/// at the last.
pub(super) const SAVED: usize = 16;

/// Below this address the running stack has no room for a trap. The trap
/// handler reads it, each millisecond at least, so a stack that overflows is
/// seen soon, and may have written over the heap before.
#[unsafe(no_mangle)]
static mut dovy_board_limit: usize = 0;

/// `dovy_board_switch` sets the limit of the stack.
pub(super) fn guard(_stack: usize) {}

unsafe extern "C" {
    static dovy_board_ask_at: u8;
}

const TIMER: u32 = 1 << 31 | 7;
const DEVICE: u32 = 1 << 31 | 11;
const BREAKPOINT: u32 = 3;

/// What stopped the program at `at`: where it goes on. `kept` is where the
/// registers `a0` and those after it are.
#[unsafe(no_mangle)]
unsafe extern "C" fn dovy_board_trap(cause: u32, at: usize, kept: *mut u32) -> usize {
    match cause {
        TIMER => next_tick(),
        DEVICE => device(),
        // With no debugger attached, the breakpoint that asks for the
        // console comes here: it answers -1, and the program goes on.
        // SAFETY: the address of an instruction, and the kept `a0`.
        BREAKPOINT if at == &raw const dovy_board_ask_at as usize => unsafe {
            kept.write(u32::MAX);
            return at + 4;
        },
        _ => super::dovy_board_fault(),
    }
    at
}

// -------------------------------------------------------------------- waits

const MASK: u32 = 1 << 3;

/// Stop the processor until the next interrupt.
pub fn rest() {
    // SAFETY: the clock's interrupt comes each millisecond.
    unsafe { asm!("wfi", options(nomem, nostack)) }
}

/// Mask the interrupts: whether they were already.
pub(super) fn mask() -> bool {
    let before: u32;
    // SAFETY: the caller puts the mask back.
    unsafe { asm!("csrrci {}, mstatus, 8", out(reg) before, options(nostack)) };
    before & MASK == 0
}

/// Put the mask back as [`mask`] found it.
pub(super) fn unmask(before: bool) {
    if !before {
        // SAFETY: as they were.
        unsafe { asm!("csrsi mstatus, 8", options(nostack)) };
    }
}

/// Run `f` with no interrupt in the middle of it.
pub fn critical<R>(f: impl FnOnce() -> R) -> R {
    let before = mask();
    let r = f();
    unmask(before);
    r
}

/// Whether the running code may give way to another fiber: not in an
/// interrupt handler, which runs with interrupts masked, nor in `critical`.
pub fn may_wait() -> bool {
    let status: u32;
    // SAFETY: a register of the processor, read.
    unsafe { asm!("csrr {}, mstatus", out(reg) status, options(nomem, nostack)) };
    status & MASK != 0
}

// -------------------------------------------------------------------- clock

const TIME: *const u32 = 0x0200_bff8 as *const u32;
const TIME_NEXT: *mut u32 = 0x0200_4000 as *mut u32;

/// The speed of the timer in hertz, which is not the processor's.
fn speed() -> u32 {
    &raw const super::__dovy_clock as u32
}

/// The timer's count, in two halves the processor reads one by one.
fn count() -> u64 {
    // SAFETY: the timer's registers.
    unsafe {
        loop {
            let high = TIME.add(1).read_volatile();
            let low = TIME.read_volatile();
            if TIME.add(1).read_volatile() == high {
                return u64::from(high) << 32 | u64::from(low);
            }
        }
    }
}

/// Ask for the timer's interrupt in a millisecond.
fn next_tick() {
    let at = count() + u64::from((speed() / 1000).max(1));
    // SAFETY: as above; the first write puts the time out of reach while the
    // two halves do not go together.
    unsafe {
        TIME_NEXT.write_volatile(u32::MAX);
        TIME_NEXT.add(1).write_volatile((at >> 32) as u32);
        TIME_NEXT.write_volatile(at as u32);
    }
}

/// Nanoseconds since the start.
pub fn now() -> u64 {
    let (count, speed) = (count(), u64::from(speed()));
    count / speed * 1_000_000_000 + count % speed * 1_000_000_000 / speed
}

/// The timer and the interrupt controller, from now on.
pub(super) fn start_clock() {
    next_tick();
    // SAFETY: the controller's registers, before anything else runs: every
    // line is off, and one that is on goes through.
    unsafe {
        for k in 0..LINES / 32 {
            LINE_ON.add(k).write_volatile(0);
        }
        LEAST.write_volatile(0);
        asm!("csrw mie, {}", "csrsi mstatus, 8", in(reg) 1u32 << 11 | 1 << 7, options(nostack));
    }
}

// --------------------------------------------------------------- interrupts

const RANK: *mut u32 = 0x0c00_0000 as *mut u32;
const LINE_ON: *mut u32 = 0x0c00_2000 as *mut u32;
const LEAST: *mut u32 = 0x0c20_0000 as *mut u32;
/// Read, the line that asks; written, the line that was answered.
const TURN: *mut u32 = 0x0c20_0004 as *mut u32;

/// The lines that asked and were not answered: the controller keeps each
/// quiet until it is, which is when a fiber waits for it again.
static mut OWED: [u32; LINES / 32] = [0; LINES / 32];

pub(super) fn line_on(n: usize) {
    if n == 0 || n >= LINES {
        return;
    }
    // SAFETY: the registers of the interrupt controller, whose handler does
    // not come in between.
    critical(|| unsafe {
        let on = LINE_ON.add(n / 32);
        on.write_volatile(on.read_volatile() | 1 << (n % 32));
        let owed = (&raw mut OWED).cast::<u32>().add(n / 32);
        if owed.read_volatile() >> (n % 32) & 1 != 0 {
            owed.write_volatile(owed.read_volatile() & !(1 << (n % 32)));
            TURN.write_volatile(n as u32);
        }
        // Last: for QEMU, a line that already asked is seen at this write,
        // not when it is put on.
        RANK.add(n).write_volatile(1);
    });
}

pub(super) fn line_off(n: usize) {
    if n == 0 || n >= LINES {
        return;
    }
    // SAFETY: as above.
    critical(|| unsafe {
        let on = LINE_ON.add(n / 32);
        on.write_volatile(on.read_volatile() & !(1 << (n % 32)));
    });
}

/// A device asks: run the program's function for its line, or note it for
/// the fiber that waits.
fn device() {
    // SAFETY: the registers of the interrupt controller, and the table of
    // the program's functions.
    unsafe {
        let n = TURN.read_volatile() as usize;
        if n == 0 || n >= LINES {
            return;
        }
        if super::served(n) {
            let f = (&raw const super::dovy_board_lines).cast::<extern "C" fn()>().add(n).read_volatile();
            f();
            TURN.write_volatile(n as u32);
        } else {
            let owed = (&raw mut OWED).cast::<u32>().add(n / 32);
            owed.write_volatile(owed.read_volatile() | 1 << (n % 32));
            line_off(n);
            super::asked(n);
        }
    }
}
