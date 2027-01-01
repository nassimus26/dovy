// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The machine timer, and the platform's interrupt controller (PLIC), where
//! SiFive's chips have them.

use super::{critical, speed};
use core::arch::asm;

/// The interrupt lines the controller has room for here.
pub const LINES: usize = 128;

/// The instructions of the processor, for the assembler.
macro_rules! arch {
    () => {
        ".attribute arch, \"rv32imac_zicsr\""
    };
}
pub(super) use arch;

unsafe extern "C" {
    /// Every trap comes to one place.
    #[link_name = "dovy_board_trap_entry"]
    pub(super) fn traps();
}
pub(super) const VECTORED: usize = 0;

/// The timer or a device asks: whether `cause` is one of them.
pub(super) fn interrupt(cause: u32) -> bool {
    match cause {
        7 => next_tick(),
        11 => device(),
        _ => return false,
    }
    true
}

// -------------------------------------------------------------------- clock

const TIME: *const u32 = 0x0200_bff8 as *const u32;
const TIME_NEXT: *mut u32 = 0x0200_4000 as *mut u32;

/// The timer's count, in two halves the processor reads one by one.
pub(super) fn count() -> u64 {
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

/// The timer and the interrupt controller, from now on.
pub fn start_clock() {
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

pub fn line_on(n: usize) {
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

pub fn line_off(n: usize) {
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
    // SAFETY: the registers of the interrupt controller.
    unsafe {
        let n = TURN.read_volatile() as usize;
        if n == 0 || n >= LINES {
            return;
        }
        if super::serve(n) {
            TURN.write_volatile(n as u32);
        } else {
            let owed = (&raw mut OWED).cast::<u32>().add(n / 32);
            owed.write_volatile(owed.read_volatile() | 1 << (n % 32));
            line_off(n);
            super::super::asked(n);
        }
    }
}
