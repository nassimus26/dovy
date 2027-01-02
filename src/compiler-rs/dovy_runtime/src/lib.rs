// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The Dovy runtime library.
//!
//! It is linked statically into every Dovy program and provides what
//! compiled code calls into: today the process entry point, output, text
//! formatting, allocation and failures; later reference counting, the cycle collector, fibers,
//! the scheduler and I/O (chapter 21.7).
//!
//! The runtime does not use Rust's standard library. It talks to the
//! operating system directly through `sys`, so an empty program stays
//! small and the same code can later serve WebAssembly and freestanding
//! targets (chapter 23.8).

#![no_std]

mod blocks;
mod counters;
mod cover;
mod crypto;
mod cycles;
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
mod diag;
mod epoch;
mod ffi;
mod fiber;
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
mod flight;
mod freed;
mod fs;
mod half;
mod io;
mod leaks;
mod live;
mod net;
mod pool;
mod process;
mod profile;
mod record;
mod records;
mod ring;
mod sampler;
mod seal;
mod search;
mod spread;
mod stats;
mod sys;
mod unwind;
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
mod walk;
mod watch;

use core::ffi::{c_char, c_int};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// What a program's `main`, which the compiler emits, calls: set up the
/// runtime and run `entry`, the compiler's `dovy_entry`, which runs
/// `fun main`. A C library has no `main`, and sets up its runtime at the
/// first call from C (chapter 15.2). `entry` is passed rather than linked
/// by name so that the same runtime archive serves both.
///
/// A program built this way answers `dovy monitor` and `dovy profile` and
/// keeps a flight recording (chapter 20.6); one built with
/// `[profile] monitor = false` enters through [`dovy_rt_main_bare`], and
/// the code of those is left out of it.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main(argc: c_int, argv: *const *const c_char, entry: extern "C" fn()) -> c_int {
    diag::use_monitor();
    dovy_rt_main_bare(argc, argv, entry)
}

/// [`dovy_rt_main`] for a program built with `[profile] monitor = false`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_bare(argc: c_int, argv: *const *const c_char, entry: extern "C" fn()) -> c_int {
    sys::tune_allocator();
    start_counting();
    stats::init();
    counters::init();
    hash_init();
    ARGC.store(argc.max(0) as usize, Ordering::Relaxed);
    ARGV.store(argv as *mut *const c_char, Ordering::Relaxed);
    record::init();
    fiber::init();
    io::init();
    sys::fault_init(stack_overflow);
    diag::init();
    // Where compiled code checks its stack, `main` and what the end of
    // the program releases run on a stack laid out for the check, as deep
    // as the system's own usually is.
    extern "C" fn run(entry: *mut u8) {
        // SAFETY: `entry` is the function `dovy_rt_main` was given.
        let entry: extern "C" fn() = unsafe { core::mem::transmute(entry) };
        entry();
        fiber::drop_task_failure();
        fiber::release_main_scope();
        // The tasks that still run read what is released below.
        fiber::release_root_scope();
        diag::ended();
        // Cycles still alive at the end are freed, so that the leak check
        // sees only real leaks; then the `lazy let`s. Cycles go first: a
        // `close()` of an object in one may use a `lazy let` (a timeout
        // uses the deadline's context key). What a release computes or
        // leaves in a cycle again is released on the next round, as is a
        // cycle that a `close()` made: a `close()` that always makes
        // another object to close does not keep the program from ending.
        let mut rounds = 0;
        loop {
            // A task that a `close()` of these starts ends with the root
            // scope, in `release_onces`; what it retired is released on
            // the next round, as is what the `close()` of a cycle retired.
            // Tasks that a `lazy let` still holds may retire more now: it
            // is all released once they have ended.
            let running = fiber::tasks_held();
            let retired = !running && epoch::flush();
            cycles::collect_if_linked();
            let onces = fiber::release_onces();
            rounds += 1;
            if !running && !onces && !retired && !epoch::left() && (!cycles::left() || rounds >= cycles::LAST_ROUNDS) {
                break;
            }
        }
    }
    match fiber::stack_forever() {
        // SAFETY: the stack is new, and no one else's.
        stack if fiber::CHECKED && !stack.is_null() => unsafe {
            let here = 0u8;
            fiber::main_c_stack(&raw const here as usize, stack as usize);
            ffi::on_stack(run, entry as *mut u8, stack.add(fiber::STACK_SIZE))
        },
        _ => run(entry as *mut u8),
    }
    check_leaks();
    record::ended(EXIT_STATUS.load(Ordering::Relaxed) as i32, false);
    stats::report();
    EXIT_STATUS.load(Ordering::Relaxed) as c_int
}

/// The command line, as the C start-up code gave it (chapter 3.9).
static ARGC: AtomicUsize = AtomicUsize::new(0);
static ARGV: core::sync::atomic::AtomicPtr<*const c_char> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());
/// The status `main` returned, or 1 after it returned an `Err`.
static EXIT_STATUS: AtomicU64 = AtomicU64::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_arg_count() -> i64 {
    if record::on()
        && let Some(n) = record::arg_count()
    {
        return n as i64;
    }
    ARGC.load(Ordering::Relaxed) as i64
}

/// # Safety
/// `out` is writable, and `index` is below [`dovy_rt_arg_count`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_arg_at(out: *mut Str, index: i64) {
    if record::on()
        && let Some(arg) = record::arg(index.max(0) as usize)
    {
        // SAFETY: `out` is writable.
        unsafe { out.write(new_str(arg.len(), |dst| dst.copy_from_slice(arg))) };
        return;
    }
    let argv = ARGV.load(Ordering::Relaxed);
    let ok = !argv.is_null() && index >= 0 && (index as usize) < ARGC.load(Ordering::Relaxed);
    // SAFETY: argv holds argc C strings, by the C start-up code.
    unsafe {
        let p = if ok { argv.add(index as usize).read() as *const u8 } else { core::ptr::null() };
        ffi::dovy_rt_from_c(out, p);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_set_exit_status(code: i64) {
    EXIT_STATUS.store(code as u64, Ordering::Relaxed);
}

/// # Safety
/// `s` points to a valid string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_print_error(s: *const Str) {
    // SAFETY: guaranteed by the caller.
    let text = unsafe { (*s).bytes() };
    // In a recorded run, a line printed is an ordered operation.
    let recorded = record::on();
    let want = if recorded { record::turn(record::OUTPUT, 2) } else { 0 };
    if recorded {
        printing();
    }
    if !(recorded || record::over()) || record::line(2, text, want) {
        sys::write_stderr(text);
        sys::write_stderr(b"\n");
    }
    if recorded {
        PRINTING.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------- error return traces

/// An `Err` was made at `site` (chapter 9.3): the function's name, a tab
/// and `file:line`, ending in a zero byte, in constant data.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_err_start(site: *const u8) {
    fiber::err_site(site, true);
}

/// A `?` at `site` passed an `Err` on.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_err_pass(site: *const u8) {
    fiber::err_site(site, false);
}

/// The current fiber's error return trace, as `__errorTrace()` gives it:
/// a line `\n  at name  file:line` for each site outside the prelude,
/// innermost first, with the names padded to the same width, then how
/// many sites were not kept.
///
/// # Safety
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_err_trace(out: *mut Str) {
    let (sites, count) = fiber::err_sites();
    let mut shown: [(&[u8], &[u8]); fiber::ERR_SITES] = [(&[], &[]); fiber::ERR_SITES];
    let mut n = 0;
    for &site in &sites[..count.min(fiber::ERR_SITES)] {
        if site.is_null() {
            continue;
        }
        // SAFETY: a site is a zero-terminated text in constant data.
        let text = unsafe { core::ffi::CStr::from_ptr(site.cast()) }.to_bytes();
        let tab = text.iter().position(|&b| b == b'\t').unwrap_or(0);
        let (name, at) = (&text[..tab], &text[(tab + 1).min(text.len())..]);
        if at.starts_with(b"<prelude>") {
            continue;
        }
        shown[n] = (name, at);
        n += 1;
    }
    let shown = &shown[..n];
    let width = shown.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let more = count.saturating_sub(fiber::ERR_SITES);
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    let mut m = more;
    while m > 0 || i == digits.len() {
        i -= 1;
        digits[i] = b'0' + (m % 10) as u8;
        m /= 10;
    }
    let digits = &digits[i..];
    let tail: [&[u8]; 3] = [b"\n  ... ", digits, b" more"];
    let len = shown.iter().map(|(_, at)| 8 + width + at.len()).sum::<usize>()
        + if more > 0 { tail.iter().map(|t| t.len()).sum() } else { 0 };
    let text = new_str(len, |b| {
        let mut k = 0;
        let mut put = |part: &[u8]| {
            b[k..k + part.len()].copy_from_slice(part);
            k += part.len();
        };
        for (name, at) in shown {
            put(b"\n  at ");
            put(name);
            for _ in name.len()..width + 2 {
                put(b" ");
            }
            put(at);
        }
        if more > 0 {
            for t in tail {
                put(t);
            }
        }
    });
    // SAFETY: guaranteed by the caller.
    put(out, text);
}

// ------------------------------------------------------ reference counting
//
// Every heap block (a class instance, a boxed value, a string's bytes)
// starts with a 16-byte header: the count, then the block's type
// information, or null when it holds nothing to release (chapter 10.4). Compiled code writes the
// header when it allocates. Blocks in constant data carry an immortal count
// and are never changed.

/// The count word: strong references in the low 32 bits, weak ones in the
/// next 27, whether the block's counts change atomically, then the cycle
/// collector's color (2 bits), whether the block is a candidate root of a
/// cycle, and whether it is immortal.
///
/// Blocks that fibers on other threads may hold (strings, shared classes,
/// lists of shareable elements) are marked atomic when allocated; the rest
/// belong to one fiber and change with plain arithmetic (chapter 11.5).
const STRONG: u64 = 0xFFFF_FFFF;
const WEAK_ONE: u64 = 1 << 32;
const WEAK: u64 = 0x07FF_FFFF << 32;
const ATOMIC: u64 = 1 << 59;
const COLOR_SHIFT: u32 = 60;
const COLOR: u64 = 3 << COLOR_SHIFT;
const BUFFERED: u64 = 1 << 62;
/// The count of a block that is never freed, such as a string literal.
const IMMORTAL: u64 = 1 << 63;

#[repr(C)]
struct Header {
    count: u64,
    info: *const TypeInfo,
}

/// Emitted by the compiler, one per type stored in heap blocks.
#[repr(C)]
struct TypeInfo {
    /// Releases what a block holds. The second argument is the work list
    /// of the destruction it is part of, or null: the blocks it releases
    /// for the last time join that list (`dovy_rt_release_into`).
    drop: Option<unsafe extern "C" fn(*mut Header, *mut cycles::Blocks, usize)>,
    /// Calls its second argument with each block the first references.
    trace: Option<unsafe extern "C" fn(*mut u8, unsafe extern "C" fn(*mut u8))>,
    /// Bit 0: blocks of this type can be part of a cycle.
    flags: usize,
    /// For a `Closeable` class: runs its `close()`, before `drop`.
    close: Option<unsafe extern "C" fn(*mut Header)>,
    /// For a class with a superclass: the superclass's information.
    parent: *const TypeInfo,
}

/// `x is C` on a class instance (chapter 2.16): whether its class is `C`
/// or a subclass of it, by walking up from its own type information.
///
/// # Safety
/// `obj` is null or a block; `target` is type information.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_is_a(obj: *mut u8, target: *const TypeInfo) -> u8 {
    if obj.is_null() {
        return 0;
    }
    // SAFETY: guaranteed by the caller; the chain ends with null.
    unsafe {
        let mut info = (*obj.cast::<Header>()).info;
        while !info.is_null() {
            if info == target {
                return 1;
            }
            info = (*info).parent;
        }
        // In a live session, another library has its own information for
        // the same class.
        let class = live::class_of(target);
        info = (*obj.cast::<Header>()).info;
        if class != target || live::class_of(info) != info {
            while !info.is_null() {
                if live::class_of(info) == class {
                    return 1;
                }
                info = (*info).parent;
            }
        }
    }
    0
}

// SAFETY: type information is never written after the program starts.
unsafe impl Sync for TypeInfo {}

/// The name of the type `info` describes, as the program writes it: that
/// of its drop function in the trace tables, without the word `drop`.
/// Empty when its blocks hold nothing to release.
///
/// # Safety
/// `info` must be type information.
pub(crate) unsafe fn type_name(info: *const TypeInfo) -> &'static [u8] {
    // SAFETY: guaranteed by the caller.
    let Some(drop) = (unsafe { (*info).drop }) else { return b"" };
    let name = trace::name_of(drop as usize);
    name.strip_prefix(b"drop ").unwrap_or(name)
}

const CYCLIC: usize = 1;

/// In a type's flags: what its instances hold are strings only, so
/// releasing their contents frees blocks and nothing more (10.4).
const SHALLOW: usize = 2;

/// In a type's flags, in a program built for a recorded run: the program
/// can see that a block of the type ended (`dovy_mir::TypeInfo::seen`), so
/// the order in which fibers give it up is recorded (33.4).
const SEEN: usize = 4;

/// Whether what fibers do to the count of a block with this count word and
/// this type is an ordered operation of a recorded run (33.4).
#[inline(always)]
fn in_order(c: u64, info: *const TypeInfo) -> bool {
    // SAFETY: a block's type information, or null.
    record::on() && c & ATOMIC != 0 && !info.is_null() && unsafe { (*info).flags & SEEN != 0 } && record::shared()
}

/// Give up one strong reference of a block whose count changes atomically;
/// whether it was the last. The last one turns into a weak one in the same
/// step, so the block stays while its contents are released, even if
/// another thread drops the last weak reference meanwhile.
#[inline(always)]
fn give_up(h: *mut Header, mut c: u64) -> bool {
    loop {
        let n = if c & STRONG == 1 { c - 1 + WEAK_ONE } else { c - 1 };
        match count_of(h).compare_exchange_weak(c, n, Ordering::Release, Ordering::Relaxed) {
            Ok(_) => break,
            Err(now) => c = now,
        }
    }
    if c & STRONG != 1 {
        return false;
    }
    core::sync::atomic::fence(Ordering::Acquire);
    true
}

/// Take a strong reference to a block whose count changes atomically,
/// unless its last one is gone.
fn take_up(h: *mut Header) -> bool {
    let mut c = load(h);
    while c & STRONG != 0 {
        match count_of(h).compare_exchange_weak(c, c + 1, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(now) => c = now,
        }
    }
    false
}

/// Blocks allocated and not freed, for `DOVY_CHECK_LEAKS`.
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// Whether `LIVE` is kept: only with `DOVY_CHECK_LEAKS` set, read once at
/// start-up, so that an ordinary run pays no shared atomic counter on
/// every allocation and free (chapter 27.9).
static COUNT_LIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Read `DOVY_CHECK_LEAKS` before the first allocation.
pub(crate) fn start_counting() {
    COUNT_LIVE.store(sys::env_set(b"DOVY_CHECK_LEAKS\0"), Ordering::Relaxed);
    leaks::start();
}

/// Live objects whose destruction does more than free memory: instances
/// of `Closeable` classes and tasks, which their owner waits for.
///
/// Counted apart for each carrier, those made and those gone: one number
/// for all, which every request of a server changes, went from core to core
/// each time, and took with it what lay beside it.
static EFFECTFUL: [Effects; EFFECTS] = [const { fiber::Apart((AtomicUsize::new(0), AtomicUsize::new(0))) }; EFFECTS];
const EFFECTS: usize = 64;
type Effects = fiber::Apart<(AtomicUsize, AtomicUsize)>;
/// The last of `EFFECTFUL` in use: a program of one carrier looks at one.
static EFFECTS_LAST: AtomicUsize = AtomicUsize::new(0);

fn effects() -> &'static (AtomicUsize, AtomicUsize) {
    let i = fiber::carrier_number() % EFFECTS;
    if i > EFFECTS_LAST.load(Ordering::Relaxed) {
        EFFECTS_LAST.fetch_max(i, Ordering::Relaxed);
    }
    &EFFECTFUL[i].0
}

/// `main` reached the end of its body: the process is about to end.
static EXITING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// An object that must be closed or waited for was made.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_effect_new() {
    effects().0.fetch_add(1, Ordering::Relaxed);
    cycles::close_waiting();
}

/// Whether any such object exists.
pub(crate) fn to_close() -> bool {
    // Those gone first: each of them is then among those made, whichever
    // carrier counted it, so that one still there is never missed.
    let used = || &EFFECTFUL[..=EFFECTS_LAST.load(Ordering::Relaxed)];
    let gone = used().iter().fold(0usize, |n, e| n.wrapping_add(e.0.1.load(Ordering::Acquire)));
    let made = used().iter().fold(0usize, |n, e| n.wrapping_add(e.0.0.load(Ordering::Relaxed)));
    made != gone
}

/// Such an object was destroyed.
pub(crate) fn effect_gone() {
    // `Release`: who sees it gone sees that it was made.
    effects().1.fetch_add(1, Ordering::Release);
}

/// The program's `main` reached the end of its body; only the release of
/// its variables is left. The compiler calls this only in a `main` that
/// the program itself never calls. The memory of what dies from here on
/// is left to the operating system, which takes it back at once when the
/// process ends (chapter 10.12). A run that counts its blocks for the
/// leak check frees them all.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_end() {
    if !COUNT_LIVE.load(Ordering::Relaxed) {
        EXITING.store(true, Ordering::Relaxed);
    }
}

/// Whether a block that died needs no destruction: the program is ending
/// and no live object has a `close()` to run or a task to wait for, so
/// destroying it would only free memory.
#[inline]
fn left_to_exit() -> bool {
    EXITING.load(Ordering::Relaxed) && !to_close()
}

/// Whether this run counts its blocks for the leak check.
pub(crate) fn counts_live() -> bool {
    COUNT_LIVE.load(Ordering::Relaxed)
}

/// The count word of a block, which other threads may change.
fn count_of(h: *mut Header) -> &'static AtomicU64 {
    // SAFETY: `h` is a live block; its count is 8-byte aligned.
    unsafe { AtomicU64::from_ptr(&raw mut (*h).count) }
}

/// Set while the program has one thread and no foreign code that could
/// start another: a count that other threads could reach is then changed
/// as a plain word (chapter 10.4). Cleared before the first thread starts
/// and never set again.
#[unsafe(export_name = "dovy_rt_solo")]
pub(crate) static SOLO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Whether a block with this count word needs atomic steps now.
#[inline(always)]
fn atomic(c: u64) -> bool {
    c & ATOMIC != 0 && !SOLO.load(Ordering::Relaxed)
}

/// `dovy_rt_main` for a program made only of Dovy code: until it starts a
/// thread itself, its counts need no atomic steps.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_closed(argc: c_int, argv: *const *const c_char, entry: extern "C" fn()) -> c_int {
    SOLO.store(true, Ordering::Relaxed);
    dovy_rt_main(argc, argv, entry)
}

/// [`dovy_rt_main_closed`] for a program built with
/// `[profile] monitor = false`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_main_closed_bare(argc: c_int, argv: *const *const c_char, entry: extern "C" fn()) -> c_int {
    SOLO.store(true, Ordering::Relaxed);
    dovy_rt_main_bare(argc, argv, entry)
}

/// The count word, read once.
fn load(h: *mut Header) -> u64 {
    count_of(h).load(Ordering::Relaxed)
}

/// With `DOVY_CHECK_LEAKS` set, a program that ends with blocks still
/// allocated fails: the conformance suite runs this way.
fn check_leaks() {
    if counts_live() {
        freed::check_all();
    }
    let live = LIVE.load(Ordering::Acquire);
    if live != 0 && sys::env_set(b"DOVY_CHECK_LEAKS\0") {
        let mut buf = [0u8; 64];
        let mut f = Filler(&mut buf, 0);
        let _ = core::fmt::Write::write_fmt(&mut f, format_args!("leak check: {live} block(s) not freed\n"));
        let n = f.1;
        sys::write_stderr(&buf[..n]);
        if leaks::listing() {
            leaks::report();
        }
        sys::exit(FAILURE_STATUS);
    }
}

/// Count the references of `block` atomically from now on: it is about
/// to be shared with fibers on other threads, such as the failure of a
/// `lazy let` (chapter 3.1).
///
/// # Safety
/// `block` must point to a block header that only this thread uses yet.
pub(crate) unsafe fn make_atomic(block: *mut u8) {
    let h = block.cast::<Header>();
    // SAFETY: guaranteed by the caller.
    if !h.is_null() && load(h) & IMMORTAL == 0 {
        count_of(h).fetch_or(ATOMIC, Ordering::Relaxed);
    }
}

