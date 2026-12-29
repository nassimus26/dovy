// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `std/javabridge` needs of the runtime (chapter 15.5): calls that
//! must stay on one thread, since what Java gives for a thread is of use on
//! that thread only, and a fiber may go on on another after any call.

use core::ffi::{c_char, c_int, c_void};
use core::ptr::null_mut;

/// Whether the object at `block` is being destroyed: its last reference
/// went, or the cycle that held it did. Its `close()` asks, to tell this
/// from a call by the program.
///
/// # Safety
/// `block` must point to the header of an object that the caller has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_dying(block: *mut u8) -> bool {
    // SAFETY: guaranteed by the caller.
    unsafe { crate::is_dying(block) }
}

/// The functions that a program calls Java through: those of a library
/// compiled by Native Image take the thread that calls, as `current` gives
/// it, or `attach` for a new one, and those of a JVM find it themselves.
#[repr(C)]
pub struct Table {
    isolate: *mut c_void,
    current: Option<unsafe extern "C" fn(*mut c_void) -> *mut c_void>,
    attach: Option<unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> c_int>,
    call: *const c_void,
    release: *const c_void,
    fetch: *const c_void,
}

/// The thread that runs, as Native Image knows it; null in a JVM.
unsafe fn thread(t: &Table) -> *mut c_void {
    let (Some(current), Some(attach)) = (t.current, t.attach) else { return null_mut() };
    // SAFETY: the functions of the library, and its isolate.
    unsafe {
        let mut at = current(t.isolate);
        if at.is_null() && attach(t.isolate, &mut at) != 0 {
            crate::sys::write_stderr(b"failure: a thread cannot be attached to the program's Java libraries\n");
            crate::sys::exit(crate::FAILURE_STATUS);
        }
        at
    }
}

/// Call the member `a` with the values at `b`, of `c` bytes with room for
/// the answer (`op` 0), let the object `a` go (1), or copy the long answer
/// `a` to `b` (2).
///
/// # Safety
/// `table` must be one that a start below filled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_java(table: *const Table, op: i32, a: i64, b: i64, c: i64) -> i32 {
    use core::mem::transmute as of;
    type P = *const c_void;
    // SAFETY: the table's functions have these types, which `JavaBind.java`
    // gives them.
    unsafe {
        let t = &*table;
        let at = thread(t);
        match (op, at.is_null()) {
            (0, true) => of::<P, unsafe extern "C" fn(i32, i64, i64) -> i32>(t.call)(a as i32, b, c),
            (0, false) => of::<P, unsafe extern "C" fn(P, i32, i64, i64) -> i32>(t.call)(at, a as i32, b, c),
            (1, true) => {
                of::<P, unsafe extern "C" fn(i64)>(t.release)(a);
                0
            }
            (1, false) => {
                of::<P, unsafe extern "C" fn(P, i64)>(t.release)(at, a);
                0
            }
            (_, true) => {
                of::<P, unsafe extern "C" fn(i64, i64)>(t.fetch)(a, b);
                0
            }
            (_, false) => {
                of::<P, unsafe extern "C" fn(P, i64, i64)>(t.fetch)(at, a, b);
                0
            }
        }
    }
}

/// Start a library compiled by Native Image: make its isolate with
/// `create`, and tell it how to call Dovy, with `start`. The status of the
/// library, 0 when it runs.
///
/// # Safety
/// The functions must be the library's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_java_library(
    table: *mut Table,
    create: unsafe extern "C" fn(*mut c_void, *mut *mut c_void, *mut *mut c_void) -> c_int,
    start: unsafe extern "C" fn(*mut c_void, *const c_void),
    back: *const c_void,
) -> i32 {
    let mut at = null_mut();
    // SAFETY: guaranteed by the caller.
    unsafe {
        let status = create(null_mut(), &raw mut (*table).isolate, &mut at);
        if status == 0 {
            start(at, back);
        }
        status
    }
}

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> c_int;
}

static VM: core::sync::atomic::AtomicPtr<c_void> = core::sync::atomic::AtomicPtr::new(null_mut());

/// End the JVM, which waits for the threads it does not call daemons.
extern "C" fn end() {
    type Vm = *mut *const *const c_void;
    let vm: Vm = VM.load(core::sync::atomic::Ordering::Acquire).cast();
    // SAFETY: the JVM that was started, and `DestroyJavaVM` by its place.
    unsafe {
        core::mem::transmute::<*const c_void, unsafe extern "system" fn(Vm) -> i32>(*(*vm).add(3))(vm);
    }
}

#[repr(C)]
struct Options {
    version: i32,
    count: i32,
    options: *const Opt,
    ignore: u8,
}

#[repr(C)]
struct Opt {
    text: *const c_char,
    extra: *mut c_void,
}

/// Start a JVM with `create`, its `JNI_CreateJavaVM`, and the `count` texts
/// at `options` (at most 64), and have the class `dovy.Jvm` fill the table
/// with pointers to its functions. 0 when it runs, JNI's negative status
/// when it does not, 1 when the class failed, which says why on stderr.
///
/// # Safety
/// `create` must be a JVM's, and the texts end with a zero byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_java_vm(
    table: *mut Table,
    create: unsafe extern "system" fn(*mut *mut c_void, *mut *mut c_void, *mut Options) -> i32,
    options: *const *const c_char,
    count: i64,
    back: *const c_void,
) -> i32 {
    type Env = *mut *const *const c_void;
    let mut all = [const { Opt { text: core::ptr::null(), extra: null_mut() } }; 64];
    // SAFETY: guaranteed by the caller; the functions are JNI's, by their
    // places in its table.
    unsafe {
        let n = (count as usize).min(all.len());
        for (i, o) in all[..n].iter_mut().enumerate() {
            o.text = *options.add(i);
        }
        let mut wanted = Options { version: 0x0001_0008, count: n as i32, options: all.as_ptr(), ignore: 0 };
        let (mut vm, mut env) = (null_mut(), null_mut());
        let status = create(&mut vm, &mut env, &mut wanted);
        if status != 0 {
            return status;
        }
        let env: Env = env.cast();
        let jni = |at: usize| *(*env).add(at);
        type P = *const c_void;
        use core::mem::transmute as of;
        let class = of::<P, unsafe extern "system" fn(Env, *const c_char) -> P>(jni(6))(env, c"dovy/Jvm".as_ptr());
        let mut slots = [back as i64, 0, 0, 0, 0];
        if !class.is_null() {
            let method = of::<P, unsafe extern "system" fn(Env, P, *const c_char, *const c_char) -> P>(jni(113))(
                env,
                class,
                c"start".as_ptr(),
                c"(J)V".as_ptr(),
            );
            if !method.is_null() {
                let value = slots.as_mut_ptr() as i64;
                of::<P, unsafe extern "system" fn(Env, P, P, *const i64)>(jni(143))(env, class, method, &value);
            }
        }
        if of::<P, unsafe extern "system" fn(Env) -> u8>(jni(228))(env) != 0 || slots[1] == 0 {
            of::<P, unsafe extern "system" fn(Env)>(jni(16))(env);
            return 1;
        }
        (*table).call = slots[1] as P;
        (*table).release = slots[2] as P;
        (*table).fetch = slots[3] as P;
        // An agent writes what it saw when the JVM ends.
        let agent = all[..n].iter().any(|o| core::ffi::CStr::from_ptr(o.text).to_bytes().starts_with(b"-agent"));
        if agent {
            VM.store(vm, core::sync::atomic::Ordering::Release);
            atexit(end);
        }
        0
    }
}
