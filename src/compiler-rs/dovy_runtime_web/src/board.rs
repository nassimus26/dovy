// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the runtime asks of a microcontroller (chapter 23.8), with no
//! operating system: the start of the program, the tasks, the interrupt
//! lines, and a console through the debug probe or the emulator
//! (semihosting). The same functions as `host.rs` asks of a page. What
//! depends on the processor is in `cortex.rs` and `riscv.rs`.
//!
//! The linker's script (`dovy_cli`: `board.rs`) gives the addresses.

use crate::fiber;
use alloc::vec::Vec;
use core::ptr::null_mut;

#[cfg_attr(target_arch = "arm", path = "cortex.rs")]
#[cfg_attr(target_arch = "riscv32", path = "riscv.rs")]
mod cpu;
mod memory;

use cpu::{LINES, SAVED, critical, guard, line_off, line_on, start_clock};
pub use cpu::{may_wait, now, rest};

unsafe extern "C" {
    /// The processor's clock in hertz, as the address of a symbol.
    static __dovy_clock: u8;
    static __heap_end: u8;
    static __ram_end: u8;
    /// How many interrupt lines the table holds, as the address of a symbol.
    static __dovy_lines: u8;
    fn main(argc: i32, argv: usize) -> i32;
    /// The compiler's `ENTRY_SYMBOL`, which runs `fun main`.
    fn dovy_entry();
    /// The function marked `@PanicHandler`, or one that does nothing.
    fn dovy_board_panic();
}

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

/// Whether the program failed, which calls its `@PanicHandler` once.
static mut FAILED: bool = false;

/// The end of the program: the emulator stops with `status`, a board stays
/// here. One that failed calls its `@PanicHandler` first, with interrupts
/// masked, and once: that function may fail too.
pub fn exit(status: i32) -> ! {
    // SAFETY: one thread, and no interrupt once it is set.
    unsafe {
        if status == crate::FAILURE_STATUS && !FAILED {
            cpu::mask();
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

// ------------------------------------------------------------------- clock

/// A microcontroller has no calendar: the time since the start.
pub fn wall_now() -> i64 {
    now() as i64
}

// ------------------------------------------------------------------- start

#[unsafe(no_mangle)]
extern "C" fn dovy_board_start() -> ! {
    // SAFETY: before anything else runs; the registers are the core's own.
    unsafe {
        fiber::ready();
        start_clock();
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
    for n in (0..&raw const __dovy_lines as usize).filter(|n| served(*n)) {
        line_on(n);
    }
}

/// The start of a `freestanding` program, which the compiler proved to
/// allocate nothing and to wait for nothing. The clock runs, so that a
/// `rest` ends within a millisecond.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_bare() -> ! {
    // SAFETY: as in `dovy_board_start`.
    unsafe {
        start_clock();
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
    // A stack that overflowed may have written over them.
    // SAFETY: one thread, and nothing runs after this.
    unsafe {
        CONSOLE = [0; 2];
        FAILED = false;
    }
    write(2, b"failure: the processor stopped the program: an address that does not exist, or a stack overflow\n");
    exit(crate::FAILURE_STATUS)
}

// ------------------------------------------------------------------- tasks

// A task has a stack of its own and runs until it parks: `switch` then
// leaves its registers on that stack and takes those of the next one.
// Everything runs on one stack pointer, handlers included.
unsafe extern "C" {
    /// Leave this stack, whose pointer goes to `from`, for the stack `to`,
    /// whose lowest address is `limit`, or 0 for that of `main`.
    fn dovy_board_switch(from: *mut usize, to: usize, limit: usize);
}

/// The fibers that may go on, and the tasks to start (`true`), in turn: a
/// `Vec`, whose code is a third of a `VecDeque`'s, for the few there are.
static mut TURNS: Vec<(usize, bool)> = Vec::new();
/// When `dovy_web_tick` is to be called; 0 for never.
static mut ALARM: u64 = 0;
/// Where the stack pointer of a task that is over goes.
static mut OVER: usize = 0;

fn turns() -> &'static mut Vec<(usize, bool)> {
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
    turns().push((fiber, false));
}

pub fn start(fiber: usize) {
    turns().push((fiber, true));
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
            let next = if turns().is_empty() { None } else { Some(turns().remove(0)) };
            match next {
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

// -------------------------------------------------- registers and interrupts

// What `src/std/board` calls. Each access is one instruction, made in the order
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

unsafe extern "C" {
    /// The handlers of the lines, in the table the processor reads.
    static dovy_board_lines: [usize; LINES];
    fn dovy_board_unserved();
}

/// The memory after the heap, which the runtime leaves to the program: its
/// address, or with `end` the one after it.
#[unsafe(no_mangle)]
extern "C" fn dovy_board_spare(end: i64) -> i64 {
    let at = if end != 0 { &raw const __ram_end } else { &raw const __heap_end };
    at as usize as i64
}

/// Mask the interrupts: 1 when they were already, for [`dovy_board_unmask`].
#[unsafe(no_mangle)]
extern "C" fn dovy_board_mask() -> i64 {
    // `critical` of the `board` package puts the mask back.
    i64::from(cpu::mask())
}

#[unsafe(no_mangle)]
extern "C" fn dovy_board_unmask(before: i64) {
    cpu::unmask(before != 0);
}

/// The line `n` asked, and the program has no function for it: the
/// scheduler finds the fiber that waits.
fn asked(n: usize) {
    // SAFETY: called by the handler; the scheduler reads the bits with
    // interrupts masked.
    unsafe {
        let word = (&raw mut ASKED).cast::<u32>().add(n / 32);
        word.write_volatile(word.read_volatile() | 1 << (n % 32));
    }
}

/// Whether the program has a function for the line `n`.
fn served(n: usize) -> bool {
    if n >= &raw const __dovy_lines as usize {
        return false;
    }
    // SAFETY: a constant table of that many words, read past the optimizer, which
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
    // SAFETY: `src/std/board` checked `place`; no interrupt comes in between.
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
    line_on(n);
    fiber::park_listening();
    line_off(n);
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

/// A board's tasks have a stack each: none sleeps on top of another.
pub const SLEEPS: bool = false;
pub fn sleep_until(_: u64) {}