/// Count one more reference to a block.
///
/// # Safety
/// `block` must be null or point to a block header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_retain(block: *mut u8) {
    let h = block.cast::<Header>();
    if h.is_null() {
        return;
    }
    let c = load(h);
    if c & IMMORTAL != 0 {
        return;
    }
    if atomic(c) {
        if count_of(h).fetch_add(1, Ordering::Relaxed) & STRONG == 0 {
            retained_dying(h);
        }
        if leaks::listing() {
            leaks::retained(block);
        }
        return;
    }
    if c & STRONG == 0 {
        retained_dying(h);
    }
    // SAFETY: guaranteed by the caller; only this thread uses the block.
    // In use again: no longer a candidate for a garbage cycle.
    unsafe { (*h).count = (c & !COLOR) + 1 };
}

/// A dying object was retained: its `close()` or the release of its
/// fields stored a reference to it, which would outlive it (chapter
/// 10.12). Nothing can bring a dying object back.
#[cold]
fn retained_dying(h: *mut Header) -> ! {
    // SAFETY: the header that was read to find that the object dies.
    if unsafe { freed::is_kept(h) } {
        freed::used();
    }
    sys::write_stderr(b"failure: an object being destroyed was stored: its `close()` kept a reference to `self`\n");
    sys::exit(FAILURE_STATUS)
}

/// Destroy a block whose last strong reference went: close it if it is
/// `Closeable`, release its contents, then give up the weak reference
/// that kept its memory meanwhile. A cascade of blocks reaching zero is
/// a work list of the current fiber, not a recursion, so it never
/// overflows the stack; each object's fields are destroyed in reverse
/// order of declaration, depth first (chapter 10.12). What dies in the
/// body of a `close()` is destroyed there, by a list of its own.
///
/// # Safety
/// `block` must be a block whose strong count just reached zero.
unsafe fn destroy(block: *mut u8) {
    if left_to_exit() {
        return;
    }
    let Some((list, busy, closing)) = fiber::dying() else {
        // SAFETY: guaranteed by the caller.
        unsafe { destroy_one(block, None) };
        return;
    };
    // SAFETY: the current fiber's own list and flag, used by it alone.
    unsafe {
        if *busy {
            (*list).push(block);
            return;
        }
        let from = (*list).len;
        *busy = true;
        destroy_one(block, Some((list, busy, closing)));
        // What is before `from` waits for the end of the `close()` this
        // destruction is part of.
        while (*list).len > from
            && let Some(b) = (*list).pop()
        {
            destroy_one(b, Some((list, busy, closing)));
        }
        *busy = false;
    }
}

/// How many drop functions the runtime calls one inside the other: each may
/// have 48 levels of compiled ones inside, and a chain of objects of any
/// length must not overflow the stack.
const DROPS_INSIDE: usize = 4;

/// Destroy a block whose only reference of any kind is given up and that has
/// no `close()`: nothing can reach it any more, so its contents are released
/// and its memory freed with no change to its count in between, as compiled
/// code does for a field whose class it knows.
///
/// # Safety
/// `block` is live, its count word was `c`, the caller's is its only
/// reference, its type has a drop function or nothing to release and no
/// `close()`; `list` as for `dovy_rt_release_into`.
#[inline(always)]
unsafe fn destroy_alone(block: *mut u8, c: u64, list: *mut cycles::Blocks) {
    if EXITING.load(Ordering::Relaxed) && left_to_exit() {
        return;
    }
    if c & ATOMIC != 0 {
        // What the threads that gave up the other references wrote.
        core::sync::atomic::fence(Ordering::Acquire);
    }
    let h = block.cast::<Header>();
    // SAFETY: guaranteed by the caller; the current fiber's own list and
    // flag, used by it alone.
    unsafe {
        let info = (*h).info;
        let Some(drop) = (*info).drop else {
            return free_alone(block);
        };
        if (*info).flags & SHALLOW != 0 {
            // Its contents hold nothing that holds anything in turn: no
            // work list is needed to keep the depth down.
            drop(h, core::ptr::null_mut(), 0);
            return free_alone(block);
        }
        if !list.is_null() {
            // Part of the destruction under way. What it leaves on the list
            // comes before what the caller releases next, as if it had
            // waited there itself: the order stays.
            if (*list).inside < DROPS_INSIDE {
                (*list).inside += 1;
                drop(h, list, 0);
                (*list).inside -= 1;
                free_alone(block);
            } else {
                (*h).count = c - 1 + WEAK_ONE;
                (*list).push(block);
            }
            return;
        }
        let Some((work, busy, closing)) = fiber::dying().filter(|d| !*d.1) else {
            // Inside a destruction that does not know of this release, or on
            // a thread with no fibers: as a dying block that a weak
            // reference keeps.
            (*h).count = c - 1 + WEAK_ONE;
            return destroy(block);
        };
        let from = (*work).len;
        *busy = true;
        drop(h, work, 0);
        free_alone(block);
        if (*work).len > from {
            (*work).reverse_from(from);
            while (*work).len > from
                && let Some(b) = (*work).pop()
            {
                destroy_one(b, Some((work, busy, closing)));
            }
        }
        *busy = false;
    }
}

/// How many `close()` calls of dying objects run one inside the other: what
/// dies in the body of the last waits until it returned, so that a chain
/// whose every `close()` lets go of the next object does not overflow the
/// stack. The page's runtime and the interpreter have the same number.
const CLOSES_INSIDE: u32 = 64;

/// Destroy one block. Both functions it calls may park the fiber, which
/// may resume on another carrier: a `close` on a lock or on I/O, and the
/// `drop` of a task, which waits for the task's fiber. So nothing of the
/// carrier (its pool above all) is kept over them: the block is freed into
/// the pool of the carrier the fiber is on at the end. Freed into the one
/// it began on, it would change that carrier's free list while the carrier
/// does, and a block would be handed out twice.
///
/// # Safety
/// `block` must be a dying block.
unsafe fn destroy_one(block: *mut u8, work: Option<(*mut cycles::Blocks, *mut bool, *mut u32)>) {
    let h = block.cast::<Header>();
    // SAFETY: the block is dying and kept by a weak reference.
    unsafe {
        let info = (*h).info;
        if !info.is_null() {
            if let Some(close) = (*info).close {
                fiber::shield(1);
                match work {
                    // Its body runs as any other code: an object that ends
                    // there is destroyed there.
                    Some((_, busy, closing)) if *closing < CLOSES_INSIDE => {
                        *busy = false;
                        *closing += 1;
                        close(h);
                        *closing -= 1;
                        *busy = true;
                    }
                    _ => close(h),
                }
                fiber::shield(-1);
                effect_gone();
            }
            let list = work.map(|w| w.0);
            if let Some(drop) = (*info).drop {
                let from = list.map_or(0, |l| (*l).len);
                drop(h, list.unwrap_or(core::ptr::null_mut()), 0);
                // The fields were released last to first, and the list
                // pops its last entry first: restore declaration order
                // reversed.
                if let Some(l) = list {
                    (*l).reverse_from(from);
                }
            }
        }
        weak_release(block);
    }
}

/// Count one reference less; free the block with the last one.
///
/// # Safety
/// `block` must be null or point to a block header with a reference that
/// the caller gives up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_release(block: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { release_soon(block, core::ptr::null_mut()) }
}

/// The two common ends of a release, without a stack frame: the only
/// reference to a block with nothing inside, such as a string or a list of
/// numbers, and one of several. `release_rest` does all others.
///
/// # Safety
/// As for `dovy_rt_release_into`.
#[inline(always)]
unsafe fn release_soon(block: *mut u8, list: *mut cycles::Blocks) {
    let h = block.cast::<Header>();
    if h.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller; as in `release`.
    unsafe {
        if load(h) & (STRONG | WEAK | IMMORTAL) == 1 && (*h).info.is_null() {
            return free_alone(block);
        }
        if !gave_one_up(h) {
            release_rest(block, list);
        }
    }
}

/// Give up a reference where that is only one less in the count: the block
/// stays and nobody has to know. Whether it was so. The common case, and
/// small enough to need no stack frame.
///
/// # Safety
/// `h` must point to a block's header with a reference to give up.
#[inline(always)]
unsafe fn gave_one_up(h: *mut Header) -> bool {
    let c = load(h);
    if c & IMMORTAL != 0 {
        return true;
    }
    if c & STRONG == 1 || atomic(c) {
        return false;
    }
    // A block that can be in a cycle has to wait for the collector, which
    // it often does already.
    let waits = c & BUFFERED != 0 && c & COLOR != cycles::GARBAGE;
    // SAFETY: guaranteed by the caller; only this thread uses the block.
    unsafe {
        if (*h).info.is_null() {
            (*h).count = c - 1;
        } else if waits {
            (*h).count = (c - 1) | cycles::CANDIDATE;
        } else if (*(*h).info).flags & CYCLIC == 0 {
            // It is in no cycle: nobody has to look at it.
            (*h).count = c - 1;
        } else {
            return false;
        }
    }
    true
}

/// The rest of `release_soon`, apart so that the part above saves no
/// register.
///
/// # Safety
/// As for `dovy_rt_release_into`.
#[inline(never)]
unsafe extern "C" fn release_rest(block: *mut u8, list: *mut cycles::Blocks) {
    // SAFETY: guaranteed by the caller.
    unsafe { release(block, list) }
}

/// `dovy_rt_release` from a type's drop function: `list` is the work list
/// of the destruction under way on this fiber, or null. A block whose last
/// reference goes joins it directly, without looking up the current
/// fiber's list again.
///
/// # Safety
/// As for `dovy_rt_release`; `list` is null or the list a running
/// `destroy` on this thread works through.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_release_into(block: *mut u8, list: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { release_soon(block, list.cast()) }
}

/// `dovy_rt_release_into` for a field whose class is known exactly, from
/// the backends that do not destroy it in place: `depth` and `drop` are
/// what the release backend uses to do so.
///
/// # Safety
/// As for `dovy_rt_release_into`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_release_exact(
    block: *mut u8,
    list: *mut u8,
    _depth: usize,
    _drop: *const u8,
    _class: usize,
) {
    // SAFETY: guaranteed by the caller.
    unsafe { release(block, list.cast()) }
}

/// Give back the memory of `block`, whose fields its drop function has read
/// and will release, where another drop function called that one and leaves
/// it to it: where `depth` is not 0 (`RuntimeFn::FreeEarly`).
///
/// # Safety
/// As for `dovy_rt_free_class`, where `depth` is not 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_free_early(block: *mut u8, depth: i64, class: usize) {
    if depth != 0 {
        // SAFETY: guaranteed by the caller.
        unsafe { dovy_rt_free_class(block, class) }
    }
}

/// Free a block in a run that checks for leaks: another one, freed
/// earlier, is given back in its place ([`freed`]).
///
/// # Safety
/// As for `dovy_rt_free_dead`.
#[cold]
unsafe fn free_later(block: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let out = freed::keep(block);
        if !out.is_null() {
            pool::dealloc(out);
        }
    }
}

/// Free a block whose only reference, a plain strong one, was given up
/// and whose contents were released: what a drop function of the release
/// backend does for a field's instance it destroyed in place.
///
/// # Safety
/// `block` is a heap block nothing refers to, strongly or weakly.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_free_dead(block: *mut u8) {
    if record::on() {
        // The number it had in a recorded run goes with its memory.
        record::forget(block);
    }
    if COUNT_LIVE.load(Ordering::Relaxed) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
        if leaks::listing() {
            leaks::remove(block);
        }
        // SAFETY: guaranteed by the caller.
        return unsafe { free_later(block) };
    }
    // SAFETY: guaranteed by the caller.
    unsafe { pool::dealloc(block) };
}

/// `dovy_rt_free_dead` for a block whose size class the compiler knows
/// (`dovy_mir::size_class`): it goes straight back to this thread's pool.
///
/// # Safety
/// As for `dovy_rt_free_dead`; `class` is the size class of `block`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_free_class(block: *mut u8, class: usize) {
    if record::on() {
        // The number it had in a recorded run goes with its memory.
        record::forget(block);
    }
    if COUNT_LIVE.load(Ordering::Relaxed) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
        if leaks::listing() {
            leaks::remove(block);
        }
        // SAFETY: guaranteed by the caller.
        return unsafe { free_later(block) };
    }
    // SAFETY: guaranteed by the caller; a block of a size class came from
    // the pool.
    unsafe { pool::dealloc_class(block, class) };
}

/// # Safety
/// As for `dovy_rt_release_into`.
#[inline(always)]
unsafe fn release(block: *mut u8, list: *mut cycles::Blocks) {
    let h = block.cast::<Header>();
    if h.is_null() {
        return;
    }
    let c = load(h);
    if c & IMMORTAL != 0 {
        return;
    }
    // SAFETY: the block is live until this reference is given up.
    let info = unsafe { (*h).info };
    if c & (STRONG | WEAK) == 1 && info.is_null() {
        // The only reference of any kind, to a block with nothing to
        // close or release inside, such as a string: no other thread can
        // reach it, so it is freed with no change to its count.
        // SAFETY: no reference to the block is left.
        return unsafe { free_alone(block) };
    }
    // SAFETY: a block's type information, not null where it is read.
    if c & (STRONG | WEAK) == 1 && unsafe { (*info).close.is_none() } && !record::on() {
        // SAFETY: no other reference of any kind is left.
        return unsafe { destroy_alone(block, c, list) };
    }
    let last = if in_order(c, info) {
        record::step(record::GIVE_UP, block, || give_up(h, load(h)))
    } else if atomic(c) && c & (STRONG | WEAK) != 1 {
        give_up(h, c)
    } else {
        if c & ATOMIC != 0 {
            // The only reference of any kind, so no other thread reaches the
            // block; what those that gave up the others wrote is seen here.
            core::sync::atomic::fence(Ordering::Acquire);
        }
        // SAFETY: guaranteed by the caller; only this thread uses the block.
        unsafe {
            (*h).count = c - 1;
            if c & STRONG == 1 {
                (*h).count += WEAK_ONE;
                true
            } else {
                false
            }
        }
    };
    // SAFETY: the block is live; with `last`, it is kept by the weak
    // reference just added.
    unsafe {
        if last && (*h).info.is_null() {
            // A block with nothing to close or release inside, such as a
            // string: it needs no place in a destruction's work list.
            if !left_to_exit() {
                weak_release(block);
            }
        } else if last && !list.is_null() {
            (*list).push(block);
        } else if last && (*(*h).info).flags & SHALLOW != 0 {
            // Its contents hold nothing that holds anything in turn: they
            // are released here, with no work list to keep the depth down.
            if !left_to_exit() {
                if let Some(drop) = (*(*h).info).drop {
                    drop(h, core::ptr::null_mut(), 0);
                }
                weak_release(block);
            }
        } else if last {
            destroy(block);
        } else if c & ATOMIC == 0 && !(*h).info.is_null() && (*(*h).info).flags & CYCLIC != 0 {
            // The rest may be references from within a cycle.
            cycles::candidate(block);
        }
    }
}

/// A weak reference to a block more: its memory stays, but not its
/// contents.
///
/// # Safety
/// `block` must be null or point to a block header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_weak_retain(block: *mut u8) {
    let h = block.cast::<Header>();
    if h.is_null() {
        return;
    }
    let c = load(h);
    if c & IMMORTAL != 0 {
        return;
    }
    if atomic(c) {
        count_of(h).fetch_add(WEAK_ONE, Ordering::Relaxed);
    } else {
        // SAFETY: only this thread uses the block.
        unsafe { (*h).count = c + WEAK_ONE };
    }
}

/// A weak reference to a block less: the block is freed when no
/// reference of either kind is left.
///
/// # Safety
/// `block` must be null or point to a block header with a weak reference
/// that the caller gives up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_weak_release(block: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { weak_release(block) }
}

/// # Safety
/// As for `dovy_rt_weak_release`.
#[inline(always)]
unsafe fn weak_release(block: *mut u8) {
    let h = block.cast::<Header>();
    if h.is_null() {
        return;
    }
    let c = load(h);
    if c & IMMORTAL != 0 {
        return;
    }
    let gone = if c & (STRONG | WEAK) == WEAK_ONE {
        // The last reference of any kind: no other thread reaches the block,
        // so it needs no change of its count.
        core::sync::atomic::fence(Ordering::Acquire);
        true
    } else if atomic(c) {
        let old = count_of(h).fetch_sub(WEAK_ONE, Ordering::Release);
        let gone = old & (STRONG | WEAK) == WEAK_ONE;
        if gone {
            core::sync::atomic::fence(Ordering::Acquire);
        }
        gone
    } else {
        // SAFETY: only this thread uses the block.
        unsafe { (*h).count = c - WEAK_ONE };
        (c - WEAK_ONE) & (STRONG | WEAK) == 0
    };
    // SAFETY: no reference to the block is left.
    if gone && (record::on() || !unsafe { pool::dealloc_at_hand(block) }) {
        // SAFETY: as above.
        unsafe { dovy_rt_free_dead(block) };
    }
}

/// Read a weak reference: the block with a strong reference more, or null
/// when its contents are gone.
///
/// # Safety
/// `block` must be null or point to a block header with a weak reference.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_weak_load(block: *mut u8) -> *mut u8 {
    let h = block.cast::<Header>();
    if h.is_null() {
        return core::ptr::null_mut();
    }
    let c = load(h);
    if c & ATOMIC != 0 {
        let taken = if record::on() && record::shared() {
            // SAFETY: the block is kept by the weak reference.
            if unsafe { (*h).info.is_null() } {
                // An object that holds nothing: its last release is not
                // recorded, so what a replay reads is what the recording
                // says. Its contents stay as long as its memory, which the
                // weak reference keeps: one that ended too early in the
                // replay is taken up again.
                record::outcome(
                    record::WEAK_READ,
                    block,
                    || take_up(h),
                    || {
                        count_of(h).fetch_add(1, Ordering::Acquire);
                    },
                )
            } else {
                record::step(record::WEAK_READ, block, || take_up(h))
            }
        } else {
            take_up(h)
        };
        return if taken { block } else { core::ptr::null_mut() };
    }
    if c & STRONG == 0 {
        return core::ptr::null_mut();
    }
    // SAFETY: guaranteed by the caller.
    unsafe { dovy_rt_retain(block) };
    block
}

/// Look at the target of a weak reference: the block, or null when its
/// contents are gone, with no reference more. The compiler calls it where
/// no other fiber can reach the object and nothing runs before its field
/// is read, so it cannot end meanwhile.
///
/// # Safety
/// As [`dovy_rt_weak_load`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_weak_peek(block: *mut u8) -> *mut u8 {
    if block.is_null() || load(block.cast()) & STRONG == 0 { core::ptr::null_mut() } else { block }
}

/// The address that names an object, which the program shows or uses as a
/// key: an input of a recorded run (33.4). Called only by a program built
/// for one; any other uses the address itself.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_identity(block: *mut u8) -> i64 {
    if record::on() && !block.is_null() { record::identity(block) } else { block as i64 }
}

/// The header of a string's bytes, or null for an empty string.
fn str_block(bytes: *const u8) -> *mut u8 {
    // An inline string (its low bit set) has no block either.
    if bytes.is_null() || bytes as usize & 1 != 0 { core::ptr::null_mut() } else { bytes.wrapping_sub(16).cast_mut() }
}

/// # Safety
/// `bytes` must be null or the bytes of a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_retain_str(bytes: *const u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { dovy_rt_retain(str_block(bytes)) }
}

/// # Safety
/// `bytes` must be null or the bytes of a string whose reference the caller
/// gives up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_release_str(bytes: *const u8) {
    let block = str_block(bytes);
    if block.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller.
    unsafe {
        let h = block.cast::<Header>();
        let c = load(h);
        if c & (IMMORTAL | STRONG | WEAK) == 1 {
            // The only reference: no other thread can reach the block.
            free_alone(block);
        } else if c & IMMORTAL == 0 && (!atomic(c) || give_up(h, c)) {
            // Not a count of a string, or the last of several.
            if atomic(c) { let_go(block) } else { release_rest(block, core::ptr::null_mut()) }
        }
    }
}

/// Free a block with nothing inside whose last strong reference turned into
/// a weak one ([`give_up`]).
///
/// # Safety
/// As for [`weak_release`].
#[inline(never)]
unsafe fn let_go(block: *mut u8) {
    if !left_to_exit() {
        // SAFETY: guaranteed by the caller.
        unsafe { weak_release(block) }
    }
}

