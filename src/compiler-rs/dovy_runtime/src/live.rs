// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A live session (chapter 18.7): one process that loads the cells of a
//! notebook one after another, each a shared library that calls into the
//! runtime of the process.
//!
//! The libraries are compiled apart, so what they share is found by name
//! here: the values a cell keeps for later ones, the cells of the `lazy
//! let`s, and which type informations stand for one class. Their trace
//! tables are listed too, so a failure's stack names their functions. The
//! compiler calls these only in code it lowers for a session; any other
//! program pays one test of a flag, where a type test found no match.

use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use crate::{TypeInfo, fiber, sys};

/// Guards the lists below, held for a walk of one of them.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Whether a library registered a type: type tests then compare classes
/// as `same_class` does.
static TYPES_KNOWN: AtomicBool = AtomicBool::new(false);

struct Guard;

impl Guard {
    fn new() -> Guard {
        fiber::short_lock(&BUSY);
        Guard
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// An entry of a list of names: `value` is what the name stands for. An
/// entry is never freed.
struct Named {
    name: *mut u8,
    len: usize,
    value: *mut u8,
    next: *mut Named,
}

/// The values kept, the cells of the `lazy let`s, and for each class the
/// first type information registered for it. Used with `BUSY` held.
static mut VALUES: *mut Named = null_mut();
static mut GLOBALS: *mut Named = null_mut();
static mut CLASSES: *mut Named = null_mut();

/// # Safety
/// `s` is a C string.
unsafe fn length(s: *const u8) -> usize {
    let mut n = 0;
    // SAFETY: guaranteed by the caller.
    while unsafe { s.add(n).read() } != 0 {
        n += 1;
    }
    n
}

/// The entry of `list` named `name`, added with a null value when there is
/// none.
///
/// # Safety
/// `list` is one of the lists above, `BUSY` is held, `name` is a C string.
unsafe fn entry(list: *mut *mut Named, name: *const u8) -> *mut Named {
    // SAFETY: guaranteed by the caller; entries and their names live for
    // the rest of the program.
    unsafe {
        let len = length(name);
        let wanted = core::slice::from_raw_parts(name, len);
        let mut at = *list;
        while !at.is_null() {
            if (*at).len == len && core::slice::from_raw_parts((*at).name, len) == wanted {
                return at;
            }
            at = (*at).next;
        }
        let copy = sys::alloc(len.max(1));
        core::ptr::copy_nonoverlapping(name, copy, len);
        let made = sys::alloc(size_of::<Named>()).cast::<Named>();
        made.write(Named { name: copy, len, value: null_mut(), next: *list });
        *list = made;
        made
    }
}

/// End the process when its standard input closes, which is how it learns
/// that the kernel is gone, however that one ended. On a thread of its own:
/// a cell that never waits would keep a fiber from ever reading the end.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_live_watch() {
    #[cfg(unix)]
    sys::thread_spawn(
        |_| {
            if sys::input_closed() {
                sys::exit_now(0);
            }
        },
        null_mut(),
    );
}

/// Keep `value` under `name`: the address of memory the caller hands over,
/// or null to forget it. Gives back what the name stood for, or null.
///
/// # Safety
/// `name` is a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_live_put(name: *const u8, value: *mut u8) -> *mut u8 {
    let _held = Guard::new();
    // SAFETY: guaranteed by the caller; `BUSY` is held.
    unsafe { core::mem::replace(&mut (*entry(&raw mut VALUES, name)).value, value) }
}

/// What `dovy_rt_live_put` kept under `name`, or null.
///
/// # Safety
/// `name` is a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_live_get(name: *const u8) -> *mut u8 {
    let _held = Guard::new();
    // SAFETY: guaranteed by the caller; `BUSY` is held.
    unsafe { (*entry(&raw mut VALUES, name)).value }
}

/// The cell of the `lazy let` called `name`, the same one for every
/// library of the session.
///
/// # Safety
/// `name` is a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_live_global(name: *const u8) -> *mut fiber::Once {
    let _held = Guard::new();
    // SAFETY: guaranteed by the caller; `BUSY` is held. Zeroes are a cell
    // never read.
    unsafe {
        let e = entry(&raw mut GLOBALS, name);
        if (*e).value.is_null() {
            let cell = sys::alloc(size_of::<fiber::Once>());
            core::ptr::write_bytes(cell, 0, size_of::<fiber::Once>());
            (*e).value = cell;
        }
        (*e).value.cast()
    }
}

/// The type informations registered, each with the first one of its class:
/// an open-addressed table of `CAPACITY` pairs, a power of two, at most
/// half full. Used with `BUSY` held.
static mut TABLE: *mut (usize, usize) = null_mut();
static mut CAPACITY: usize = 0;
static mut COUNT: usize = 0;

