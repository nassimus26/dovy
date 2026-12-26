// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the runtime asks of a microcontroller (chapter 23.8), a Cortex-M
//! with no operating system: the vector table and the start of the
//! program, a clock counted by SysTick, and a console through the debug
//! probe or the emulator (semihosting). The same functions as `host.rs`
//! asks of a page.
//!
//! The linker's script (`dovy_cli`: `board.rs`) gives the addresses.

use core::arch::{asm, global_asm};

unsafe extern "C" {
    /// The processor's clock in hertz, as the address of a symbol.
    static __dovy_clock: u8;
    fn main(argc: i32, argv: usize) -> i32;
}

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
    ".rept 240",
    ".word dovy_board_fault_entry",
    ".endr",
    ".section .text.dovy_board_reset, \"ax\"",
    ".global dovy_board_reset",
    ".type dovy_board_reset, %function",
    ".thumb_func",
    "dovy_board_reset:",
    "ldr r0, =__data_start",
    "ldr r1, =__data_end",
    "ldr r2, =__data_load",
    "b 2f",
    "1: ldr r3, [r2], #4",
    "str r3, [r0], #4",
    "2: cmp r0, r1",
    "blo 1b",
    "ldr r0, =__bss_start",
    "ldr r1, =__bss_end",
    "movs r3, #0",
    "b 4f",
    "3: str r3, [r0], #4",
    "4: cmp r0, r1",
    "blo 3b",
    "bl dovy_board_start",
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
    "ldr r1, =dovy_board_ask_at",
    "bic r1, r1, #1",
    "ldr r2, [r0, #24]",
    "cmp r1, r2",
    "bne 1f",
    "adds r2, #2",
    "str r2, [r0, #24]",
    "mov r2, #-1",
    "str r2, [r0]",
    "bx lr",
    "1: ldr r0, =__stack_top",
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
/// here.
pub fn exit(status: i32) -> ! {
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
        let status = main(0, 0);
        exit(status)
    }
}

#[unsafe(no_mangle)]
extern "C" fn dovy_board_fault() -> ! {
    write(2, b"failure: the processor stopped the program: an address that does not exist, or a stack overflow\n");
    exit(crate::FAILURE_STATUS)
}

/// Fibers cannot park here.
pub fn can_park() -> bool {
    false
}

pub fn park(_: usize) {}
pub fn wake(_: usize, _: bool) {}
pub fn start(_: usize) {}
pub fn alarm(_: f64) {}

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