/// Free a block with nothing inside, with no change to its count.
///
/// # Safety
/// `block` is live, has nothing to close or release inside, and the
/// caller's is its only reference of any kind.
#[inline(never)]
unsafe fn free_alone(block: *mut u8) {
    // SAFETY: no reference to the block is left.
    unsafe {
        if EXITING.load(Ordering::Relaxed) || record::on() || !pool::dealloc_at_hand(block) {
            free_alone_seen(block);
        }
    }
}

/// `free_alone` for a large block, on a thread without a pool, and in a
/// program that ends, is recorded or counts its blocks.
///
/// # Safety
/// As for `free_alone`.
#[inline(never)]
unsafe fn free_alone_seen(block: *mut u8) {
    if left_to_exit() {
        return;
    }
    if record::on() {
        record::forget(block);
    }
    if COUNT_LIVE.load(Ordering::Relaxed) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
        if leaks::listing() {
            leaks::remove(block);
        }
        // SAFETY: no reference to the block is left.
        return unsafe { free_later(block) };
    }
    // SAFETY: no reference to the block is left.
    unsafe { pool::dealloc(block) };
}

/// A trait value: the data's address and the method table, whose second
/// word is how far the data is from its block's start.
///
/// # Safety
/// `table` must be null or a method table, and `data` its data.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_retain_dyn(data: *mut u8, table: *const usize) {
    if !table.is_null() {
        // SAFETY: guaranteed by the caller.
        unsafe { dovy_rt_retain(data.wrapping_sub(*table.add(1))) }
    }
}

/// # Safety
/// As [`dovy_rt_retain_dyn`], with a reference the caller gives up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_release_dyn(data: *mut u8, table: *const usize) {
    if !table.is_null() {
        // SAFETY: guaranteed by the caller.
        unsafe { dovy_rt_release(data.wrapping_sub(*table.add(1))) }
    }
}

// ------------------------------------------------------------------ lists
//
// A list is the address of a block, or null when it has never held an
// element: the header, the length, the capacity, then the elements, each
// `size` bytes (chapter 28.3). Copies of a list share the block; a change
// first makes the block unique.

#[repr(C)]
struct ListHead {
    header: Header,
    len: usize,
    cap: usize,
}

pub(crate) const LIST_HEAD: usize = core::mem::size_of::<ListHead>();

/// Retains the elements of a list block.
type ElemFn = Option<unsafe extern "C" fn(*mut u8)>;

/// Make the list at `slot` the only user of its block, with room for
/// `extra` more elements. `retain` retains a block's elements (null when
/// they hold no references); `info` goes in the header of a new block.
/// The top bit of `size` says that the elements are shareable, so that a
/// new block's counts change atomically.
///
/// # Safety
/// `slot` must hold a list of elements of `size` bytes, and the functions
/// must suit them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_list_reserve(
    slot: *mut *mut u8,
    size: usize,
    extra: usize,
    retain: ElemFn,
    info: *const TypeInfo,
) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let old = (*slot).cast::<ListHead>();
        // The empty list a constant holds needs no release.
        let fresh = old.is_null() || (extra > 0 && (*old).len == 0 && load(old.cast()) & IMMORTAL != 0);
        if !fresh {
            reserve_more(slot, size, extra, retain, info);
        } else if extra > 0 {
            let info = if old.is_null() || (*old).header.info.is_null() { info } else { (*old).header.info };
            let atomic = if size >> (usize::BITS - 1) != 0 { ATOMIC } else { 0 };
            *slot = new_list(size & (usize::MAX >> 1), extra.max(4), info, atomic);
        }
    }
}

/// How many elements of `size` bytes the block holds that a list with room
/// for `cap` of them gets: what its size class has beyond that, the list
/// uses rather than wastes, and is next moved that much later.
fn whole_block(cap: usize, size: usize) -> usize {
    let bytes = LIST_HEAD + cap * size;
    let room = pool::block_size(bytes);
    if size > 0 && room >= bytes + size { (room - LIST_HEAD) / size } else { cap }
}

/// `dovy_rt_list_reserve` for a list that has a block.
///
/// # Safety
/// As for `dovy_rt_list_reserve`; `*slot` is not null.
#[inline(never)]
unsafe extern "C" fn reserve_more(
    slot: *mut *mut u8,
    size: usize,
    extra: usize,
    retain: ElemFn,
    info: *const TypeInfo,
) {
    let atomic = if size >> (usize::BITS - 1) != 0 { ATOMIC } else { 0 };
    let size = size & (usize::MAX >> 1);
    // SAFETY: guaranteed by the caller.
    unsafe {
        let old = *slot;
        let head = old.cast::<ListHead>();
        let (len, cap) = ((*head).len, (*head).cap);
        let need = len + extra;
        let alone = || load(head.cast()) & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1;
        let unique = if in_order(load(head.cast()), (*head).header.info) {
            // Whether the list is changed in place or copied decides when
            // what it holds is let go of.
            record::step(record::ALONE, old, alone)
        } else {
            alone()
        };
        if unique && need <= cap {
            return;
        }
        let cap = if need > cap { whole_block(need.max(cap + cap / 2).max(4), size) } else { cap };
        if unique {
            let bytes = LIST_HEAD + cap * size;
            let new = if counts_live() { freed::grow(old, bytes) } else { pool::realloc(old, bytes) };
            if new.is_null() {
                out_of_memory();
            }
            if leaks::listing() {
                leaks::moved(old, new);
            }
            if record::on() {
                record::moved(old, new);
            }
            (*new.cast::<ListHead>()).cap = cap;
            *slot = new;
            return;
        }
        let new = new_list(size, cap, if (*head).header.info.is_null() { info } else { (*head).header.info }, atomic);
        core::ptr::copy_nonoverlapping(old.add(LIST_HEAD), new.add(LIST_HEAD), len * size);
        (*new.cast::<ListHead>()).len = len;
        if let Some(r) = retain {
            r(new);
        }
        dovy_rt_release(old);
        *slot = new;
    }
}

/// The bytes `from..until` of the string `s` added to the `List<u8>` whose
/// block is `block`, or null: the block that holds them, which takes its
/// place. This is `StringBuilder.append`.
///
/// # Safety
/// `block` must be null or a list block of bytes, whose reference the
/// caller gives up for the one it gets, `s` a valid string, and
/// `from..until` a part of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_append_text_to(block: *mut u8, s: *const Str, from: usize, until: usize) -> *mut u8 {
    let n = until.wrapping_sub(from);
    // SAFETY: guaranteed by the caller: a block has its length and its room
    // in its head, and the bytes written are within that room.
    unsafe {
        if !block.is_null() && load(block.cast()) & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1 {
            let head = block.cast::<ListHead>();
            let len = (*head).len;
            let room = (*head).cap - len;
            if n <= room {
                let to = block.add(LIST_HEAD + len);
                (*head).len = len + n;
                #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
                if (*s).inline() && room >= 8 {
                    // All its bytes from `from` at once: those after
                    // `until` go where nothing is yet.
                    to.cast::<u64>().write_unaligned((*s).word() >> 8 >> (8 * from));
                    return block;
                }
                copy_short(to, (*s).data().add(from), n);
                return block;
            }
        }
        append_growing(block, s, from, until)
    }
}

/// # Safety
/// As for `dovy_rt_append_text_to`.
#[cold]
#[inline(never)]
unsafe fn append_growing(mut block: *mut u8, s: *const Str, from: usize, until: usize) -> *mut u8 {
    if from > until {
        no_room();
    }
    // SAFETY: guaranteed by the caller; the block returned has the room.
    unsafe {
        let n = until - from;
        dovy_rt_list_reserve(&raw mut block, 1 << (usize::BITS - 1) | 1, n, None, core::ptr::null());
        if !block.is_null() {
            let head = block.cast::<ListHead>();
            copy_short(block.add(LIST_HEAD + (*head).len), (*s).data().add(from), n);
            (*head).len += n;
        }
    }
    block
}

/// `dovy_rt_append_text_to` on the list whose variable is at `slot`.
///
/// # Safety
/// `slot` must hold a list of bytes; as for `dovy_rt_append_text_to`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_append_text(slot: *mut *mut u8, s: *const Str, from: usize, until: usize) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        *slot = if record::on() {
            append_growing(*slot, s, from, until)
        } else {
            dovy_rt_append_text_to(*slot, s, from, until)
        }
    }
}

/// The text of the bytes of the `List<u8>` whose variable is at `slot`,
/// which holds none afterwards: `StringBuilder.build()` of a large text. The
/// string takes the list's block, its bytes moved up by what a list's head
/// is longer than a string's, when nothing else holds it and the text is
/// most of what it has room for: memory never written costs none.
///
/// # Safety
/// `slot` must hold a list of bytes, which are UTF-8, and `out` be a
/// writable string slot apart from it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_take_text(out: *mut Str, slot: *mut *mut u8) {
    const STRING_HEAD: usize = core::mem::size_of::<Header>();
    // SAFETY: guaranteed by the caller: a block has its length and its room
    // in its head, and a string of more than a word has the same header.
    unsafe {
        let block = *slot;
        if block.is_null() {
            return put(out, Str { ptr: core::ptr::null(), len: 0 });
        }
        let head = block.cast::<ListHead>();
        let (len, cap) = ((*head).len, (*head).cap);
        let alone = load(block.cast()) & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1;
        if alone && !record::on() && len > INLINE && cap / 2 <= len {
            core::ptr::copy(block.add(LIST_HEAD), block.add(STRING_HEAD), len);
            block.cast::<Header>().write(Header { count: 1 | ATOMIC, info: core::ptr::null() });
            *slot = core::ptr::null_mut();
            return put(out, Str { ptr: block.add(STRING_HEAD), len });
        }
        put(out, Str::piece(core::slice::from_raw_parts(block.add(LIST_HEAD), len), 0, len));
        *slot = core::ptr::null_mut();
        dovy_rt_release(block);
    }
}

/// The most bytes of an integer's text: 19 digits and a sign.
const LONGEST_INT: usize = 20;

/// Below it, a number is of eight digits at most ([`first_digits`]).
const FEW_DIGITS: u64 = 100_000_000;

/// The digits of `v` added to the `List<u8>` whose variable is at `slot`:
/// `StringBuilder.append("$n")`. They are written where they go when the
/// list has room for any number; otherwise it grows by what these take.
///
/// # Safety
/// `slot` must hold a list of bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_append_int(slot: *mut *mut u8, v: i64) {
    // SAFETY: guaranteed by the caller: a block has its length and its room
    // in its head, and the bytes written are within that room.
    unsafe {
        let block = *slot;
        if !block.is_null() && !record::on() && load(block.cast()) & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1 {
            let head = block.cast::<ListHead>();
            let len = (*head).len;
            let size = v.unsigned_abs();
            if (*head).cap - len >= LONGEST_INT && size < FEW_DIGITS {
                let sign = usize::from(v < 0);
                let to = block.add(LIST_HEAD + len);
                to.write(b'-');
                let (text, n) = first_digits(size);
                to.add(sign).cast::<u64>().write_unaligned(text.to_le());
                (*head).len = len + sign + n;
                return;
            }
        }
        append_long_int(slot, v)
    }
}

/// `dovy_rt_append_int` for a number of many digits, and for a list that has
/// to grow or that something else holds.
///
/// # Safety
/// As for `dovy_rt_append_int`.
#[inline(never)]
unsafe fn append_long_int(slot: *mut *mut u8, v: i64) {
    // SAFETY: guaranteed by the caller; the list has the room it asked for.
    unsafe {
        let mut digits = [0u8; LONGEST_INT];
        let n = int_at(digits.as_mut_ptr(), v);
        dovy_rt_list_reserve(slot, 1 << (usize::BITS - 1) | 1, n, None, core::ptr::null());
        let head = (*slot).cast::<ListHead>();
        copy_short((*slot).add(LIST_HEAD + (*head).len), digits.as_ptr(), n);
        (*head).len += n;
    }
}

/// The text of `v` at `to`, and how many bytes it is.
///
/// # Safety
/// `to` must point to [`LONGEST_INT`] writable bytes: those after the text
/// may be written too.
#[inline(always)]
unsafe fn int_at(to: *mut u8, v: i64) -> usize {
    let (size, sign) = (v.unsigned_abs(), usize::from(v < 0));
    // SAFETY: guaranteed by the caller: a sign and eight bytes, or a sign
    // and 19 digits at most.
    unsafe {
        to.write(b'-');
        let to = to.add(sign);
        if size < FEW_DIGITS {
            let (text, n) = first_digits(size);
            to.cast::<u64>().write_unaligned(text.to_le());
            return sign + n;
        }
        let n = digits(size);
        write_digits(to, size, n);
        sign + n
    }
}

fn new_list(size: usize, cap: usize, info: *const TypeInfo, atomic: u64) -> *mut u8 {
    let block = dovy_rt_alloc(LIST_HEAD + cap * size, 8);
    // SAFETY: `block` is a fresh allocation large enough for the head.
    unsafe { block.cast::<ListHead>().write(ListHead { header: Header { count: 1 | atomic, info }, len: 0, cap }) };
    block
}

fn out_of_memory() -> ! {
    sys::write_stderr(b"error: out of memory\n");
    sys::exit(FAILURE_STATUS)
}

/// A list was asked to take more than its block has room for, by library
/// code that counted wrong. Its neighbours would be overwritten: the
/// program ends instead.
#[cold]
fn no_room() -> ! {
    sys::write_stderr(b"error: a list written past its room\n");
    sys::exit(FAILURE_STATUS)
}

/// `Ptr.prefetch`: fetch the cache line at `p` ahead of its reads, where
/// the processor has an instruction for it. A hint: it never faults.
/// Optimized code emits the instruction inline instead of calling this.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_prefetch(p: *const u8) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: a prefetch never faults, whatever the address.
    unsafe {
        core::arch::x86_64::_mm_prefetch::<{ core::arch::x86_64::_MM_HINT_T0 }>(p.cast());
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}

// ---------------------------------------------------------------- hashing

/// Combine a hash with the hash of one more part: the halves of the
/// 128-bit product of the two, combined, so that every bit of each moves
/// every bit of the result.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_mix(h: u64, x: u64) -> u64 {
    fold_mul(h ^ x, 0x9E37_79B9_7F4A_7C15)
}

/// The process's hash keys (chapter 28.3): `[0]` starts every hash, `[1]`
/// and `[2]` are mixed in at its end, and `[3]` keys string hashes. Random
/// per process, so that keys that collide cannot be worked out ahead of a
/// run (hash flooding); `DOVY_HASH_SEED=n` fixes them, to replay a run.
/// Compiled code reads them inline; they change only in `hash_init`,
/// before any Dovy code runs.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static dovy_rt_hash_keys: [AtomicU64; 4] = [
    AtomicU64::new(0x2545_f491_4f6c_dd1d),
    AtomicU64::new(0xa076_1d64_678d_fbd7),
    AtomicU64::new(0xe703_7ed1_a0b4_28db),
    AtomicU64::new(0x8ebc_6af0_9c88_c6e3),
];

/// Whether the processor and the system have AVX2, FMA and BMI (1) or not
/// (0): a loop compiled twice (chapter 27.4) reads it to choose its code.
/// It is set before any Dovy code runs.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static dovy_rt_wide: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[cfg(target_arch = "x86_64")]
fn wide_vectors() -> bool {
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    // SAFETY: `cpuid` exists on every x86-64 CPU, `xgetbv` where bit 27
    // of leaf 1 says so.
    #[allow(unused_unsafe)]
    unsafe {
        let one = __cpuid(1).ecx;
        // SSE3, SSSE3, FMA, SSE4.1, SSE4.2, POPCNT, OSXSAVE and AVX.
        let need = 1 | 1 << 9 | 1 << 12 | 1 << 19 | 1 << 20 | 1 << 23 | 1 << 27 | 1 << 28;
        if one & need != need || __cpuid(0).eax < 7 || __cpuid(0x8000_0000).eax < 0x8000_0001 {
            return false;
        }
        // The system keeps the wide registers of each thread.
        let kept: u32;
        core::arch::asm!("xgetbv", in("ecx") 0u32, out("eax") kept, out("edx") _, options(nomem, nostack));
        // BMI, AVX2 and BMI2; LZCNT.
        let seven = 1 << 3 | 1 << 5 | 1 << 8;
        kept & 6 == 6 && __cpuid_count(7, 0).ebx & seven == seven && __cpuid(0x8000_0001).ecx & 1 << 5 != 0
    }
}

/// Set the hash keys and what the processor has, once, before any Dovy
/// code runs.
pub(crate) fn hash_init() {
    static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // `DOVY_VECTORS=base` takes the code every processor runs, to
        // compare the two; nothing asks for the other where it cannot run.
        let base = sys::env_value(b"DOVY_VECTORS\0").is_some_and(|v| v == b"base");
        dovy_rt_wide.store((!base && wide_vectors()) as u32, Ordering::Relaxed);
    }
    let fixed = sys::env_value(b"DOVY_HASH_SEED\0")
        .and_then(|v| core::str::from_utf8(v).ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    let mut bytes = [0u8; 48];
    let mut state = match fixed {
        Some(seed) => seed,
        None if sys::random_bytes(&mut bytes) => 0,
        // No secure source: the clock and where the system placed this
        // process's stack and code, which a remote sender cannot see.
        None => {
            let here = 0u8;
            sys::now() ^ (&here as *const u8 as u64).rotate_left(32) ^ (hash_init as usize as u64).rotate_left(17)
        }
    };
    for (i, key) in dovy_rt_hash_keys.iter().enumerate() {
        let mut k = u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap());
        if fixed.is_some() || k == 0 {
            k ^= splitmix(&mut state);
        }
        // Odd, so that no key multiplies a hash to zero.
        key.store(k | 1, Ordering::Relaxed);
    }
    // The one that multiplies integers spreads consecutive ones evenly.
    let word = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
    let random = [word(32) ^ splitmix(&mut state), word(40) ^ splitmix(&mut state)];
    dovy_rt_hash_keys[1].store(spread::even_multiplier(hash_key(1), random), Ordering::Relaxed);
}

/// The next number of a SplitMix64 sequence.
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn hash_key(i: usize) -> u64 {
    dovy_rt_hash_keys[i].load(Ordering::Relaxed)
}

/// The two halves of the 128-bit product of `a` and `b`, combined.
#[inline(always)]
fn fold_mul(a: u64, b: u64) -> u64 {
    let p = u128::from(a) * u128::from(b);
    (p as u64) ^ ((p >> 64) as u64)
}

/// The start of every hash.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_seed() -> u64 {
    hash_key(0)
}

/// The last step of every hash: a multiply and add with random keys
/// (multiply-shift hashing, which is universal in the upper bits that
/// tables use), and the upper half folded into the lower one for tables
/// that use the lower bits.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_finish(h: u64) -> u64 {
    let m = h.wrapping_mul(hash_key(1)).wrapping_add(hash_key(2));
    m ^ (m >> 32)
}

/// The hash of a string's bytes, keyed: eight bytes at a time through
/// 128-bit multiplies with the keys, as Go's and wyhash do.
///
/// # Safety
/// `s` must point to a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_hash_str(s: *const Str) -> u64 {
    // SAFETY: guaranteed by the caller.
    let s = unsafe { &*s };
    let (seed, first) = (hash_key(3), hash_key(0));
    // A text of a few bytes, as a map's keys often are, is one number.
    #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
    if s.len.wrapping_sub(1) < INLINE {
        // SAFETY: guaranteed by the caller.
        return fold_mul(HASHED ^ s.len as u64, fold_mul(unsafe { s.few() } ^ first, seed));
    }
    // SAFETY: guaranteed by the caller.
    unsafe { hash_long(s) }
}

/// [`dovy_rt_hash_str`] for a text that is not one number. Out of line, and
/// called last: the way of a short text then saves no registers.
///
/// # Safety
/// `s` is a string.
#[inline(never)]
unsafe fn hash_long(s: &Str) -> u64 {
    // SAFETY: guaranteed by the caller.
    hash_bytes(unsafe { s.bytes() }, [hash_key(3), hash_key(0), hash_key(1), hash_key(2)])
}

const HASHED: u64 = 0x1d8e_4e27_c47d_124f;