/// The slot of `info` in the table, or the empty one where it goes.
///
/// # Safety
/// `BUSY` is held, and the table has an empty slot.
unsafe fn slot(info: usize) -> *mut (usize, usize) {
    // SAFETY: the index stays below `CAPACITY`.
    unsafe {
        let mut i = (info >> 3).wrapping_mul(0x9E37_79B9) & (CAPACITY - 1);
        loop {
            let at = TABLE.add(i);
            if (*at).0 == info || (*at).0 == 0 {
                return at;
            }
            i = (i + 1) & (CAPACITY - 1);
        }
    }
}

/// `info` describes the class `name`, as may the information of the same
/// name in other libraries of the session.
///
/// # Safety
/// `name` is a C string, and `info` a type information that is never
/// unloaded.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn dovy_rt_live_type(name: *const u8, info: *const TypeInfo) {
    let _held = Guard::new();
    // SAFETY: guaranteed by the caller; `BUSY` is held.
    unsafe {
        let e = entry(&raw mut CLASSES, name);
        if (*e).value.is_null() {
            (*e).value = info.cast_mut().cast();
        }
        if (COUNT + 1) * 2 > CAPACITY {
            let (old, len) = (TABLE, CAPACITY);
            CAPACITY = (len * 2).max(256);
            let bytes = CAPACITY * size_of::<(usize, usize)>();
            TABLE = sys::alloc(bytes).cast();
            core::ptr::write_bytes(TABLE.cast::<u8>(), 0, bytes);
            for i in 0..len {
                let pair = old.add(i).read();
                if pair.0 != 0 {
                    slot(pair.0).write(pair);
                }
            }
            if !old.is_null() {
                sys::dealloc(old.cast());
            }
        }
        let at = slot(info as usize);
        if (*at).0 == 0 {
            COUNT += 1;
        }
        at.write((info as usize, (*e).value as usize));
    }
    TYPES_KNOWN.store(true, Ordering::Release);
}

/// The first information registered for the class `info` describes, or
/// `info` itself outside a session.
pub fn class_of(info: *const TypeInfo) -> *const TypeInfo {
    if !TYPES_KNOWN.load(Ordering::Acquire) {
        return info;
    }
    let _held = Guard::new();
    // SAFETY: `BUSY` is held; the table is not empty once a type is known.
    let pair = unsafe { slot(info as usize).read() };
    if pair.0 == 0 { info } else { pair.1 as *const TypeInfo }
}

/// A method table a library made for a trait its session casts to: that of
/// the type numbered `ty` for the trait type numbered `to`. Never freed.
struct Cast {
    to: usize,
    ty: usize,
    table: *const u8,
    next: *mut Cast,
}

/// Used with `BUSY` held.
static mut CASTS: *mut Cast = null_mut();

/// The entry of `CASTS` for the two numbers, or null.
///
/// # Safety
/// `BUSY` is held.
unsafe fn cast(to: usize, ty: usize) -> *mut Cast {
    // SAFETY: guaranteed by the caller; entries live for the rest of the
    // program.
    unsafe {
        let mut at = CASTS;
        while !at.is_null() && ((*at).to != to || (*at).ty != ty) {
            at = (*at).next;
        }
        at
    }
}

/// `table` is the method table of the type numbered `ty` for the trait
/// type numbered `to`, for the casts of the libraries loaded before, which
/// do not know the type.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_live_cast(to: usize, ty: usize, table: *const u8) {
    let _held = Guard::new();
    // SAFETY: `BUSY` is held, and a new entry is written before it is used.
    unsafe {
        let known = cast(to, ty);
        if known.is_null() {
            let made = sys::alloc(size_of::<Cast>()).cast::<Cast>();
            made.write(Cast { to, ty, table, next: CASTS });
            CASTS = made;
        } else {
            (*known).table = table;
        }
    }
}

/// What `dovy_rt_live_cast` was given for the two numbers, or null.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_live_cast_of(to: usize, ty: usize) -> *const u8 {
    let _held = Guard::new();
    // SAFETY: `BUSY` is held.
    unsafe {
        let known = cast(to, ty);
        if known.is_null() { core::ptr::null() } else { (*known).table }
    }
}

/// A library's list of trace tables (`dovy_trace_tables`), and the next.
pub struct Tables {
    pub list: *const *const u8,
    pub next: *mut Tables,
}

static TABLES: AtomicPtr<Tables> = AtomicPtr::new(null_mut());

/// Read the trace tables of `list`, which ends with null, after the
/// program's own.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_live_tables(list: *const *const u8) {
    let _held = Guard::new();
    let made = sys::alloc(size_of::<Tables>()).cast::<Tables>();
    // SAFETY: the memory is new; only this function, under `BUSY`, writes
    // `TABLES`, which readers walk without it.
    unsafe { made.write(Tables { list, next: TABLES.load(Ordering::Relaxed) }) };
    TABLES.store(made, Ordering::Release);
}

/// The lists `dovy_rt_live_tables` was given, most recent first.
pub fn tables() -> *mut Tables {
    TABLES.load(Ordering::Acquire)
}
