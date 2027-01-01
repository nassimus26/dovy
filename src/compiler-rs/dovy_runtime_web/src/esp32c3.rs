// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The system timer and the interrupt matrix of the ESP32-C3. A device
//! asks by a source, which the matrix leads to one of the processor's 31
//! lines: the timer has the first, and every other source the second.
//! The numbers of the program are those of the sources.

use super::{critical, speed};
use core::arch::{asm, global_asm};

/// The sources there are, 62, in words of 32.
pub const LINES: usize = 64;

/// The instructions of the processor, for the assembler.
macro_rules! arch {
    () => {
        ".attribute arch, \"rv32imc_zicsr\""
    };
}
pub(super) use arch;

// The processor always goes to the entry of its table for the line that
// asks, and to the first one for a fault.
global_asm!(
    ".section .text.dovy_board_traps, \"ax\"",
    ".type dovy_board_traps, @function",
    ".global dovy_board_traps",
    ".p2align 8",
    ".option push",
    ".option norvc",
    "dovy_board_traps:",
    ".rept 32",
    "j dovy_board_trap_entry",
    ".endr",
    ".option pop",
);

unsafe extern "C" {
    #[link_name = "dovy_board_traps"]
    pub(super) fn traps();
    static __ram_start: u8;
}
pub(super) const VECTORED: usize = 1;

/// The timer or a device asks: whether `line` is one of the two in use.
pub(super) fn interrupt(line: u32) -> bool {
    match line {
        TIMER_LINE => next_tick(),
        DEVICE_LINE => device(),
        _ => return false,
    }
    true
}

const fn at(address: usize) -> *mut u32 {
    address as *mut u32
}

// -------------------------------------------------------------------- clock

const TIMER: usize = 0x6002_3000;
const TIMER_SET: *mut u32 = at(TIMER);
const ASK: *mut u32 = at(TIMER + 0x04);
const NEXT_HIGH: *mut u32 = at(TIMER + 0x1c);
const NEXT_LOW: *mut u32 = at(TIMER + 0x20);
const NEXT_SET: *mut u32 = at(TIMER + 0x34);
const HIGH: *mut u32 = at(TIMER + 0x40);
const LOW: *mut u32 = at(TIMER + 0x44);
const NEXT_LOAD: *mut u32 = at(TIMER + 0x50);
const TIMER_ON: *mut u32 = at(TIMER + 0x64);
const TIMER_CLEAR: *mut u32 = at(TIMER + 0x6c);

/// The timer's count, which it copies to two registers when asked.
pub(super) fn count() -> u64 {
    // SAFETY: the timer's registers; the interrupt, which counts too, does
    // not come between the request and the answer.
    critical(|| unsafe {
        ASK.write_volatile(1 << 30);
        while ASK.read_volatile() & 1 << 29 == 0 {}
        u64::from(HIGH.read_volatile()) << 32 | u64::from(LOW.read_volatile())
    })
}

/// Ask for the timer's interrupt in a millisecond.
fn next_tick() {
    let next = count() + u64::from(speed() / 1000);
    // SAFETY: as above; the time counts from the last write.
    unsafe {
        TIMER_CLEAR.write_volatile(1);
        NEXT_HIGH.write_volatile((next >> 32) as u32);
        NEXT_LOW.write_volatile(next as u32);
        NEXT_LOAD.write_volatile(1);
    }
}

/// The two watchdogs that run from the start, and the one of the supply:
/// the register that opens each, its key, the register that sets it, and
/// what that one is given.
const WATCHDOGS: [(usize, u32, usize, u32); 3] = [
    (0x6000_80a8, 0x50d8_3aa1, 0x6000_8090, 0),
    (0x6000_80b0, 0x8f1d_312a, 0x6000_80ac, 1 << 31),
    (0x6001_f064, 0x50d8_3aa1, 0x6001_f048, 0),
];

/// The timer and the interrupt matrix, from now on.
pub fn start_clock() {
    // SAFETY: registers of the chip, before anything else runs.
    unsafe {
        for (lock, key, set, value) in WATCHDOGS {
            at(lock).write_volatile(key);
            at(set).write_volatile(value);
            at(lock).write_volatile(0);
        }
        // Nothing is below the memory: a stack that leaves it faults.
        asm!(
            "csrw pmpaddr2, {low}",
            "csrw pmpaddr3, {high}",
            "csrs pmpcfg0, {none}",
            low = in(reg) 0x3c80_0000u32 >> 2,
            high = in(reg) &raw const __ram_start as u32 >> 2,
            none = in(reg) 0x8800_0000u32,
            options(nostack),
        );
        // What started the program may have left a source on.
        for n in 0..SOURCES {
            WAY.add(n).write_volatile(0);
        }
        TIMER_SET.write_volatile(TIMER_SET.read_volatile() | 1 << 31 | 1 << 30 | 1 << 24);
        NEXT_SET.write_volatile(0);
        next_tick();
        TIMER_ON.write_volatile(1);
        WAY.add(TIMER_SOURCE).write_volatile(TIMER_LINE);
        BY_EDGE.write_volatile(0);
        for line in [TIMER_LINE, DEVICE_LINE] {
            RANK.add(line as usize).write_volatile(1);
        }
        LEAST.write_volatile(1);
        LINE_ON.write_volatile(1 << TIMER_LINE | 1 << DEVICE_LINE);
        asm!("csrsi mstatus, 8", options(nostack));
    }
}

// --------------------------------------------------------------- interrupts

const TIMER_LINE: u32 = 1;
const DEVICE_LINE: u32 = 2;
const SOURCES: usize = 62;
const TIMER_SOURCE: usize = 37;

const MATRIX: usize = 0x600c_2000;
/// For each source, the line it goes to; 0 for none.
const WAY: *mut u32 = at(MATRIX);
/// The sources that ask, one bit each.
const ASKING: *mut u32 = at(MATRIX + 0xf8);
const LINE_ON: *mut u32 = at(MATRIX + 0x104);
const BY_EDGE: *mut u32 = at(MATRIX + 0x108);
const RANK: *mut u32 = at(MATRIX + 0x114);
const LEAST: *mut u32 = at(MATRIX + 0x194);

/// The sources that go to the devices' line.
static mut ON: [u32; LINES / 32] = [0; LINES / 32];

fn lead(n: usize, on: bool) {
    // The timer is the runtime's.
    if n >= SOURCES || n == TIMER_SOURCE {
        return;
    }
    // SAFETY: the registers of the matrix, whose handler does not come in
    // between.
    critical(|| unsafe {
        let word = (&raw mut ON).cast::<u32>().add(n / 32);
        let bit = 1 << (n % 32);
        word.write_volatile(if on { word.read_volatile() | bit } else { word.read_volatile() & !bit });
        WAY.add(n).write_volatile(if on { DEVICE_LINE } else { 0 });
    });
}

pub fn line_on(n: usize) {
    lead(n, true);
}

pub fn line_off(n: usize) {
    lead(n, false);
}

/// Devices ask: run the program's function for the source of each, or note
/// it for the fiber that waits. One that still asks comes here again.
fn device() {
    for k in 0..LINES / 32 {
        // SAFETY: the registers of the matrix, and a word of the handler's.
        let mut asking =
            unsafe { ASKING.add(k).read_volatile() & (&raw const ON).cast::<u32>().add(k).read_volatile() };
        while asking != 0 {
            let n = k * 32 + asking.trailing_zeros() as usize;
            asking &= asking - 1;
            if !super::serve(n) {
                line_off(n);
                super::super::asked(n);
            }
        }
    }
}