/// The keyed hash of `p`; `k[0]` is the seed and the others are secrets.
fn hash_bytes(p: &[u8], k: [u64; 4]) -> u64 {
    let r8 = |i: usize| u64::from_le_bytes(p[i..i + 8].try_into().unwrap());
    let r4 = |i: usize| u64::from(u32::from_le_bytes(p[i..i + 4].try_into().unwrap()));
    let n = p.len();
    let mut seed = k[0];
    let (a, b) = match n {
        0 => return fold_mul(seed ^ k[1], HASHED),
        1..=3 => (u64::from(p[0]) | u64::from(p[n >> 1]) << 8 | u64::from(p[n - 1]) << 16, 0),
        4..=8 => {
            let (lo, hi) = if n == 8 { (r8(0), r8(0)) } else { (r4(0), r4(n - 4)) };
            (lo, hi)
        }
        9..=16 => (r8(0), r8(n - 8)),
        _ => {
            let mut i = 0;
            let mut left = n;
            if left > 48 {
                let (mut s1, mut s2) = (seed, seed);
                while left > 48 {
                    seed = fold_mul(r8(i) ^ k[1], r8(i + 8) ^ seed);
                    s1 = fold_mul(r8(i + 16) ^ k[2], r8(i + 24) ^ s1);
                    s2 = fold_mul(r8(i + 32) ^ k[3], r8(i + 40) ^ s2);
                    i += 48;
                    left -= 48;
                }
                seed ^= s1 ^ s2;
            }
            while left > 16 {
                seed = fold_mul(r8(i) ^ k[1], r8(i + 8) ^ seed);
                i += 16;
                left -= 16;
            }
            (r8(i + left - 16), r8(i + left - 8))
        }
    };
    fold_mul(HASHED ^ n as u64, fold_mul(a ^ k[1], b ^ seed))
}

/// The hash of a float; `0.0` and `-0.0`, which are equal, hash the same.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_hash_f64(x: f64) -> u64 {
    if x == 0.0 { 0 } else { x.to_bits() }
}

/// A Dovy `String` as compiled code lays it out: UTF-8 bytes and their
/// length. Compiled code passes strings by address.
///
/// A text of at most `INLINE` bytes (7 on a 64-bit target) may be held in
/// the first word itself, with no block (chapter 2.3): its low bit is set,
/// which no block's address has, and its bytes follow that first byte,
/// the unused ones zero. `len` is the length either way, and the bytes
/// are at `data()`: the block's for a string with one, the word's own for
/// an inline one. Retaining and releasing an inline string do nothing.
#[repr(C)]
pub struct Str {
    ptr: *const u8,
    len: usize,
}

/// The most bytes an inline string holds.
const INLINE: usize = core::mem::size_of::<usize>() - 1;

impl Str {
    /// Whether the bytes are in the first word.
    #[inline(always)]
    fn inline(&self) -> bool {
        self.ptr as usize & 1 != 0
    }

    /// Where the bytes are.
    #[inline(always)]
    fn data(&self) -> *const u8 {
        if self.inline() { (&raw const self.ptr).cast::<u8>().wrapping_add(1) } else { self.ptr }
    }

    /// # Safety
    /// `self.ptr` must point to `self.len` readable bytes, or `len` be 0,
    /// or the string be inline.
    #[inline(always)]
    unsafe fn bytes(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: guaranteed by the caller; an inline string's bytes are
        // within `self`.
        unsafe { core::slice::from_raw_parts(self.data(), self.len) }
    }

    /// An inline string of `len` bytes, 1 to `INLINE`, that `fill` writes.
    #[inline(always)]
    fn inline_with(len: usize, fill: impl FnOnce(&mut [u8])) -> Str {
        debug_assert!(len > 0 && len <= INLINE);
        let mut word = [0u8; core::mem::size_of::<usize>()];
        word[0] = 1;
        fill(&mut word[1..=len]);
        Str { ptr: usize::from_ne_bytes(word) as *const u8, len }
    }

    /// Bytes `start..start + len` of `from` as a new string.
    #[inline(always)]
    fn piece(from: &[u8], start: usize, len: usize) -> Str {
        debug_assert!(start + len <= from.len());
        // SAFETY: the bytes read are within `from`: for a piece of a few
        // bytes, eight of it from its start or up to its end, of which
        // those that are not the piece's are cleared.
        unsafe {
            let at = from.as_ptr().add(start);
            #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
            if len.wrapping_sub(1) < INLINE {
                let word = if from.len() - start >= 8 {
                    let over = 8 * (8 - len);
                    at.cast::<u64>().read_unaligned() << over >> over
                } else if start + len >= 8 {
                    at.add(len).sub(8).cast::<u64>().read_unaligned() >> (8 * (8 - len))
                } else {
                    few_bytes(at, len)
                };
                return Str { ptr: (word << 8 | 1) as usize as *const u8, len };
            }
            new_str(len, |buf| copy_short(buf.as_mut_ptr(), at, len))
        }
    }

    /// The bytes of a string of one to seven, as the lowest of a word.
    ///
    /// # Safety
    /// The string must be valid and hold one to seven bytes.
    #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
    #[inline(always)]
    unsafe fn few(&self) -> u64 {
        // SAFETY: guaranteed by the caller.
        if self.inline() { self.word() >> 8 } else { unsafe { few_bytes(self.ptr, self.len) } }
    }

    /// The word of an inline string: its bytes, those not used zero, and
    /// the 1 that marks it, which is ASCII and no letter.
    #[inline(always)]
    fn word(&self) -> u64 {
        self.ptr as usize as u64
    }
}

/// Exit status of a program that fails.
const FAILURE_STATUS: i32 = 70;

/// Held while a line is written: a system keeps only a short write to a
/// pipe in one piece (512 bytes on macOS), so without it a long line of one
/// thread could hold a line of another.
static PRINTING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Wait for [`PRINTING`], and take it. The thread that holds it may wait
/// for a slow reader of the output, so this sleeps rather than spin.
fn printing() {
    let mut turns = 0u32;
    while PRINTING.swap(true, Ordering::Acquire) {
        turns += 1;
        if turns < 32 { sys::yield_thread() } else { sys::nap() }
    }
}

/// Wait, a second at most, until the line being written is.
fn printed() {
    let until = sys::now().saturating_add(1_000_000_000);
    while PRINTING.load(Ordering::Acquire) && sys::now() < until {
        sys::nap();
    }
}

/// `print(text)`: write the text and a line break to standard output.
///
/// # Safety
/// `s` must point to a valid string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_print(s: *const Str) {
    // SAFETY: guaranteed by the caller.
    let text = unsafe { (*s).bytes() };
    let len = text.len();
    // One write for the common case.
    let mut line = [0u8; 1024];
    // In a recorded run, a line printed is an ordered operation: written
    // in the recording while the output is this fiber's.
    let recorded = record::on();
    let want = if recorded { record::turn(record::OUTPUT, 1) } else { 0 };
    printing();
    if (recorded || record::over()) && !record::line(1, text, want) {
        // The run is over, and the process about to end.
    } else if len < line.len() {
        line[..len].copy_from_slice(text);
        line[len] = b'\n';
        sys::write_stdout(&line[..=len]);
    } else {
        sys::write_stdout(text);
        sys::write_stdout(b"\n");
    }
    PRINTING.store(false, Ordering::Release);
}

/// `dovy_rt_alloc` for a size the compiler knows, as its size class
/// (`dovy_mir::size_class`, never 0).
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_alloc_class(class: usize) -> *mut u8 {
    let p = pool::alloc_class(class);
    if p.is_null() {
        out_of_memory();
    }
    if watch::sees_allocations() {
        watch::allocated(p, pool::class_size(class));
    }
    if COUNT_LIVE.load(Ordering::Relaxed) {
        LIVE.fetch_add(1, Ordering::Relaxed);
        if leaks::listing() {
            leaks::add(p);
        }
    }
    p
}

/// A heap block: a class instance, a boxed value or a string's bytes,
/// header included. The caller writes the header.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_alloc(size: usize, _align: usize) -> *mut u8 {
    let p = pool::alloc_at_hand(size);
    if !p.is_null() { p } else { alloc_seen(size) }
}

/// `dovy_rt_alloc` for a large block, on a thread without a pool, and in a
/// program whose allocations are recorded or counted.
#[cfg_attr(all(target_os = "linux", target_arch = "x86_64"), inline(never))]
fn alloc_seen(size: usize) -> *mut u8 {
    let p = pool::alloc(size);
    if p.is_null() {
        out_of_memory();
    }
    if watch::sees_allocations() {
        watch::allocated(p, size);
    }
    if COUNT_LIVE.load(Ordering::Relaxed) {
        LIVE.fetch_add(1, Ordering::Relaxed);
        if leaks::listing() {
            leaks::add(p);
        }
    }
    p
}

fn new_str(len: usize, fill: impl FnOnce(&mut [u8])) -> Str {
    if len == 0 {
        return Str { ptr: core::ptr::null(), len: 0 };
    }
    if len <= INLINE {
        return Str::inline_with(len, fill);
    }
    let block = dovy_rt_alloc(16 + len, 8);
    // SAFETY: `block` is a fresh allocation of 16 + `len` bytes.
    unsafe {
        // Strings are shareable: their counts change atomically.
        block.cast::<Header>().write(Header { count: 1 | ATOMIC, info: core::ptr::null() });
        let p = block.add(16);
        fill(core::slice::from_raw_parts_mut(p, len));
        Str { ptr: p, len }
    }
}

/// A string's block with room for `room` bytes, none written yet: they start
/// 16 bytes into it.
pub(crate) fn string_block(room: usize) -> *mut u8 {
    let block = dovy_rt_alloc(16 + room, 8);
    // SAFETY: a fresh block of that size. A string's count changes
    // atomically, as in `new_str`.
    unsafe { block.cast::<Header>().write(Header { count: 1 | ATOMIC, info: core::ptr::null() }) };
    block
}

/// `a + b` on strings.
///
/// # Safety
/// The pointers must point to valid strings; `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_concat(out: *mut Str, a: *const Str, b: *const Str) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        match joined_words(&*a, &*b) {
            Some(s) => put(out, s),
            None => concat_long(out, a, b),
        }
    }
}

/// [`dovy_rt_concat`] where the text gets a block, out of line for the sake
/// of the one that gets none.
///
/// # Safety
/// As for `dovy_rt_concat`.
#[inline(never)]
unsafe fn concat_long(out: *mut Str, a: *const Str, b: *const Str) {
    // SAFETY: guaranteed by the caller.
    put(out, unsafe { joined(&[&*a, &*b]) });
}

/// `a + b` where both are in their own words, or empty, and so is the
/// text of both: `"0$n"` for a digit.
#[inline(always)]
fn joined_words(a: &Str, b: &Str) -> Option<Str> {
    #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
    {
        let len = a.len + b.len;
        let held = |s: &Str| s.inline() || s.len == 0;
        if len.wrapping_sub(1) < INLINE && held(a) && held(b) {
            // The bytes after a text's last are zero.
            let bytes = |s: &Str| if s.len == 0 { 0 } else { s.word() >> 8 };
            let word = bytes(a) | bytes(b) << (8 * a.len);
            return Some(Str { ptr: (word << 8 | 1) as usize as *const u8, len });
        }
    }
    let _ = (a, b);
    None
}

/// `a + b` where the result takes `a`'s place in a local (`s += b`). When
/// nothing else holds `a`'s block and the block has room after `a`'s
/// bytes, `b` is copied there and the result is a second reference to the
/// same block: `a` still reads its own bytes, which nothing changes, and
/// the caller releases it next. Otherwise the result is a new block with
/// room for as much again, so a loop of appends copies each byte a
/// bounded number of times.
///
/// # Safety
/// The pointers must point to valid strings; `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_concat_grow(out: *mut Str, a: *const Str, b: *const Str) {
    // SAFETY: guaranteed by the caller.
    unsafe { concat_grow(out, a, &[&*b]) };
}

/// `a + b + c + d` where the result takes `a`'s place in a local, as
/// `dovy_rt_concat_grow`: `s += "$x,$y"` with no string made of the parts.
/// A part that is not needed is empty.
///
/// # Safety
/// The pointers must point to valid strings; `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_concat_grow4(
    out: *mut Str,
    a: *const Str,
    b: *const Str,
    c: *const Str,
    d: *const Str,
) {
    // SAFETY: guaranteed by the caller.
    unsafe { concat_grow(out, a, &[&*b, &*c, &*d]) };
}

/// # Safety
/// `a` must point to a valid string and `out` to writable memory.
#[inline(always)]
unsafe fn concat_grow<const N: usize>(out: *mut Str, a: *const Str, more: &[&Str; N]) {
    // SAFETY: guaranteed by the caller.
    let text = unsafe { (*a).bytes() };
    let added: usize = more.iter().map(|m| m.len).sum();
    let len = text.len() + added;
    if !text.is_empty() && added > 0 && len > INLINE && unsafe { !(*a).inline() } {
        // SAFETY: a string that is not empty and not inline has its
        // header 16 bytes before its bytes. What is added may be a part of
        // the same block: only bytes after `a`'s own are written.
        unsafe {
            let block = (*a).ptr.sub(16).cast_mut();
            let head = block.cast::<Header>();
            let alone = load(head) & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1 && (*head).info.is_null();
            let room = if alone { pool::room(block) } else { 0 };
            if 16 + len <= room {
                let mut at = 16 + text.len();
                for m in more {
                    put_text(block.add(at), m, room - at);
                    at += m.len;
                }
                dovy_rt_retain_str((*a).ptr);
                put(out, Str { ptr: (*a).ptr, len });
                return;
            }
        }
    }
    if len == 0 {
        put(out, Str { ptr: core::ptr::null(), len: 0 });
        return;
    }
    if len <= INLINE {
        let s = Str::inline_with(len, |buf| {
            let mut at = text.len();
            // SAFETY: `buf` holds the texts.
            unsafe {
                copy_short(buf.as_mut_ptr(), text.as_ptr(), text.len());
                for m in more {
                    put_text(buf.as_mut_ptr().add(at), m, len - at);
                    at += m.len;
                }
            }
        });
        // SAFETY: guaranteed by the caller.
        put(out, s);
        return;
    }
    let block = dovy_rt_alloc(16 + len + len.max(16), 8);
    // SAFETY: `block` is a fresh allocation that holds the header and
    // the texts.
    unsafe {
        block.cast::<Header>().write(Header { count: 1 | ATOMIC, info: core::ptr::null() });
        let p = block.add(16);
        core::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len());
        let mut at = text.len();
        for m in more {
            put_text(p.add(at), m, len - at);
            at += m.len;
        }
        put(out, Str { ptr: p, len });
    }
}

/// The texts joined in one new string.
///
/// # Safety
/// They must be valid strings.
#[inline(always)]
unsafe fn joined<const N: usize>(parts: &[&Str; N]) -> Str {
    let len = parts.iter().map(|p| p.len).sum();
    new_str(len, |buf| {
        let mut at = 0;
        for p in parts {
            // SAFETY: the buffer holds the parts' lengths together.
            unsafe { put_text(buf.as_mut_ptr().add(at), p, len - at) };
            at += p.len;
        }
    })
}

/// The bytes of `s` written at `to`, where `room` bytes may be. A text held
/// in its own word is one store where a whole word fits: the bytes after its
/// last go where nothing is yet.
///
/// # Safety
/// `s` must be a valid string of at most `room` bytes, and `to` point to
/// `room` writable ones, apart from it.
#[inline(always)]
unsafe fn put_text(to: *mut u8, s: &Str, room: usize) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
        if s.inline() && room >= 8 {
            to.cast::<u64>().write_unaligned(s.word() >> 8);
            return;
        }
        copy_short(to, s.data(), s.len);
    }
}

/// The `n` bytes at `p`, one to seven, as the lowest of a word, read by
/// their halves, which may overlap.
///
/// # Safety
/// `p` has `n` readable bytes.
#[cfg(all(target_pointer_width = "64", target_endian = "little"))]
#[inline(always)]
unsafe fn few_bytes(p: *const u8, n: usize) -> u64 {
    // SAFETY: each read stays within the `n` bytes.
    unsafe {
        if n >= 4 {
            let (a, b) = (p.cast::<u32>().read_unaligned(), p.add(n - 4).cast::<u32>().read_unaligned());
            u64::from(a) | u64::from(b) << ((n - 4) * 8)
        } else if n >= 2 {
            let (a, b) = (p.cast::<u16>().read_unaligned(), p.add(n - 2).cast::<u16>().read_unaligned());
            u64::from(a) | u64::from(b) << ((n - 2) * 8)
        } else {
            u64::from(*p)
        }
    }
}

/// Copy `n` bytes that do not overlap. Texts are mostly a few bytes long:
/// up to thirty-two are copied as two halves that may overlap, with no call.
///
/// # Safety
/// `src` has `n` readable bytes and `dst` `n` writable ones, apart.
#[inline(always)]
unsafe fn copy_short(dst: *mut u8, src: *const u8, n: usize) {
    // SAFETY: each read and write stays within the `n` bytes.
    unsafe {
        if n > 32 {
            core::ptr::copy_nonoverlapping(src, dst, n);
        } else if n > 16 {
            let (a, b) = (src.cast::<u128>().read_unaligned(), src.add(n - 16).cast::<u128>().read_unaligned());
            dst.cast::<u128>().write_unaligned(a);
            dst.add(n - 16).cast::<u128>().write_unaligned(b);
        } else if n >= 8 {
            let (a, b) = (src.cast::<u64>().read_unaligned(), src.add(n - 8).cast::<u64>().read_unaligned());
            dst.cast::<u64>().write_unaligned(a);
            dst.add(n - 8).cast::<u64>().write_unaligned(b);
        } else if n >= 4 {
            let (a, b) = (src.cast::<u32>().read_unaligned(), src.add(n - 4).cast::<u32>().read_unaligned());
            dst.cast::<u32>().write_unaligned(a);
            dst.add(n - 4).cast::<u32>().write_unaligned(b);
        } else if n > 0 {
            // One to three bytes: the first, the middle and the last.
            let (a, b, c) = (*src, *src.add(n / 2), *src.add(n - 1));
            *dst = a;
            *dst.add(n / 2) = b;
            *dst.add(n - 1) = c;
        }
    }
}

/// The strings of the list block `list` in one, with `separator` between
/// them (`List.join`).
///
/// # Safety
/// `list` must be null or a list block of strings, `separator` a valid
/// string, and `out` writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_join(out: *mut Str, list: *const u8, separator: *const Str) {
    // SAFETY: guaranteed by the caller.
    let (parts, between) = unsafe {
        let parts: &[Str] = if list.is_null() {
            &[]
        } else {
            let count = list.add(16).cast::<usize>().read();
            core::slice::from_raw_parts(list.add(32).cast(), count)
        };
        (parts, (*separator).bytes())
    };
    let size = parts.iter().map(|p| p.len).sum::<usize>() + between.len() * parts.len().saturating_sub(1);
    let s = new_str(size, |buf| {
        let mut at = 0;
        for (i, p) in parts.iter().enumerate() {
            // SAFETY: the buffer holds the parts and what is between them.
            unsafe {
                if i > 0 {
                    copy_short(buf.as_mut_ptr().add(at), between.as_ptr(), between.len());
                    at += between.len();
                }
                copy_short(buf.as_mut_ptr().add(at), p.bytes().as_ptr(), p.len);
            }
            at += p.len;
        }
    });
    put(out, s);
}

/// `a + b + c` in one allocation: an interpolation's parts.
///
/// # Safety
/// The pointers must point to valid strings; `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_concat3(out: *mut Str, a: *const Str, b: *const Str, c: *const Str) {
    // SAFETY: guaranteed by the caller.
    unsafe { put(out, joined(&[&*a, &*b, &*c])) };
}

/// `a + b + c + d` in one allocation.
///
/// # Safety
/// The pointers must point to valid strings; `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_concat4(out: *mut Str, a: *const Str, b: *const Str, c: *const Str, d: *const Str) {
    // SAFETY: guaranteed by the caller.
    unsafe { put(out, joined(&[&*a, &*b, &*c, &*d])) };
}

/// A text of at most 64 bytes; writing more to it fails.
struct Short {
    buf: [u8; 64],
    len: usize,
}

impl core::fmt::Write for Short {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.buf.get_mut(self.len..self.len + s.len()).ok_or(core::fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

struct Counter(usize);

impl core::fmt::Write for Counter {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

struct Filler<'a>(&'a mut [u8], usize);

impl core::fmt::Write for Filler<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.0[self.1..self.1 + s.len()].copy_from_slice(s.as_bytes());
        self.1 += s.len();
        Ok(())
    }
}

/// The place of a string a function writes, as compiled code passes it.
type StrOut = *mut Str;

fn format(out: StrOut, value: &dyn core::fmt::Display) {
    use core::fmt::Write;
    // The digits of a float take longer to find than to copy: they are
    // found once, in a buffer that holds all but the longest texts.
    let mut short = Short { buf: [0; 64], len: 0 };
    if write!(short, "{value}").is_ok() {
        let text = &short.buf[..short.len];
        let s = new_str(text.len(), |buf| buf.copy_from_slice(text));
        // SAFETY: compiled code passes a writable string slot.
        put(out, s);
        return;
    }
    let mut c = Counter(0);
    let _ = write!(c, "{value}");
    let s = new_str(c.0, |buf| {
        let _ = write!(Filler(buf, 0), "{value}");
    });
    // SAFETY: compiled code passes a writable string slot.
    put(out, s);
}

/// How many digits `v` has.
#[inline(always)]
fn digits(v: u64) -> usize {
    const TENS: [u64; 20] = {
        let mut t = [1u64; 20];
        let mut i = 1;
        while i < 20 {
            t[i] = t[i - 1] * 10;
            i += 1;
        }
        t[0] = 0;
        t
    };
    // The bits times log10(2), rounded down: right, or one too few.
    let least = ((64 - (v | 1).leading_zeros()) * 1233 >> 12) as usize;
    // 64 bits give 19: within the table.
    least + usize::from(v >= TENS[least.min(19)])
}

/// Write `v`, of `n` digits by [`digits`], at `to`, two digits at a time
/// from the last.
///
/// # Safety
/// `to` must point to `n` writable bytes.
#[inline(always)]
unsafe fn write_digits(to: *mut u8, mut v: u64, n: usize) {
    const PAIRS: &[u8; 200] = b"0001020304050607080910111213141516171819\
2021222324252627282930313233343536373839\
4041424344454647484950515253545556575859\
6061626364656667686970717273747576777879\
8081828384858687888990919293949596979899";
    let mut at = n;
    // SAFETY: a pair is below 100, so within the table; each step takes two
    // of the `n` digits, the last one or two.
    unsafe {
        while v >= 100 {
            let pair = (v % 100) as usize * 2;
            v /= 100;
            at -= 2;
            to.add(at).cast::<[u8; 2]>().write(PAIRS.as_ptr().add(pair).cast::<[u8; 2]>().read());
        }
        if v >= 10 {
            to.cast::<[u8; 2]>().write(PAIRS.as_ptr().add(v as usize * 2).cast::<[u8; 2]>().read());
        } else {
            to.write(b'0' + v as u8);
        }
    }
}

/// The eight digits of `v`, below 100,000,000, as bytes 0 to 9 with the
/// first digit lowest: halves, then pairs, then digits, each in one step.
#[inline(always)]
fn eight_digits(v: u64) -> u64 {
    debug_assert!(v < 100_000_000);
    let halves = v / 10_000 | (v % 10_000) << 32;
    let hundreds = (halves * 10_486 >> 20) & 0x7f_0000_007f;
    let pairs = hundreds | (halves - hundreds * 100) << 16;
    let tens = (pairs * 103 >> 10) & 0x000f_000f_000f_000f;
    tens | (pairs - tens * 10) << 8
}

/// The digits of `v`, below 100,000,000, as text with the first lowest and
/// zero bytes after the last, and how many there are.
#[inline(always)]
fn first_digits(v: u64) -> (u64, usize) {
    const ZEROS: u64 = 0x3030_3030_3030_3030;
    if v < 10_000 {
        // As `eight_digits`, from its second step on.
        let hundreds = v * 10_486 >> 20;
        let pairs = hundreds | (v - hundreds * 100) << 16;
        let tens = (pairs * 103 >> 10) & 0x000f_000f;
        let d = tens | (pairs - tens * 10) << 8;
        // The leading zeros, but for that of 0 itself.
        let skip = (d | 1 << 24).trailing_zeros() & !7;
        ((d | ZEROS >> 32) >> skip, 4 - (skip / 8) as usize)
    } else {
        let d = eight_digits(v);
        let skip = d.trailing_zeros() & !7;
        ((d | ZEROS) >> skip, 8 - (skip / 8) as usize)
    }
}

/// The text of a number in the string's own word, where it has room.
#[cfg(all(target_pointer_width = "64", target_endian = "little"))]
#[inline(always)]
fn inline_decimal(v: u64, negative: bool) -> Option<Str> {
    if v >= 10_000_000 {
        return None;
    }
    let (text, n) = first_digits(v);
    if negative {
        let word = text << 16 | u64::from(b'-') << 8 | 1;
        return (n < INLINE).then_some(Str { ptr: word as usize as *const u8, len: n + 1 });
    }
    Some(Str { ptr: (text << 8 | 1) as usize as *const u8, len: n })
}

/// The text of `v` in decimal digits.
pub(crate) fn number_text(v: u64) -> Str {
    whole(v, false)
}

/// The text of a whole number.
#[inline(always)]
fn whole(v: u64, negative: bool) -> Str {
    #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
    if let Some(s) = inline_decimal(v, negative) {
        return s;
    }
    let n = digits(v);
    let sign = usize::from(negative);
    new_str(sign + n, |text| {
        text[0] = b'-';
        // SAFETY: the text holds the sign and the digits.
        unsafe { write_digits(text.as_mut_ptr().add(sign), v, n) }
    })
}

/// Give compiled code the string it asked for.
#[inline(always)]
fn put(out: *mut Str, s: Str) {
    // Written as one: compiled code mostly copies the string next with one
    // read of 16 bytes, which would have to wait until two writes of 8 have
    // left the processor's store buffer.
    #[cfg(target_arch = "x86_64")]
    // SAFETY: compiled code passes a writable string slot; every x86-64
    // processor has SSE2.
    unsafe {
        use core::arch::x86_64::{_mm_set_epi64x, _mm_storeu_si128};
        _mm_storeu_si128(out.cast(), _mm_set_epi64x(s.len as i64, s.ptr as i64));
    }
    #[cfg(not(target_arch = "x86_64"))]
    // SAFETY: compiled code passes a writable string slot.
    unsafe {
        out.write(s)
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_i64(out: *mut Str, v: i64) {
    put(out, whole(v.unsigned_abs(), v < 0));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_u64(out: *mut Str, v: u64) {
    put(out, whole(v, false));
}

/// The text of `v` in `room`, 40 bytes of the caller's: a header that is
/// never counted, then the digits. The string in `out` lasts as long as
/// `room` does; retaining and releasing it do nothing.
///
/// # Safety
/// `out` must be a writable string slot and `room` 40 writable bytes,
/// aligned as a block header is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_fmt_i64_in(out: *mut Str, v: i64, room: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { decimal_in(out, v.unsigned_abs(), v < 0, room) }
}

/// # Safety
/// As for `dovy_rt_fmt_i64_in`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_fmt_u64_in(out: *mut Str, v: u64, room: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { decimal_in(out, v, false, room) }
}

/// # Safety
/// As for `dovy_rt_fmt_i64_in`.
#[inline(always)]
unsafe fn decimal_in(out: *mut Str, v: u64, negative: bool, room: *mut u8) {
    // The text is mostly copied next, with reads as wide as it is. Digits
    // written two at a time would make them wait until every one has left
    // the processor's store buffer, so it is made in registers.
    #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
    if let Some(s) = inline_decimal(v, negative) {
        put(out, s);
        return;
    }
    // SAFETY: as here.
    unsafe { long_decimal_in(out, v, negative, room) }
}

/// # Safety
/// As for `dovy_rt_fmt_i64_in`.
#[inline(never)]
unsafe fn long_decimal_in(out: *mut Str, v: u64, negative: bool, room: *mut u8) {
    const HALF: u64 = 100_000_000;
    let sign = usize::from(negative);
    // SAFETY: `room` holds a header and 24 bytes more; a number's text is
    // at most 20 digits and a sign.
    unsafe {
        room.cast::<Header>().write(Header { count: IMMORTAL, info: core::ptr::null() });
        let to = room.add(16);
        #[cfg(target_arch = "x86_64")]
        if v < 1_000_000_000_000_000 {
            use core::arch::x86_64::{_mm_set_epi64x, _mm_storeu_si128};
            let (text, n) = if v < HALF {
                let (text, n) = first_digits(v);
                (u128::from(text), n)
            } else {
                let (text, n) = first_digits(v / HALF);
                let rest = eight_digits(v % HALF) | 0x3030_3030_3030_3030;
                (u128::from(text) | u128::from(rest) << (8 * n), n + 8)
            };
            let text = if negative { text << 8 | u128::from(b'-') } else { text };
            _mm_storeu_si128(to.cast(), _mm_set_epi64x((text >> 64) as i64, text as i64));
            put(out, Str { ptr: to, len: sign + n });
            return;
        }
        let n = digits(v);
        to.write(b'-');
        write_digits(to.add(sign), v, n);
        put(out, Str { ptr: to, len: sign + n });
    }
}

/// An object's identity, as in `Customer@7f3a2c10`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_hex(out: *mut Str, v: u64) {
    format(out, &format_args!("{v:x}"))
}

/// Floats print in the shortest form that reads back as the same number,
/// without a fraction when they are whole: `30`, `0.1`, `1.5`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_f64(out: *mut Str, v: f64) {
    let mut buf = [0u8; 24];
    match few_digits(v, &mut buf) {
        Some(at) => put(out, new_str(buf.len() - at, |to| to.copy_from_slice(&buf[at..]))),
        None => format(out, &v),
    }
}

/// The text of a float that has up to 15 digits, at most 9 of them after
/// the point, at the end of `buf`; returns where it starts. Most floats of
/// a program are so: amounts, measures, whole numbers. Such a decimal is a
/// whole number divided by a power of ten, both exact, so one division
/// tells whether it is this float; and as no two decimals of 15 digits are
/// the same float, no shorter text is.
fn few_digits(v: f64, buf: &mut [u8; 24]) -> Option<usize> {
    const MOST: f64 = 1e15;
    let size = v.abs();
    if size.is_nan() || size >= MOST {
        return None;
    }
    let mut digits = size as u64;
    let mut places = 0;
    if digits as f64 != size {
        for (more, power) in [(3, 1e3), (9, 1e9)] {
            let scaled = size * power + 0.5;
            if scaled >= MOST {
                return None;
            }
            digits = scaled as u64;
            if digits as f64 / power == size {
                places = more;
                break;
            }
        }
        if places == 0 {
            return None;
        }
        while digits % 10 == 0 {
            digits /= 10;
            places -= 1;
        }
    }
    let mut at = buf.len();
    let mut digit = |d: u8| {
        at -= 1;
        buf[at] = d;
    };
    for _ in 0..places {
        digit(b'0' + (digits % 10) as u8);
        digits /= 10;
    }
    if places > 0 {
        digit(b'.');
    }
    loop {
        digit(b'0' + (digits % 10) as u8);
        digits /= 10;
        if digits == 0 {
            break;
        }
    }
    if v.is_sign_negative() {
        digit(b'-');
    }
    Some(at)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_f32(out: *mut Str, v: f32) {
    format(out, &v)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_bool(out: *mut Str, v: u8) {
    let text: &[u8] = if v != 0 { b"true" } else { b"false" };
    put(out, new_str(text.len(), |to| to.copy_from_slice(text)));
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_char(out: *mut Str, v: u32) {
    let mut buf = [0u8; 4];
    let text = char::from_u32(v).unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut buf);
    put(out, new_str(text.len(), |to| to.copy_from_slice(text.as_bytes())));
}

/// `a == b` on strings.
///
/// # Safety
/// The pointers must point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_eq(a: *const Str, b: *const Str) -> u8 {
    // SAFETY: guaranteed by the caller; every read is within the `n`
    // bytes both strings have.
    unsafe {
        let (a, b) = (&*a, &*b);
        let n = a.len;
        if n != b.len {
            return 0;
        }
        if n == 0 || a.ptr == b.ptr {
            return 1;
        }
        // Two texts held in their words are equal when the words are.
        if a.inline() && b.inline() {
            return 0;
        }
        let (p, q) = (a.data(), b.data());
        // Short texts, a map's keys mostly, by their two ends, which
        // overlap: no call.
        if n > 16 {
            return (a.bytes() == b.bytes()) as u8;
        }
        if n >= 8 {
            let first = p.cast::<u64>().read_unaligned() ^ q.cast::<u64>().read_unaligned();
            let last = p.add(n - 8).cast::<u64>().read_unaligned() ^ q.add(n - 8).cast::<u64>().read_unaligned();
            return (first | last == 0) as u8;
        }
        if n >= 4 {
            let first = p.cast::<u32>().read_unaligned() ^ q.cast::<u32>().read_unaligned();
            let last = p.add(n - 4).cast::<u32>().read_unaligned() ^ q.add(n - 4).cast::<u32>().read_unaligned();
            return (first | last == 0) as u8;
        }
        // One to three bytes: the first, the middle and the last.
        ((*p ^ *q) | (*p.add(n / 2) ^ *q.add(n / 2)) | (*p.add(n - 1) ^ *q.add(n - 1)) == 0) as u8
    }
}

/// Order of strings by code point, which for UTF-8 is the order of bytes.
///
/// # Safety
/// The pointers must point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_cmp(a: *const Str, b: *const Str) -> i32 {
    // SAFETY: guaranteed by the caller.
    let (a, b) = unsafe { (&*a, &*b) };
    // Eight bytes at a time, the first of them the highest: no call for
    // texts that differ early, as most do.
    #[cfg(all(target_pointer_width = "64", target_endian = "little"))]
    {
        let order = |x: u64, y: u64| if x.swap_bytes() < y.swap_bytes() { -1 } else { 1 };
        let n = a.len.min(b.len);
        if n >= 8 {
            // SAFETY: both texts have `n` bytes, in blocks.
            unsafe {
                let word = |s: &Str, at: usize| s.ptr.add(at).cast::<u64>().read_unaligned();
                let mut at = 0;
                while at + 8 <= n && at < 64 {
                    let (x, y) = (word(a, at), word(b, at));
                    if x != y {
                        return order(x, y);
                    }
                    at += 8;
                }
                // The last ones by a word that ends with them: what it
                // holds before them is equal.
                if at < 64 {
                    let (x, y) = (word(a, n - 8), word(b, n - 8));
                    return if x != y { order(x, y) } else { i32::from(a.len > b.len) - i32::from(a.len < b.len) };
                }
            }
        } else if (a.inline() || a.len >= 8) && (b.inline() || b.len >= 8) {
            // SAFETY: a text of eight bytes at least has them in a block.
            let first =
                |s: &Str| if s.inline() { s.word() >> 8 } else { unsafe { s.ptr.cast::<u64>().read_unaligned() } };
            let (x, y) = (first(a), first(b));
            if x != y {
                return order(x, y);
            }
        }
    }
    // SAFETY: guaranteed by the caller.
    match unsafe { a.bytes().cmp(b.bytes()) } {
        core::cmp::Ordering::Less => -1,
        core::cmp::Ordering::Equal => 0,
        core::cmp::Ordering::Greater => 1,
    }
}

/// Sort the strings of a list's block by their bytes, where they are.
/// Equal strings cannot be told apart, so the order among them is free;
/// each string keeps its count, since it only changes places.
///
/// # Safety
/// `block` must be null or a list block of strings that nothing else uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_sort_strs(block: *mut u8) {
    if block.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller: a count at 16, then the strings.
    unsafe {
        let n = *(block.add(16) as *const i64) as usize;
        let items = core::slice::from_raw_parts_mut(block.add(32) as *mut Str, n);
        items.sort_unstable_by(|a, b| a.bytes().cmp(b.bytes()));
    }
}

/// The CRC-32C tables for slicing by eight.
const CRC32C: [[u32; 256]; 8] = {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut j = 1;
    while j < 8 {
        let mut i = 0;
        while i < 256 {
            let prev = t[j - 1][i];
            t[j][i] = (prev >> 8) ^ t[0][(prev & 0xFF) as usize];
            i += 1;
        }
        j += 1;
    }
    t
};

// Whether the CPU computes CRC-32C itself (SSE 4.2's `crc32`), asked once.
#[cfg(target_arch = "x86_64")]
fn crc32c_hw_available() -> bool {
    use core::sync::atomic::{AtomicU8, Ordering};
    static KNOWN: AtomicU8 = AtomicU8::new(0);
    match KNOWN.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            // SAFETY: `cpuid` leaf 1 exists on every x86-64 CPU.
            let ecx = unsafe { core::arch::x86_64::__cpuid(1) }.ecx;
            let has = ecx & (1 << 20) != 0;
            KNOWN.store(if has { 1 } else { 2 }, Ordering::Relaxed);
            has
        }
    }
}

/// Tables that move a CRC-32C state on over `N` bytes of zeros, a power of
/// two: the state after them is `t[0][c & 255] ^ t[1][c >> 8 & 255] ^ ...`.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "crc")))]
const fn crc32c_over_zeros(n: usize) -> [[u32; 256]; 4] {
    // The step is linear in the state: what it makes of each bit, for one
    // byte first, then for twice as many each time.
    const fn apply(m: &[u32; 32], v: u32) -> u32 {
        let (mut out, mut bit) = (0, 0);
        while bit < 32 {
            if v >> bit & 1 != 0 {
                out ^= m[bit];
            }
            bit += 1;
        }
        out
    }
    let mut m = [0u32; 32];
    let mut bit = 0;
    while bit < 32 {
        let c = 1u32 << bit;
        m[bit] = CRC32C[0][(c & 0xFF) as usize] ^ (c >> 8);
        bit += 1;
    }
    let mut over = 1;
    while over < n {
        let mut twice = [0u32; 32];
        let mut bit = 0;
        while bit < 32 {
            twice[bit] = apply(&m, m[bit]);
            bit += 1;
        }
        m = twice;
        over *= 2;
    }
    let mut t = [[0u32; 256]; 4];
    let mut k = 0;
    while k < 4 {
        let mut i = 0;
        while i < 256 {
            t[k][i] = apply(&m, (i as u32) << (8 * k));
            i += 1;
        }
        k += 1;
    }
    t
}

/// The bytes of each of the three parts [`crc32c_parts`] reads side by side,
/// for long data and for what is left of it.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "crc")))]
const CRC_LONG: usize = 2048;
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "crc")))]
const CRC_SHORT: usize = 256;
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "crc")))]
static CRC_OVER_LONG: [[u32; 256]; 4] = crc32c_over_zeros(CRC_LONG);
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "crc")))]
static CRC_OVER_SHORT: [[u32; 256]; 4] = crc32c_over_zeros(CRC_SHORT);

/// CRC-32C of `bytes` from the inverted state `c`, eight bytes per `step`,
/// the processor's instruction. It answers after three cycles and can start
/// anew each cycle, so three parts of `N` bytes are read side by side, and
/// their states joined: a third of the time on data of some kilobytes.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "crc")))]
#[inline(always)]
fn crc32c_parts<const N: usize>(
    mut c: u32,
    bytes: &mut &[u8],
    over: &[[u32; 256]; 4],
    step: impl Fn(u32, u64) -> u32,
) -> u32 {
    let word = |b: &[u8], i: usize| {
        u64::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]])
    };
    let skip = |c: u32| {
        over[0][(c & 0xFF) as usize]
            ^ over[1][(c >> 8 & 0xFF) as usize]
            ^ over[2][(c >> 16 & 0xFF) as usize]
            ^ over[3][(c >> 24) as usize]
    };
    while bytes.len() >= 3 * N {
        let (now, rest) = bytes.split_at(3 * N);
        let (first, others) = now.split_at(N);
        let (second, third) = others.split_at(N);
        let (mut d, mut e) = (0u32, 0u32);
        let mut i = 0;
        while i + 8 <= N {
            c = step(c, word(first, i));
            d = step(d, word(second, i));
            e = step(e, word(third, i));
            i += 8;
        }
        c = skip(skip(c) ^ d) ^ e;
        *bytes = rest;
    }
    c
}

/// CRC-32C of `bytes` from the inverted state `c` with SSE 4.2's `crc32`.
///
/// # Safety
/// The processor must have SSE 4.2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.2")]
unsafe fn crc32c_sse42(c: u32, bytes: &[u8]) -> u32 {
    use core::arch::x86_64::{_mm_crc32_u8, _mm_crc32_u64};
    let mut bytes = bytes;
    let c = crc32c_parts::<CRC_LONG>(c, &mut bytes, &CRC_OVER_LONG, |c, w| _mm_crc32_u64(c as u64, w) as u32);
    let c = crc32c_parts::<CRC_SHORT>(c, &mut bytes, &CRC_OVER_SHORT, |c, w| _mm_crc32_u64(c as u64, w) as u32);
    let mut c = c as u64;
    let mut chunks = bytes.chunks_exact(8);
    for w in &mut chunks {
        c = _mm_crc32_u64(c, u64::from_le_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]));
    }
    let mut c = c as u32;
    for &b in chunks.remainder() {
        c = _mm_crc32_u8(c, b);
    }
    c
}

/// CRC-32C of `bytes` from the inverted state `c` with ARM's `crc32c`.
///
/// # Safety
/// The processor must have the CRC instructions.
#[cfg(all(target_arch = "aarch64", target_feature = "crc"))]
unsafe fn crc32c_arm(c: u32, bytes: &[u8]) -> u32 {
    use core::arch::aarch64::{__crc32cb, __crc32cd};
    let mut bytes = bytes;
    // SAFETY: the target has the CRC instructions.
    let step = |c, w| unsafe { __crc32cd(c, w) };
    let c = crc32c_parts::<CRC_LONG>(c, &mut bytes, &CRC_OVER_LONG, step);
    let mut c = crc32c_parts::<CRC_SHORT>(c, &mut bytes, &CRC_OVER_SHORT, step);
    let mut chunks = bytes.chunks_exact(8);
    for w in &mut chunks {
        c = step(c, u64::from_le_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]));
    }
    for &b in chunks.remainder() {
        // SAFETY: as above.
        c = unsafe { __crc32cb(c, b) };
    }
    c
}

/// The CRC-32C of a list of bytes, continuing from `seed` (0 to start).
///
/// # Safety
/// `block` is null (empty) or a list block of `u8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_crc32c(block: *const u8, seed: i64) -> i64 {
    let bytes: &[u8] = if block.is_null() {
        &[]
    } else {
        // SAFETY: guaranteed by the caller: a count at 16, then the bytes.
        unsafe { core::slice::from_raw_parts(block.add(32), *(block.add(16) as *const i64) as usize) }
    };
    let mut c = !(seed as u32);
    #[cfg(target_arch = "x86_64")]
    {
        if crc32c_hw_available() {
            // SAFETY: the CPU reports SSE 4.2, checked just above.
            return (!unsafe { crc32c_sse42(c, bytes) }) as i64;
        }
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "crc"))]
    {
        // SAFETY: the target has the CRC instructions.
        return (!unsafe { crc32c_arm(c, bytes) }) as i64;
    }
    #[allow(unreachable_code)]
    let mut chunks = bytes.chunks_exact(8);
    for w in &mut chunks {
        let lo = u32::from_le_bytes([w[0], w[1], w[2], w[3]]) ^ c;
        let hi = u32::from_le_bytes([w[4], w[5], w[6], w[7]]);
        c = CRC32C[7][(lo & 0xFF) as usize]
            ^ CRC32C[6][((lo >> 8) & 0xFF) as usize]
            ^ CRC32C[5][((lo >> 16) & 0xFF) as usize]
            ^ CRC32C[4][(lo >> 24) as usize]
            ^ CRC32C[3][(hi & 0xFF) as usize]
            ^ CRC32C[2][((hi >> 8) & 0xFF) as usize]
            ^ CRC32C[1][((hi >> 16) & 0xFF) as usize]
            ^ CRC32C[0][(hi >> 24) as usize];
    }
    for &b in chunks.remainder() {
        c = CRC32C[0][((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    (!c) as i64
}

/// The `|size|` bytes from `at` of a list of bytes as an unsigned number,
/// little-endian, or big-endian when `size` is negative.
///
/// # Safety
/// `block` is a list block of `u8` holding those bytes, `|size| <= 8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_read_bytes(block: *const u8, at: i64, size: i64) -> i64 {
    let n = size.unsigned_abs() as usize;
    if block.is_null() || n == 0 {
        return 0;
    }
    let mut word = [0u8; 8];
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { core::slice::from_raw_parts(block.add(32 + at as usize), n) };
    if size > 0 {
        word[..n].copy_from_slice(bytes);
        i64::from_le_bytes(word)
    } else {
        word[8 - n..].copy_from_slice(bytes);
        i64::from_be_bytes(word)
    }
}

/// Add the low `|size|` bytes of `v` at the end of the list of bytes `out`,
/// which has room for them: little-endian, or big-endian when `size` is
/// negative.
///
/// # Safety
/// `out` is a list block of `u8` that nothing else uses, with room for
/// `|size|` more, and `|size| <= 8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_add_bytes(out: *mut u8, v: i64, size: i64) {
    let n = size.unsigned_abs() as usize;
    if n == 0 || out.is_null() {
        return;
    }
    let little = v.to_le_bytes();
    let big = v.to_be_bytes();
    let from = if size > 0 { little.as_ptr() } else { big[8 - n..].as_ptr() };
    // SAFETY: guaranteed by the caller: a count at 16, then the bytes.
    unsafe {
        let len = out.add(16) as *mut i64;
        let at = out.add(32 + *len as usize);
        // A copy of a known size is one store.
        match n {
            8 => core::ptr::copy_nonoverlapping(from, at, 8),
            4 => core::ptr::copy_nonoverlapping(from, at, 4),
            _ => core::ptr::copy_nonoverlapping(from, at, n),
        }
        *len += n as i64;
    }
}

/// Add the bytes `from..<until` of the list `src` at the end of the list
/// block `out`, which has room for them.
///
/// # Safety
/// `out` is a list block of `u8` that nothing else uses, with room for
/// `until - from` more; `src` is null or a list block of `u8` holding
/// `until` bytes at least, and `0 <= from <= until`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_append_bytes(out: *mut u8, src: *const u8, from: i64, until: i64) {
    let n = (until - from) as usize;
    if n == 0 || out.is_null() || src.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller: a count at 16, then the bytes.
    unsafe {
        let len = out.add(16) as *mut i64;
        // Checked all the same: bytes from outside are copied here.
        if until < from || until - from > *(out.add(24) as *const i64) - *len {
            no_room();
        }
        core::ptr::copy_nonoverlapping(src.add(32 + from as usize), out.add(32 + *len as usize), n);
        *len += n as i64;
    }
}

/// Add `count` little-endian 8-byte integers, read from the list of bytes
/// `src` at byte `at`, at the end of the list block of `Int` `out`, which
/// has room for them.
///
/// # Safety
/// `out` is a list block of `i64` that nothing else uses, with room for
/// `count` more; `src` is null or a list block of `u8` holding
/// `at + 8 * count` bytes at least, and `0 <= at`, `0 <= count`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_append_words(out: *mut u8, src: *const u8, at: i64, count: i64) {
    let n = count as usize;
    if n == 0 || out.is_null() || src.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller: a count at 16, then the elements.
    unsafe {
        let len = out.add(16) as *mut i64;
        if count < 0 || count > *(out.add(24) as *const i64) - *len {
            no_room();
        }
        let dst = out.add(32 + 8 * *len as usize);
        let from = src.add(32 + at as usize);
        if cfg!(target_endian = "little") {
            core::ptr::copy_nonoverlapping(from, dst, 8 * n);
        } else {
            for k in 0..n {
                let mut word = [0u8; 8];
                word.copy_from_slice(core::slice::from_raw_parts(from.add(8 * k), 8));
                (dst.add(8 * k) as *mut i64).write_unaligned(i64::from_le_bytes(word));
            }
        }
        *len += count;
    }
}

/// Compare two lists of bytes: -1, 0 or 1.
///
/// # Safety
/// Each is null (empty) or a list block of `u8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_compare_bytes(a: *const u8, b: *const u8) -> i64 {
    // SAFETY: guaranteed by the caller: a count at 16, then the bytes.
    let bytes = |l: *const u8| -> &[u8] {
        if l.is_null() {
            &[]
        } else {
            unsafe { core::slice::from_raw_parts(l.add(32), *(l.add(16) as *const i64) as usize) }
        }
    };
    match bytes(a).cmp(bytes(b)) {
        core::cmp::Ordering::Less => -1,
        core::cmp::Ordering::Equal => 0,
        core::cmp::Ordering::Greater => 1,
    }
}

/// Fill the list block `order` with the places of the strings of `keys`
/// in sorted order, equal strings in the order they have in `keys`.
///
/// # Safety
/// Each is null or a list block; `order` holds `Int`s, is as long as
/// `keys` at most and nothing else uses it; `keys` holds strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_order_strs(order: *mut u8, keys: *const u8) {
    if order.is_null() || keys.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller: a count at 16, then the elements.
    unsafe {
        let n = *(order.add(16) as *const i64) as usize;
        let keys = core::slice::from_raw_parts(keys.add(32) as *const Str, *(keys.add(16) as *const i64) as usize);
        let places = core::slice::from_raw_parts_mut(order.add(32) as *mut i64, n.min(keys.len()));
        for (i, place) in places.iter_mut().enumerate() {
            *place = i as i64;
        }
        places.sort_unstable_by(|a, b| keys[*a as usize].bytes().cmp(keys[*b as usize].bytes()).then(a.cmp(b)));
    }
}

/// Put every live slot of the hash table `old` (a negative number whose
/// upper half is where its probing starts) into the first free slot of
/// `table` at or after that place, wrapping around (`Map`, 28.3).
///
/// # Safety
/// Each is null or a list block of `Int`s; nothing else uses `table`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_rehash(table: *mut u8, old: *const u8) {
    if table.is_null() || old.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller: a count at 16, then the elements.
    unsafe {
        let old = core::slice::from_raw_parts(old.add(32) as *const i64, *(old.add(16) as *const i64) as usize);
        let table = core::slice::from_raw_parts_mut(table.add(32) as *mut i64, *(table.add(16) as *const i64) as usize);
        if table.is_empty() {
            return;
        }
        let mask = table.len() - 1;
        // The live slots of a stretch are picked without a jump on each,
        // which no processor guesses, then placed.
        let mut live = [0i64; 64];
        for stretch in old.chunks(live.len()) {
            let mut n = 0;
            for &slot in stretch {
                live[n] = slot;
                n += usize::from(slot < 0);
            }
            for &slot in &live[..n] {
                let bits = (slot >> 33) as usize & 0x3fff_ffff;
                let mut i = bits * table.len() >> 30;
                // At most once around: a table with no room keeps what fits.
                for _ in 0..table.len() {
                    if table[i] == 0 {
                        table[i] = slot;
                        break;
                    }
                    i = (i + 1) & mask;
                }
            }
        }
    }
}

/// `s.count`: the number of characters.
///
/// # Safety
/// `s` must point to a valid string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_count(s: *const Str) -> i64 {
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { (*s).bytes() };
    bytes.iter().filter(|b| (**b as i8) >= -0x40).count() as i64
}

/// Bytes `start..end` of `s` as a new string; the caller checked that both
/// are character boundaries inside it.
///
/// # Safety
/// `s` must point to a valid string and `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_slice(out: *mut Str, s: *const Str, start: i64, end: i64) {
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { (*s).bytes() };
    let part = &bytes[start as usize..end as usize];
    // All of it (a `trim` with nothing to take away) is the same text, but
    // for one that is not counted: it may be a number's digits, which last
    // as long as a caller's stack frame.
    // SAFETY: guaranteed by the caller.
    let block = str_block(unsafe { (*s).ptr });
    if part.len() == bytes.len() && !block.is_null() && load(block.cast()) & IMMORTAL == 0 {
        // SAFETY: guaranteed by the caller.
        unsafe {
            dovy_rt_retain(block);
            put(out, core::ptr::read(s));
        }
        return;
    }
    put(out, Str::piece(bytes, start as usize, part.len()));
}

/// The top bit of each byte of `w` that equals the byte `pattern` repeats,
/// exactly: no carry leaves a byte.
#[inline(always)]
fn equal_bytes(w: u64, pattern: u64) -> u64 {
    const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
    let x = w ^ pattern;
    !((x & LOW).wrapping_add(LOW) | x | LOW)
}

/// Where the pieces of `hay` between each `needle`, which is not empty,
/// start and end, given to `piece` in order until it says no: what `split`
/// returns.
#[inline(always)]
fn each_piece(hay: &[u8], needle: &[u8], mut piece: impl FnMut(usize, usize) -> bool) {
    let n = hay.len();
    let mut done = 0;
    if needle.len() == 1 {
        // One byte: eight bytes of the text at a time, then the rest.
        let first = needle[0];
        let pattern = 0x0101_0101_0101_0101 * u64::from(first);
        let mut i = 0;
        while i + 8 <= n {
            // SAFETY: eight bytes from `i` are within `hay`.
            let w = u64::from_le(unsafe { hay.as_ptr().add(i).cast::<u64>().read_unaligned() });
            let mut found = equal_bytes(w, pattern);
            while found != 0 {
                let at = i + found.trailing_zeros() as usize / 8;
                if !piece(done, at) {
                    return;
                }
                done = at + 1;
                found &= found - 1;
            }
            i += 8;
        }
        if i < n {
            // The bytes left, fewer than eight, as one word: the end of
            // the last eight bytes of a text that long, or a short text
            // read by its halves, which may overlap.
            let left = n - i;
            let p = hay.as_ptr();
            // SAFETY: every read is within the `n` bytes.
            let w = unsafe {
                if n >= 8 {
                    u64::from_le(p.add(n - 8).cast::<u64>().read_unaligned()) >> ((8 - left) * 8)
                } else if n >= 4 {
                    let (a, b) = (p.cast::<u32>().read_unaligned(), p.add(n - 4).cast::<u32>().read_unaligned());
                    u64::from(u32::from_le(a)) | u64::from(u32::from_le(b)) << ((n - 4) * 8)
                } else if n >= 2 {
                    let (a, b) = (p.cast::<u16>().read_unaligned(), p.add(n - 2).cast::<u16>().read_unaligned());
                    u64::from(u16::from_le(a)) | u64::from(u16::from_le(b)) << ((n - 2) * 8)
                } else {
                    u64::from(*p)
                }
            };
            let mut found = equal_bytes(w, pattern) & ((1u64 << (left * 8)) - 1);
            while found != 0 {
                let at = i + found.trailing_zeros() as usize / 8;
                if !piece(done, at) {
                    return;
                }
                done = at + 1;
                found &= found - 1;
            }
        }
    } else if !needle.is_empty() {
        let mut from = 0;
        loop {
            let at = find_long(hay, needle, from);
            if at < 0 {
                break;
            }
            if !piece(done, at as usize) {
                return;
            }
            from = at as usize + needle.len();
            done = from;
        }
    }
    piece(done, n);
}

/// Where `needle`, of two bytes or more, first starts in `hay` at or after
/// `from`, or -1. Kept out of line: the one-byte search is the usual one.
#[inline(never)]
fn find_long(hay: &[u8], needle: &[u8], from: usize) -> i64 {
    search::find(hay, needle, from).map_or(-1, |at| at as i64)
}

/// 1 when the bytes of `s` from `at` start with those of `part`, otherwise
/// 0, also where `s` has not so many.
///
/// # Safety
/// Both must point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_has_at(s: *const Str, part: *const Str, at: i64) -> i64 {
    // SAFETY: guaranteed by the caller.
    let (s, part) = unsafe { ((*s).bytes(), (*part).bytes()) };
    let from = usize::try_from(at).ok().and_then(|at| s.get(at..));
    i64::from(from.is_some_and(|s| s.starts_with(part)))
}

/// How many times `s` holds `needle`, each search starting after the last
/// one found: one less than the pieces `split` makes.
///
/// # Safety
/// Both must point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_cuts(s: *const Str, needle: *const Str) -> i64 {
    // SAFETY: guaranteed by the caller.
    let (hay, needle) = unsafe { ((*s).bytes(), (*needle).bytes()) };
    cuts(hay, needle) as i64
}

/// How many bytes of `hay` are `byte`.
fn count_byte(hay: &[u8], byte: u8) -> usize {
    const ONES: u64 = 0x0101_0101_0101_0101;
    let pattern = ONES * u64::from(byte);
    let n = hay.len();
    let mut total = 0;
    let mut i = 0;
    while i < n {
        // Eight counters of a byte each, summed into one before that one
        // could pass 255: after 31 words.
        let mut counts = 0u64;
        let until = n.min(i + 31 * 8);
        while i + 8 <= until {
            // SAFETY: eight bytes from `i` are within `hay`.
            let w = unsafe { hay.as_ptr().add(i).cast::<u64>().read_unaligned() };
            counts += equal_bytes(w, pattern) >> 7;
            i += 8;
        }
        if i < until {
            let mut last = [!byte; 8];
            // SAFETY: the bytes left are fewer than eight.
            unsafe { copy_short(last.as_mut_ptr(), hay.as_ptr().add(i), until - i) };
            counts += equal_bytes(u64::from_ne_bytes(last), pattern) >> 7;
            i = until;
        }
        total += (counts.wrapping_mul(ONES) >> 56) as usize;
    }
    total
}

/// How many times `hay` holds `needle`, which is not empty.
#[inline]
fn cuts(hay: &[u8], needle: &[u8]) -> usize {
    if let [byte] = *needle {
        return count_byte(hay, byte);
    }
    let mut pieces = 0;
    each_piece(hay, needle, |_, _| {
        pieces += 1;
        true
    });
    pieces - 1
}

/// Add the pieces of `s` between each `needle` to the list block `block`,
/// which holds the first ones already or none, as far as it has room; how
/// many pieces there are (`String.split`, 17.4). The ones it holds are not
/// looked for again, so a text of few pieces is gone through once.
///
/// # Safety
/// `block` must be null or a list block of strings that nothing else
/// uses; the other two must point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_split_into(block: *mut u8, s: *const Str, needle: *const Str) -> i64 {
    if block.is_null() {
        return 0;
    }
    // SAFETY: guaranteed by the caller: a count at 16, the room at 24,
    // then the strings, of which those below the count are in use. Each
    // piece lies within the text.
    unsafe {
        let (hay, needle) = ((*s).bytes(), (*needle).bytes());
        let mut n = *(block.add(16) as *const i64) as usize;
        let room = *(block.add(24) as *const i64) as usize;
        let items = block.add(32) as *mut Str;
        // Where the next piece starts: each one before it and what parts
        // them.
        let mut done = 0;
        for i in 0..n {
            done += (*items.add(i)).len + needle.len();
        }
        let Some(rest) = hay.get(done..) else {
            return n as i64;
        };
        let mut left = None;
        each_piece(rest, needle, |start, end| {
            if n == room {
                left = Some(start);
                return false;
            }
            put(items.add(n), Str::piece(rest, start, end - start));
            n += 1;
            true
        });
        *(block.add(16) as *mut i64) = n as i64;
        let more = left.map_or(0, |start| cuts(&rest[start..], needle) + 1);
        (n + more) as i64
    }
}

/// Where `needle` first starts in `s` at or after byte `from`, or -1.
///
/// # Safety
/// Both must point to valid strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_find(s: *const Str, needle: *const Str, from: i64) -> i64 {
    // SAFETY: guaranteed by the caller.
    let (hay, needle) = unsafe { ((*s).bytes(), (*needle).bytes()) };
    let from = from.max(0) as usize;
    if from > hay.len() {
        return -1;
    }
    if needle.is_empty() {
        return from as i64;
    }
    search::find(hay, needle, from).map_or(-1, |at| at as i64)
}

/// Whether changing the case of `s` needs the Unicode tables: 0 when a
/// byte is not ASCII, 1 when all are and upper-casing (`which` 0) or
/// lower-casing changes a letter, 2 when all are and none changes.
///
/// # Safety
/// `s` must point to a valid string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_ascii_state(s: *const Str, which: i64) -> i64 {
    // SAFETY: guaranteed by the caller.
    let s = unsafe { &*s };
    if !(0..16).contains(&which) {
        // SAFETY: guaranteed by the caller.
        return run_end(unsafe { s.bytes() }, which);
    }
    // One pass, eight bytes at a time: every byte's top bit, and whether
    // a letter of the case to change is among them.
    let first = if which == 0 { b'a' } else { b'A' };
    let (mut all, mut changes) = (0u64, 0u64);
    let mut see = |_, w| {
        all |= w;
        changes |= letters(w, first);
    };
    if s.inline() {
        see(0, s.word());
    } else {
        // SAFETY: guaranteed by the caller.
        each_word(unsafe { s.bytes() }, see);
    }
    if all & TOPS != 0 {
        0
    } else if changes != 0 {
        1
    } else {
        2
    }
}

/// Where the run of bytes that `which` names ends: from 16 on, of those
/// from 0x20 to 0x7E, from byte `which - 16` on; below zero, of those of an
/// HTTP token, from byte `-1 - which` on.
fn run_end(t: &[u8], which: i64) -> i64 {
    if which < 0 {
        let from = ((-1 - which) as usize).min(t.len());
        return (from + t[from..].iter().position(|b| !TOKEN[*b as usize]).unwrap_or(t.len() - from)) as i64;
    }
    let from = ((which - 16) as usize).min(t.len());
    let mut at = from;
    let (words, _) = t[from..].as_chunks::<8>();
    for w in words {
        // The top bit of a byte below 0x20, or above 0x7E; what a byte
        // borrows or carries reaches only those after it.
        let w = u64::from_le_bytes(*w);
        let other = (w.wrapping_sub(0x2020_2020_2020_2020) | w.wrapping_add(0x0101_0101_0101_0101) | w) & TOPS;
        if other != 0 {
            return at as i64 + i64::from(other.trailing_zeros() / 8);
        }
        at += 8;
    }
    while at < t.len() && (0x20..0x7F).contains(&t[at]) {
        at += 1;
    }
    at as i64
}

/// The bytes of a token (RFC 9110, 5.6.2).
static TOKEN: [bool; 256] = {
    let mut is = [false; 256];
    let mut b = 0;
    while b < 128 {
        is[b] = (b as u8).is_ascii_alphanumeric();
        b += 1;
    }
    let marks = b"!#$%&'*+-.^_`|~";
    let mut i = 0;
    while i < marks.len() {
        is[marks[i] as usize] = true;
        i += 1;
    }
    is
};

/// The top bit of each byte of a word.
const TOPS: u64 = 0x8080_8080_8080_8080;

/// The top bit of each byte of `w` that is one of the 26 letters from
/// `first`, when every byte of `w` is ASCII.
#[inline(always)]
fn letters(w: u64, first: u8) -> u64 {
    const ONES: u64 = 0x0101_0101_0101_0101;
    // Adding to an ASCII byte never carries into the next one: the top
    // bit says whether the byte reached the bound.
    let from = w.wrapping_add(ONES * u64::from(0x80 - first));
    let past = w.wrapping_add(ONES * u64::from(0x80 - first - 26));
    from & !past & TOPS
}

/// `bytes` as words of eight bytes, each given with where it starts. The
/// last words may overlap the ones before, and words of a text shorter
/// than eight bytes repeat some of its bytes or end in zeros.
#[inline(always)]
fn each_word(bytes: &[u8], mut f: impl FnMut(usize, u64)) {
    let n = bytes.len();
    let p = bytes.as_ptr();
    // SAFETY: every read is within the `n` bytes.
    unsafe {
        if n >= 8 {
            let mut i = 0;
            while i + 8 <= n {
                f(i, p.add(i).cast::<u64>().read_unaligned());
                i += 8;
            }
            if i < n {
                f(n - 8, p.add(n - 8).cast::<u64>().read_unaligned());
            }
        } else if n >= 4 {
            f(0, u64::from(p.cast::<u32>().read_unaligned()));
            f(n - 4, u64::from(p.add(n - 4).cast::<u32>().read_unaligned()));
        } else if n >= 2 {
            f(0, u64::from(p.cast::<u16>().read_unaligned()));
            f(n - 2, u64::from(p.add(n - 2).cast::<u16>().read_unaligned()));
        } else if n == 1 {
            f(0, u64::from(*p));
        }
    }
}

/// `s`, which is all ASCII, with its letters upper-cased (`which` 0) or
/// lower-cased, as a new string.
///
/// # Safety
/// `s` must point to a valid string and `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_ascii_case(out: *mut Str, s: *const Str, which: i64) {
    let first = if which == 0 { b'a' } else { b'A' };
    // SAFETY: guaranteed by the caller.
    let s = unsafe { &*s };
    if s.inline() {
        let w = s.word();
        put(out, Str { ptr: (w ^ (letters(w, first) >> 2)) as usize as *const u8, len: s.len });
        return;
    }
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { s.bytes() };
    let s = new_str(bytes.len(), |buf| {
        let n = buf.len();
        let to = buf.as_mut_ptr();
        each_word(bytes, |at, w| {
            // The two cases of an ASCII letter differ in one bit. A word
            // is as wide as the bytes it was read from: 8, 4, 2 or 1.
            let w = w ^ (letters(w, first) >> 2);
            // SAFETY: the write covers the bytes the word was read from,
            // within the `n` bytes of the new string.
            unsafe {
                if n >= 8 {
                    to.add(at).cast::<u64>().write_unaligned(w);
                } else if n >= 4 {
                    to.add(at).cast::<u32>().write_unaligned(w as u32);
                } else if n >= 2 {
                    to.add(at).cast::<u16>().write_unaligned(w as u16);
                } else {
                    *to = w as u8;
                }
            }
        });
    });
    // SAFETY: guaranteed by the caller.
    put(out, s);
}

/// A new string of `count` bytes at `bytes`, which are UTF-8.
///
/// # Safety
/// `bytes` must point to `count` readable bytes (or `count` be 0), and
/// `out` to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_from_bytes(out: *mut Str, bytes: *const u8, count: i64) {
    let n = count.max(0) as usize;
    let s = new_str(n, |buf| {
        // SAFETY: guaranteed by the caller.
        buf.copy_from_slice(unsafe { core::slice::from_raw_parts(bytes, n) })
    });
    // SAFETY: guaranteed by the caller.
    put(out, s);
}

/// The nearest `f64` to the float literal in `s`, which the caller
/// checked; NaN if it is not one.
///
/// # Safety
/// `s` must point to a valid string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_str_to_f64(s: *const Str) -> f64 {
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { (*s).bytes() };
    core::str::from_utf8(bytes).ok().and_then(|t| t.parse::<f64>().ok()).unwrap_or(f64::NAN)
}

/// Copy `count` bytes that do not overlap.
///
/// # Safety
/// Both must point to `count` bytes, readable and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_copy_bytes(to: *mut u8, from: *const u8, count: i64) {
    if count > 0 {
        // SAFETY: guaranteed by the caller. Usually a few bytes (a word
        // appended to a text), which need no call.
        unsafe { copy_short(to, from, count as usize) };
    }
}

/// Whether a byte of the word `w` is one a JSON string escapes: `"`, `\`
/// or below a space. The lowest byte marked is the first such one.
#[inline(always)]
fn escaped_bytes(w: u64) -> u64 {
    const ONES: u64 = 0x0101_0101_0101_0101;
    let (quote, slash) = (w ^ (ONES * 0x22), w ^ (ONES * 0x5C));
    let zero = |x: u64| x.wrapping_sub(ONES) & !x;
    (zero(quote) | zero(slash) | (w.wrapping_sub(ONES * 0x20) & !w)) & (ONES * 0x80)
}

/// The bytes of a word after which `quote_bytes` stops, copied: how many
/// come before the first one that is escaped.
///
/// # Safety
/// `from` has `n` readable bytes and `to` `n` writable ones, apart.
#[inline(always)]
unsafe fn copy_plain(to: *mut u8, from: *const u8, n: usize) -> usize {
    let mut at = 0;
    // SAFETY: each read and write stays within the `n` bytes.
    unsafe {
        #[cfg(all(target_arch = "x86_64", not(miri)))]
        while at + 16 <= n {
            use core::arch::x86_64::{
                _mm_cmpeq_epi8, _mm_loadu_si128, _mm_min_epu8, _mm_movemask_epi8, _mm_or_si128, _mm_set1_epi8,
                _mm_storeu_si128,
            };
            let v = _mm_loadu_si128(from.add(at).cast());
            _mm_storeu_si128(to.add(at).cast(), v);
            let quote = _mm_cmpeq_epi8(v, _mm_set1_epi8(0x22));
            let slash = _mm_cmpeq_epi8(v, _mm_set1_epi8(0x5C));
            let low = _mm_cmpeq_epi8(_mm_min_epu8(v, _mm_set1_epi8(0x1F)), v);
            let marks = _mm_movemask_epi8(_mm_or_si128(_mm_or_si128(quote, slash), low));
            if marks != 0 {
                return at + marks.trailing_zeros() as usize;
            }
            at += 16;
        }
        while at + 8 <= n {
            let w = from.add(at).cast::<u64>().read_unaligned();
            to.add(at).cast::<u64>().write_unaligned(w);
            let marks = escaped_bytes(u64::from_le(w));
            if marks != 0 {
                return at + marks.trailing_zeros() as usize / 8;
            }
            at += 8;
        }
        let left = n - at;
        if left == 0 {
            return n;
        }
        // Fewer than eight, in one word above spaces.
        copy_short(to.add(at), from.add(at), left);
        let rest = from.add(at);
        let w = if left >= 4 {
            let (a, b) = (rest.cast::<u32>().read_unaligned(), rest.add(left - 4).cast::<u32>().read_unaligned());
            u64::from(u32::from_le(a)) | u64::from(u32::from_le(b)) << ((left - 4) * 8)
        } else {
            u64::from(*rest)
                | u64::from(*rest.add(left / 2)) << (left / 2 * 8)
                | u64::from(*rest.add(left - 1)) << ((left - 1) * 8)
        };
        let marks = escaped_bytes(w | 0x2020_2020_2020_2020 << (left * 8));
        if marks != 0 { at + marks.trailing_zeros() as usize / 8 } else { n }
    }
}

/// A `"` at `to`, then the `count` bytes at `from` before the first one a
/// JSON string escapes, and a `"` after them when there is none: how many
/// bytes that is, `count + 2` when none is escaped.
///
/// # Safety
/// `from` must point to `count` readable bytes and `to` to `count + 2`
/// writable ones, apart.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_quote_bytes(to: *mut u8, from: *const u8, count: i64) -> i64 {
    let n = count.max(0) as usize;
    // SAFETY: guaranteed by the caller.
    unsafe {
        *to = b'"';
        let plain = copy_plain(to.add(1), from, n);
        if plain < n {
            return plain as i64 + 1;
        }
        *to.add(n + 1) = b'"';
    }
    count + 2
}

/// The decimal digits of `v` at `to`, and how many bytes they are.
///
/// # Safety
/// `to` must point to 20 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_int_bytes(to: *mut u8, v: i64) -> i64 {
    // SAFETY: guaranteed by the caller.
    unsafe { int_at(to, v) as i64 }
}

/// Turn `count` bytes round by `by`: the last ones go to the start, or the
/// first ones to the end where `by` is below 0 (`List.insert`,
/// `List.removeAt`).
///
/// # Safety
/// `at` must point to `count` bytes, readable and writable, and `by` be at
/// most as far as they reach.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_turn_bytes(at: *mut u8, count: i64, by: i64) {
    if count > 0 {
        // SAFETY: guaranteed by the caller.
        let bytes = unsafe { core::slice::from_raw_parts_mut(at, count as usize) };
        let k = by.unsigned_abs() as usize;
        if by < 0 { bytes.rotate_left(k) } else { bytes.rotate_right(k) }
    }
}

/// `a % b` on floats: the remainder of truncated division.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_rem_f64(a: f64, b: f64) -> f64 {
    a % b
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_rem_f32(a: f32, b: f32) -> f32 {
    a % b
}

/// The stack trace of a failure (chapter 20.4), from the table the
/// compiler emits; see `dovy_codegen_cranelift::trace` for its layout.
mod trace {
    unsafe extern "C" {
        /// The trace tables of the program's objects, one per backend that
        /// compiled part of it (mixed builds, chapter 21.8), then null.
        static dovy_trace_tables: [*const u8; 1];
    }

    const HEADER: usize = 32;
    const FUNCTION: usize = 40;
    const FILE: usize = 8;
    const ROW: usize = 16;
    const INLINE: usize = 16;
    const END: usize = 16;
    /// Frames printed; deeper stacks end with a count of the rest.
    const MAX_FRAMES: usize = 64;
    /// Frames printed for a stack overflow, whose frames repeat.
    const OVERFLOW_FRAMES: usize = 16;

    /// One object's table. The first of a program or a library has an entry
    /// for each of its functions, in order, with an address only when its
    /// object holds the code; another may have only those whose code it
    /// holds and those inlined there, so an entry's number is the table's own.
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Table(*const u8);

    /// The tables, in order.
    fn tables() -> impl Iterator<Item = Table> {
        let first = &raw const dovy_trace_tables;
        let first = first.cast::<*const u8>();
        of(first).chain(live())
    }

    /// The tables of a list that ends with null.
    fn of(first: *const *const u8) -> impl Iterator<Item = Table> {
        (0..)
            // SAFETY: the list ends with null, and the walk stops there.
            .map(move |i| unsafe { *first.add(i) })
            .take_while(|t| !t.is_null())
            .map(Table)
    }

    /// The tables of the libraries a live session loaded.
    fn live() -> impl Iterator<Item = Table> {
        let mut at = crate::live::tables();
        core::iter::from_fn(move || {
            if at.is_null() {
                return None;
            }
            // SAFETY: a list entry, never freed.
            let t = unsafe { &*at };
            at = t.next;
            Some(of(t.list))
        })
        .flatten()
    }

    /// The first table, which names the program's functions and files.
    fn first() -> Table {
        tables().next().expect("the program has a trace table")
    }

    impl Table {
        /// The first table of the list this one is in, which has every
        /// function's entry: the program's, or a live session's library's.
        fn leader(self) -> Table {
            let mut at = crate::live::tables();
            while !at.is_null() {
                // SAFETY: a list entry, never freed.
                let t = unsafe { &*at };
                if of(t.list).any(|o| o == self) {
                    return of(t.list).next().unwrap_or(self);
                }
                at = t.next;
            }
            first()
        }

        fn u32_at(self, off: usize) -> usize {
            // SAFETY: the compiler emits tables that hold every offset read here.
            u32::from_le_bytes(unsafe { self.0.add(off).cast::<[u8; 4]>().read_unaligned() }) as usize
        }

        fn u64_at(self, off: usize) -> usize {
            // SAFETY: as above.
            u64::from_ne_bytes(unsafe { self.0.add(off).cast::<[u8; 8]>().read_unaligned() }) as usize
        }

        /// Where the code of entry `f` starts, 0 when another object holds
        /// it: the entry's address, or its distance from the entry itself
        /// when the last word says so.
        fn start_of(self, f: usize) -> usize {
            let at = HEADER + f * FUNCTION;
            let start = self.u64_at(at);
            if start != 0 && self.u32_at(at + 36) != 0 { (self.0 as usize + at).wrapping_add(start) } else { start }
        }

        /// Call `f` with where the first and the last piece of code of each
        /// section start and end, which an ELF object of the LLVM backend
        /// has just before its table (`dovy_codegen_cranelift::trace`);
        /// false when this table has none.
        fn ends(self, f: &mut dyn FnMut(usize, usize)) -> bool {
            let count = if self.u32_at(28) & 15 == 2 { self.u32_at(20) } else { 0 };
            for i in 1..=count {
                let at = self.0.wrapping_sub(i * END);
                // SAFETY: the compiler wrote `count` of them before the table.
                let (start, size, near) = unsafe {
                    (
                        at.cast::<usize>().read_unaligned(),
                        at.add(8).cast::<u32>().read(),
                        at.add(12).cast::<u32>().read(),
                    )
                };
                let start = if near != 0 { (at as usize).wrapping_add(start) } else { start };
                f(start, size as usize);
            }
            count != 0
        }

        fn bytes(self, off: usize, len: usize) -> &'static [u8] {
            // SAFETY: as above; the table lives as long as the program.
            unsafe { core::slice::from_raw_parts(self.0.add(self.u32_at(16) + off), len) }
        }

        /// The name of entry `f`, empty for glue: also for a drop function,
        /// whose name ([`Table::name_from`]) no trace shows.
        fn function_name(self, f: usize) -> &'static [u8] {
            let name = self.any_name(f);
            if name.starts_with(b"drop ") { b"" } else { name }
        }

        fn any_name(self, f: usize) -> &'static [u8] {
            let at = HEADER + f * FUNCTION;
            self.bytes(self.u32_at(at + 12), self.u32_at(at + 16))
        }

        fn file_name(self, file: usize) -> &'static [u8] {
            let at = self.u32_at(8) + file * FILE;
            self.bytes(self.u32_at(at), self.u32_at(at + 4))
        }

        /// The function of this table whose code holds `pc`, and where its
        /// code starts.
        fn function_at(self, pc: usize) -> Option<(usize, usize)> {
            for f in 0..self.u32_at(0) {
                let at = HEADER + f * FUNCTION;
                let start = self.start_of(f);
                if start != 0 && pc >= start && pc < start + self.u32_at(at + 8) {
                    return Some((f, start));
                }
            }
            None
        }

        /// The name of the function that starts at `start`, empty for none.
        fn name_from(self, start: usize) -> &'static [u8] {
            (0..self.u32_at(0)).find(|f| self.start_of(*f) == start).map_or(b"", |f| self.any_name(f))
        }

        /// Whether entry `f` is code LLVM split off its function as cold
        /// (`f.cold.1`): it runs in a frame of its own, called from that
        /// function, at the place it stands for.
        fn is_cold(self, f: usize) -> bool {
            self.u32_at(HEADER + f * FUNCTION + 28) != 0
        }

        /// An inlined frame: its function, where its caller called it (file
        /// and line), and its caller's inlined frame (0: the function itself).
        fn inlined(self, k: usize) -> (usize, usize, usize, usize) {
            let at = self.u32_at(24) + (k - 1) * INLINE;
            (self.u32_at(at), self.u32_at(at + 4), self.u32_at(at + 8), self.u32_at(at + 12))
        }
    }

    /// The name of the function whose code starts at `start`, empty when
    /// no table names it.
    pub fn name_of(start: usize) -> &'static [u8] {
        tables().map(|t| t.name_from(start)).find(|n| !n.is_empty()).unwrap_or(b"")
    }

    /// Whether an option of the command line that may give a secret
    /// (`dovy_mir::Program::hidden`) is one that `f` knows.
    pub fn any_hidden(f: &mut dyn FnMut(&[u8]) -> bool) -> bool {
        let t = first();
        (0..t.u32_at(4)).any(|i| t.file_name(i).strip_prefix(b"<hidden>").is_some_and(&mut *f))
    }

    /// How the objects were built (`dovy_codegen::built`): a bit for each
    /// backend that made one, and bit 0 when all are release builds'. A dev
    /// build may hold a part compiled as a release build's (`@Optimize`).
    pub fn built() -> usize {
        let backends = tables().map(|t| 1 << (t.u32_at(28) & 15)).fold(0, |all, b| all | b);
        backends & !1 | usize::from(tables().all(|t| t.u32_at(28) & 16 != 0))
    }

    /// What `[profile] flight-recorder` says (`dovy_codegen::recorder`),
    /// the same in every object; 0 for the usual settings.
    pub fn recorder() -> usize {
        tables().map(|t| t.u32_at(28) >> 8).fold(0, |all, s| all | s)
    }

    /// The addresses Dovy code lies between, as [`find_code`] left them;
    /// zeros before.
    static CODE: [core::sync::atomic::AtomicUsize; 2] = [const { core::sync::atomic::AtomicUsize::new(0) }; 2];

    /// The lowest address of Dovy code and the highest: what lies between
    /// may also be the runtime's or C's. Safe in a signal handler. Found
    /// when it is first asked for, since that reads every table: a program
    /// whose stacks nobody walks leaves them on the disk.
    pub fn code() -> (usize, usize) {
        use core::sync::atomic::Ordering::{Acquire, Relaxed};
        if CODE[1].load(Acquire) == 0 {
            find_code();
        }
        (CODE[0].load(Relaxed), CODE[1].load(Relaxed))
    }

    /// Find what [`code`] answers, again when libraries were loaded since.
    pub fn find_code() {
        let (mut low, mut high) = (usize::MAX, 0);
        for t in tables() {
            let mut reach = |start: usize, size: usize| {
                if start != 0 {
                    low = low.min(start);
                    high = high.max(start + size);
                }
            };
            // The ends of each section of the code, when the table says
            // them, next to its header, which the start of the program has
            // read already; else every entry.
            if !t.ends(&mut reach) {
                for f in 0..t.u32_at(0) {
                    reach(t.start_of(f), t.u32_at(HEADER + f * FUNCTION + 8));
                }
            }
        }
        CODE[0].store(low, core::sync::atomic::Ordering::Relaxed);
        CODE[1].store(high, core::sync::atomic::Ordering::Release);
    }

    /// Call `f` with the name, file and line of each frame at the return
    /// address `ret`, the inlined ones first; false when it is not in Dovy
    /// code. Glue, such as the start of a task, has an empty name.
    pub fn frames_at(ret: usize, f: &mut dyn FnMut(&[u8], &[u8], usize)) -> bool {
        let Some((t, function, mut file, mut line, mut k)) = lookup(ret) else { return false };
        while k != 0 {
            let (inner, at_file, at_line, parent) = t.inlined(k);
            f(t.function_name(inner), t.file_name(file), line);
            (file, line, k) = (at_file, at_line, parent);
        }
        f(t.function_name(function), t.file_name(file), line);
        true
    }

    /// Where a return address is: its table, its function, and the row its
    /// code comes from: file, line, and inlined frame (0 for none).
    fn lookup(ret: usize) -> Option<(Table, usize, usize, usize, usize)> {
        let pc = ret.checked_sub(1)?;
        let (t, (f, start)) = tables().find_map(|t| Some((t, t.function_at(pc)?)))?;
        let at = HEADER + f * FUNCTION;
        let (first, count) = (t.u32_at(at + 20), t.u32_at(at + 24));
        let mut found = None;
        for r in first..first + count {
            let row = t.u32_at(12) + r * ROW;
            if start + t.u32_at(row) > pc {
                break;
            }
            found = Some((t.u32_at(row + 4), t.u32_at(row + 8), t.u32_at(row + 12)));
        }
        let (file, line, inline) = found?;
        Some((t, f, file, line, inline))
    }

    /// The file name of the prelude (`dovy_hir::PRELUDE`).
    const PRELUDE: &[u8] = b"<prelude>";

    #[derive(Clone, Copy)]
    struct Frame {
        /// The table naming the function, and its entry there.
        table: Table,
        function: usize,
        /// `None` for the failing frame, whose position is the failure's site.
        at: Option<(usize, usize)>,
    }

    impl Frame {
        fn name(&self) -> &'static [u8] {
            self.table.function_name(self.function)
        }
    }

    struct Frames {
        list: [Frame; MAX_FRAMES],
        count: usize,
        more: usize,
    }

    impl Frames {
        fn push(&mut self, f: Frame) {
            if self.count < MAX_FRAMES {
                self.list[self.count] = f;
                self.count += 1;
            } else {
                self.more += 1;
            }
        }

        /// The callers of inlined frame `k` of table `t`, up to the
        /// function `f` its code is part of.
        fn callers(&mut self, t: Table, f: usize, mut k: usize) {
            while k != 0 {
                let (_, file, line, parent) = t.inlined(k);
                let function = if parent == 0 { f } else { t.inlined(parent).0 };
                self.push(Frame { table: t, function, at: Some((file, line)) });
                k = parent;
            }
        }
    }

    /// Write `at function file:line` for each frame of the failing fiber,
    /// starting with the frame of `function` whose frame pointer is `fp`.
    /// `pc`, when not 0, is where the failing code returns to, which names
    /// the functions inlined there.
    pub fn print(site: &[u8], pc: usize, fp: usize, function: usize, out: &mut dyn FnMut(&[u8])) {
        // A session's libraries number their functions apart: the failing
        // one is of the library that called it.
        let named = if crate::live::tables().is_null() || fp == 0 {
            None
        } else {
            caller(pc, fp).and_then(|(_, ret)| lookup(ret)).map(|l| l.0.leader())
        };
        let first = named.unwrap_or_else(first);
        let blank = Frame { table: first, function, at: None };
        let mut frames = Frames { list: [blank; MAX_FRAMES], count: 1, more: 0 };
        // A frame in a cold part is followed by its function's frame at
        // the same place: that one is left out.
        let mut skip = false;
        if let Some((t, f, _, _, inline)) = lookup(pc) {
            frames.callers(t, f, inline);
            skip = t.is_cold(f);
        }
        write(site, frames, skip, pc, fp, MAX_FRAMES, out)
    }

    /// The trace of code stopped at `pc`, in the middle of a function,
    /// with the frame pointer `fp`: a stack overflow. The frame at `pc` is
    /// named when `pc` is in Dovy code; when the function there had not
    /// set its frame up yet, its caller is missing from the trace.
    pub fn print_interrupted(pc: usize, fp: usize, out: &mut dyn FnMut(&[u8])) {
        let blank = Frame { table: first(), function: 0, at: None };
        let mut frames = Frames { list: [blank; MAX_FRAMES], count: 0, more: 0 };
        let mut skip = false;
        if let Some((t, f, file, line, inline)) = lookup(pc + 1) {
            let innermost = if inline == 0 { f } else { t.inlined(inline).0 };
            frames.push(Frame { table: t, function: innermost, at: Some((file, line)) });
            frames.callers(t, f, inline);
            skip = t.is_cold(f);
        }
        write(b"", frames, skip, pc, fp, OVERFLOW_FRAMES, out)
    }

    /// The system's unwinder, which every image's unwind information
    /// serves.
    #[cfg(windows)]
    mod win {
        use core::ffi::c_void;
        unsafe extern "system" {
            pub fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, history: *mut c_void) -> *mut u32;
            pub fn RtlVirtualUnwind(
                kind: u32,
                base: u64,
                pc: u64,
                entry: *mut u32,
                context: *mut u8,
                handler_data: *mut *mut c_void,
                establisher: *mut u64,
                pointers: *mut c_void,
            ) -> *mut c_void;
            pub fn RtlCaptureContext(context: *mut u8);
        }
        /// `CONTEXT`, 16-aligned, and where it holds the frame pointer (`rbp`,
        /// `x29`), the stack pointer and the program counter.
        #[repr(C, align(16))]
        pub struct Context(pub [u8; SIZE]);
        #[cfg(target_arch = "x86_64")]
        const SIZE: usize = 1232;
        #[cfg(target_arch = "x86_64")]
        const PLACES: [usize; 3] = [0xA0, 0x98, 0xF8];
        #[cfg(target_arch = "aarch64")]
        const SIZE: usize = 912;
        #[cfg(target_arch = "aarch64")]
        const PLACES: [usize; 3] = [0xF0, 0x100, 0x108];

        /// The end of the stack this thread runs on, a fiber's or its own,
        /// from the thread's information block.
        fn stack_end() -> usize {
            let v: usize;
            // SAFETY: a field of that block, which `fiber::arch::switch`
            // keeps for each fiber.
            unsafe {
                #[cfg(target_arch = "x86_64")]
                core::arch::asm!("mov {}, gs:[0x08]", out(reg) v, options(nostack, readonly, preserves_flags));
                #[cfg(target_arch = "aarch64")]
                core::arch::asm!("ldr {}, [x18, #0x08]", out(reg) v, options(nostack, readonly, preserves_flags));
            }
            v
        }

        /// Call `f` with each return address of the running code, innermost
        /// first, until it says to stop or the stack ends.
        pub fn each_caller(f: &mut dyn FnMut(usize) -> bool) {
            /// No stack that is asked for its place is walked further.
            const STEPS: usize = 1024;
            let mut ctx = Context([0; SIZE]);
            // SAFETY: the context is writable, and aligned as asked.
            unsafe { RtlCaptureContext(ctx.0.as_mut_ptr()) };
            let get = |ctx: &Context, i: usize| {
                let at = PLACES[i];
                u64::from_le_bytes(ctx.0[at..at + 8].try_into().unwrap_or([0; 8])) as usize
            };
            let high = stack_end();
            for _ in 0..STEPS {
                let (fp, sp, pc) = (get(&ctx, 0), get(&ctx, 1), get(&ctx, 2));
                let mut base = 0u64;
                // SAFETY: a lookup in the loaded images' tables.
                let entry = unsafe { RtlLookupFunctionEntry(pc as u64, &mut base, core::ptr::null_mut()) };
                if entry.is_null() {
                    // A Dovy function without unwind information keeps a
                    // frame record at its frame pointer. Other code without
                    // any starts a fiber: nothing called it.
                    let fits = fp >= sp && fp.is_multiple_of(8) && fp.checked_add(16).is_some_and(|end| end <= high);
                    if !fits || !super::is_dovy(pc) {
                        return;
                    }
                    // SAFETY: two words of this stack.
                    let (up, ret) = unsafe { (*(fp as *const usize), *(fp as *const usize).add(1)) };
                    for (at, v) in PLACES.into_iter().zip([up, fp + 16, ret]) {
                        ctx.0[at..at + 8].copy_from_slice(&(v as u64).to_le_bytes());
                    }
                } else {
                    let (mut data, mut establisher) = (core::ptr::null_mut(), 0u64);
                    // SAFETY: `entry` is that of the function at `pc`, whose
                    // registers the context holds.
                    unsafe {
                        RtlVirtualUnwind(
                            0,
                            base,
                            pc as u64,
                            entry,
                            ctx.0.as_mut_ptr(),
                            &mut data,
                            &mut establisher,
                            core::ptr::null_mut(),
                        )
                    };
                }
                let (now, ret) = (get(&ctx, 1), get(&ctx, 2));
                // On Arm, a function that saves nothing leaves `sp` as it is.
                if ret == 0 || now < sp || now >= high || (now == sp && ret == pc) || !f(ret) {
                    return;
                }
            }
        }
    }

    /// Whether the return address `ret` is in Dovy code.
    #[cfg(windows)]
    fn is_dovy(ret: usize) -> bool {
        tables().any(|t| t.function_at(ret.wrapping_sub(1)).is_some())
    }

    /// The return addresses in Dovy code of the running stack, innermost
    /// first, into `out` from `from` on; where they end.
    #[cfg(windows)]
    pub fn own_frames(out: &mut [usize], from: usize) -> usize {
        let mut n = from;
        win::each_caller(&mut |ret| {
            if n < out.len() && is_dovy(ret) {
                out[n] = ret;
                n += 1;
            }
            n < out.len()
        });
        n
    }

    /// The frame pointer and return address of the caller of the Dovy
    /// function at `pc` (0 when unknown) whose frame pointer is `fp`.
    /// Compiled Dovy code keeps frame pointers: the caller's frame pointer
    /// is saved at `fp`, the return address just above it.
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    fn caller(_pc: usize, fp: usize) -> Option<(usize, usize)> {
        // SAFETY: `fp` is the frame pointer of a Dovy function, which the
        // compiler laid out as described.
        Some(unsafe { (*(fp as *const usize), *(fp as *const usize).add(1)) })
    }

    /// On x64 Windows, a function's frame pointer register points where
    /// its unwind information says, `FrameOffset` 16-byte units above the
    /// stack pointer after its prologue: the address compiled code passes
    /// as its frame pointer is that stack pointer (`llvm.frameaddress`),
    /// with the saved frame pointer somewhere above. The system unwinds
    /// the frame from there. Code without unwind information (or an
    /// unknown `pc`) is read as a plain frame record, and so is code that
    /// sets its frame register before the rest of its prologue (the native
    /// code generators of both compilers: `push rbp; mov rbp, rsp` first),
    /// whose frame pointer is that register: the system's unwind from it
    /// would undo the later steps from the wrong stack pointer.
    #[cfg(all(windows, target_arch = "x86_64"))]
    fn caller(pc: usize, fp: usize) -> Option<(usize, usize)> {
        use win::{Context, RtlLookupFunctionEntry, RtlVirtualUnwind};
        /// The function holding `pc`, its image, the distance from the
        /// stack pointer after its prologue to its frame register (`rbp`),
        /// when it keeps one, and whether it keeps a frame record at its
        /// frame register (the register is set before the prologue's last
        /// step).
        fn function(pc: usize) -> Option<(*mut u32, u64, Option<usize>, bool)> {
            let mut base = 0u64;
            // SAFETY: a lookup in the loaded images' tables.
            let entry = unsafe { RtlLookupFunctionEntry(pc as u64, &mut base, core::ptr::null_mut()) };
            if entry.is_null() {
                return None;
            }
            // SAFETY: `RUNTIME_FUNCTION` is begin, end and the unwind
            // information's address, image-relative; that information's
            // fourth byte is the frame register (low half, 5 for `rbp`)
            // and its offset in 16-byte units (high half). Its codes
            // follow, last step of the prologue first: the third byte
            // counts them, the low half of a code's second byte is its
            // operation (3 sets the frame register).
            let (frame, codes, last) = unsafe {
                let info = (base as usize + entry.add(2).read() as usize) as *const u8;
                (info.add(3).read(), info.add(2).read(), info.add(5).read() & 15)
            };
            let offset = (frame & 15 == 5).then_some(usize::from(frame >> 4) * 16);
            let record = offset == Some(0) && codes > 0 && last != 3;
            Some((entry, base, offset, record))
        }
        let plain = || {
            // SAFETY: as on the other systems.
            Some(unsafe { (*(fp as *const usize), *(fp as *const usize).add(1)) })
        };
        if pc == 0 {
            return plain();
        }
        // The caller's frame pointer, from its frame register `bp`.
        let from = |bp: usize, ret: usize| match function(ret) {
            Some((_, _, Some(off), false)) => bp.wrapping_sub(off),
            _ => bp,
        };
        let Some((entry, base, offset, record)) = function(pc) else { return plain() };
        if record {
            // SAFETY: as on the other systems.
            let (bp, ret) = unsafe { (*(fp as *const usize), *(fp as *const usize).add(1)) };
            return Some((from(bp, ret), ret));
        }
        let mut ctx = Context([0; 1232]);
        let put = |ctx: &mut Context, at: usize, v: usize| ctx.0[at..at + 8].copy_from_slice(&(v as u64).to_le_bytes());
        put(&mut ctx, 0xF8, pc);
        put(&mut ctx, 0x98, fp);
        put(&mut ctx, 0xA0, fp + offset.unwrap_or(0));
        let (mut data, mut establisher) = (core::ptr::null_mut(), 0u64);
        // SAFETY: `entry` is the function's; the context holds its stack
        // and frame pointers past its prologue.
        unsafe {
            RtlVirtualUnwind(
                0,
                base,
                pc as u64,
                entry,
                ctx.0.as_mut_ptr(),
                &mut data,
                &mut establisher,
                core::ptr::null_mut(),
            )
        };
        let get = |at: usize| u64::from_le_bytes(ctx.0[at..at + 8].try_into().unwrap()) as usize;
        let (ret, sp, bp) = (get(0xF8), get(0x98), get(0xA0));
        // The caller's frame pointer in the same terms: its frame register
        // less its offset, or its stack pointer.
        let next = match function(ret) {
            Some((_, _, Some(off), false)) => bp.wrapping_sub(off),
            Some((_, _, _, true)) => bp,
            _ => sp,
        };
        Some((next, ret))
    }

    /// Add the frames from `fp` up to `frames`, and write the first
    /// `limit` of them.
    fn write(
        site: &[u8],
        mut frames: Frames,
        mut skip: bool,
        pc: usize,
        fp: usize,
        limit: usize,
        out: &mut dyn FnMut(&[u8]),
    ) {
        let blank = Frame { table: first(), function: 0, at: None };
        let mut fp = fp;
        let mut pc = pc;
        while fp != 0 && fp % core::mem::align_of::<usize>() == 0 {
            let Some((next, ret)) = caller(pc, fp) else { break };
            pc = ret;
            let Some((t, f, file, line, inline)) = lookup(ret) else { break };
            if !skip {
                let innermost = if inline == 0 { f } else { t.inlined(inline).0 };
                frames.push(Frame { table: t, function: innermost, at: Some((file, line)) });
                frames.callers(t, f, inline);
            }
            skip = t.is_cold(f);
            if next <= fp {
                break;
            }
            fp = next;
        }
        let (count, more) = (frames.count, frames.more);
        let frames = &frames.list[..count];
        // The prelude's frames are left out: a failure inside it (a list
        // index out of range) is shown where the program called it, and
        // calls through it (`catchFailure`, `List.map`) show only the
        // program's code. So are frames of glue such as the start of a
        // task, which have no name.
        let in_prelude = |f: &Frame| match f.at {
            None => site.starts_with(PRELUDE),
            Some((file, _)) => f.table.file_name(file) == PRELUDE,
        };
        let mut shown = [blank; MAX_FRAMES];
        let mut n = 0;
        for f in frames {
            if !in_prelude(f) && !f.name().is_empty() {
                shown[n] = *f;
                n += 1;
            }
        }
        if n == 0 && count > 0 {
            shown[0] = frames[0];
            n = 1;
        }
        let frames = &shown[..n.min(limit)];
        let more = more + n.saturating_sub(limit);
        let width = frames.iter().map(|f| f.name().len()).max().unwrap_or(0);
        for frame in frames {
            let name = frame.name();
            out(b"  at ");
            out(name);
            for _ in name.len()..width + 2 {
                out(b" ");
            }
            match frame.at {
                None => out(site),
                Some((file, line)) => {
                    out(frame.table.file_name(file));
                    out(b":");
                    let mut digits = [0u8; 20];
                    let mut i = digits.len();
                    let mut n = line;
                    loop {
                        i -= 1;
                        digits[i] = b'0' + (n % 10) as u8;
                        n /= 10;
                        if n == 0 {
                            break;
                        }
                    }
                    out(&digits[i..]);
                }
            }
            out(b"\n");
        }
        if more > 0 {
            out(b"  ... more frames\n");
        }
    }
}

/// Calls nested until the stack is full (chapter 9.6): print the failure
/// with the trace from the code at `pc`, whose frame pointer is `fp`, and
/// end the program. The stack cannot be unwound from here, so nothing
/// catches this failure and no cleanup runs. Called on the fault handler's
/// stack: it allocates nothing and takes no lock.
fn stack_overflow(pc: usize, fp: usize) -> ! {
    let mut text = [0u8; 4096];
    let mut len = 0;
    let mut out = |b: &[u8]| {
        for chunk in b.chunks(text.len()) {
            if len + chunk.len() > text.len() {
                sys::write_stderr(&text[..len]);
                len = 0;
            }
            text[len..len + chunk.len()].copy_from_slice(chunk);
            len += chunk.len();
        }
    };
    out(b"failure: stack overflow\n");
    trace::print_interrupted(pc, fp, &mut out);
    sys::write_stderr(&text[..len]);
    flight::ended();
    sys::exit_now(FAILURE_STATUS)
}

/// Compiled code found its stack nearly full at the start of a function
/// (chapter 9.6), whose frame pointer is `fp`; `pc` is where that
/// function called here.
extern "C" fn stack_full(fp: usize, pc: usize) -> ! {
    stack_overflow(pc.wrapping_sub(2), fp)
}

/// What a function calls when it finds its stack nearly full: it passes
/// its frame pointer, and never gets an answer.
#[cfg(all(target_arch = "x86_64", not(windows)))]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn dovy_rt_stack_overflow(fp: usize) -> ! {
    core::arch::naked_asm!("mov rsi, [rsp]", "jmp {full}", full = sym stack_full)
}

#[cfg(all(target_arch = "aarch64", not(windows)))]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn dovy_rt_stack_overflow(fp: usize) -> ! {
    core::arch::naked_asm!("mov x1, x30", "b {full}", full = sym stack_full)
}

#[cfg(any(windows, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stack_overflow(fp: usize) -> ! {
    stack_overflow(0, fp)
}

/// A crash nothing handled on Windows, the exception `code` at `pc`: what
/// it was and the trace, before the system ends the program. Called from
/// the exception filter: it allocates nothing and takes no lock.
#[cfg(windows)]
pub(crate) fn crashed(code: u32, pc: usize, fp: usize) {
    let what: &[u8] = match code {
        0xC000_0005 => b"an access violation",
        0xC000_001D => b"an illegal instruction",
        0xC000_0094 => b"an integer division by zero",
        0xC000_0409 => b"a stack buffer overrun",
        0xC000_00FD => b"a stack overflow",
        0x8000_0003 => b"a breakpoint",
        _ => b"an exception",
    };
    let mut text = [0u8; 4096];
    let mut len = 0;
    let mut out = |b: &[u8]| {
        for chunk in b.chunks(text.len()) {
            if len + chunk.len() > text.len() {
                sys::write_stderr(&text[..len]);
                len = 0;
            }
            text[len..len + chunk.len()].copy_from_slice(chunk);
            len += chunk.len();
        }
    };
    out(b"failure: the program crashed: ");
    out(what);
    let mut hex = [0u8; 10];
    hex[0] = b'0';
    hex[1] = b'x';
    for i in 0..8 {
        hex[2 + i] = b"0123456789ABCDEF"[((code >> (28 - 4 * i)) & 0xF) as usize];
    }
    out(b" (exception ");
    out(&hex);
    out(b")\n");
    trace::print_interrupted(pc, fp, &mut out);
    sys::write_stderr(&text[..len]);
}

/// A failure of the runtime itself, with no source position.
pub(crate) fn fail_plain(message: &[u8]) -> ! {
    sys::write_stderr(b"failure: ");
    sys::write_stderr(message);
    sys::write_stderr(b"\n");
    sys::exit(FAILURE_STATUS)
}

/// Memory for the runtime's own records, not counted as heap blocks.
fn raw_alloc(size: usize) -> *mut u8 {
    let p = sys::alloc(size);
    if p.is_null() {
        out_of_memory();
    }
    p
}

/// # Safety
/// `p` must come from `raw_alloc` and not be freed yet.
unsafe fn raw_free(p: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { sys::dealloc(p) }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    sys::write_stderr(b"fatal error in the Dovy runtime\n");
    sys::abort()
}

/// The prebuilt `core` library is compiled with unwinding and refers to
/// this symbol from code the runtime never calls. The runtime aborts on
/// panic, so the personality routine is never invoked; this definition
/// only satisfies the linker. MSVC's code unwinds without it, and a Rust
/// crate linked into the program brings its own (chapter 15.4).
#[cfg(not(target_env = "msvc"))]
#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}
