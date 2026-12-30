// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! C calls (chapters 15.2 and 15.8).
//!
//! A fiber's stack is small. A C call runs on a stack of the carrier
//! thread instead, made at its first C call: the compiled code puts the
//! arguments in slots and passes a thunk, which this module runs on that
//! stack. The fiber cannot move to another carrier during the call, since
//! C code never parks. A C call inside another one (a callback calling C
//! again) runs where it is.
//!
//! The text `toC()` gives C is copied with a zero byte at the end, into a
//! block of the current fiber's list; its `unsafe` block frees what it made
//! when it ends, by giving back the mark it took when it started.

use crate::{Str, fiber, raw_alloc, raw_free};

/// The bytes of a carrier's stack for C calls, guard page included: what
/// C code usually expects of a thread's stack.
const FFI_STACK: usize = 8 * 1024 * 1024;

/// Run `thunk(data)` on the carrier's stack for C calls.
///
/// # Safety
/// `thunk` must be the thunk of a C call and `data` its slots.
#[cfg(not(all(target_arch = "x86_64", not(windows))))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_ffi_call(thunk: extern "C" fn(*mut u8), data: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { call_from(thunk, data, 0) };
}

/// The same on x86-64, where the runtime keeps no frame pointers: a search
/// of the stack for the caller's frame can find what an earlier call left
/// there. This entry makes a frame record, which says where the call is.
///
/// # Safety
/// As above.
#[cfg(all(target_arch = "x86_64", not(windows)))]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn dovy_rt_ffi_call(thunk: extern "C" fn(*mut u8), data: *mut u8) {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "mov rdx, rbp",
        "call {call}",
        "pop rbp",
        "ret",
        call = sym call_from,
    )
}

/// The call; `record` is the address of the frame record whose return
/// address is in the Dovy caller, or 0 when it is to be searched for.
unsafe extern "C" fn call_from(thunk: extern "C" fn(*mut u8), data: *mut u8, record: usize) {
    if crate::record::on() {
        crate::record::outside_at(
            record,
            b"a foreign call (recorded when it is declared `@Foreign(writes = false)`: \
              it writes no Dovy memory and calls nothing back)",
        );
    }
    // SAFETY: guaranteed by the caller.
    unsafe { call(thunk, data) };
}

/// The same for a C function declared `writes = false`, in a program built
/// for a recorded run (33.4): its result is an input, and a replay does not
/// call it. `shape` has three bits for each of the `count` slots of
/// arguments and for the result's slot after them: 0 for one left out (an
/// address, which is another in a replay), else 1 more than the logarithm
/// of its size.
///
/// # Safety
/// As `dovy_rt_ffi_call`, and `shape` describes the slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_ffi_recorded(thunk: extern "C" fn(*mut u8), data: *mut u8, shape: i64, count: i64) {
    let slot = |i: usize| -> &mut [u8] {
        let size = match (shape >> (3 * i)) & 7 {
            0 => 0,
            n => 1 << (n - 1),
        };
        // SAFETY: a slot has 8 bytes, and `size` of them hold its value.
        unsafe { core::slice::from_raw_parts_mut(data.add(8 * i), size) }
    };
    let count = count as usize;
    if crate::record::on() {
        let digest = crate::record::foreign_digest(shape, &mut (0..count).map(|i| &*slot(i)));
        if let Some(result) = crate::record::foreign_replayed(digest) {
            let into = slot(count);
            if result.len() == into.len() {
                into.copy_from_slice(result);
            }
            return;
        }
        // SAFETY: guaranteed by the caller.
        unsafe { call(thunk, data) };
        crate::record::foreign_recorded(digest, slot(count));
        return;
    }
    // SAFETY: as above.
    unsafe { call(thunk, data) };
}

/// Run `thunk(data)` on the carrier's stack for C calls.
///
/// # Safety
/// As `dovy_rt_ffi_call`.
unsafe fn call(thunk: extern "C" fn(*mut u8), data: *mut u8) {
    match fiber::ffi_enter(FFI_STACK) {
        // SAFETY: `top` is the top of a stack no one else uses now.
        #[cfg(not(windows))]
        Some(top) => unsafe { arch::call_on_stack(thunk, data, top) },
        // SAFETY: the same, and `top` is the frame of its thread's own
        // fiber, which says what the stack is.
        #[cfg(windows)]
        Some(top) => unsafe { windows_call::call_on_thread(thunk, data, top, fiber::saved_limits(top)) },
        None => thunk(data),
    }
    fiber::ffi_leave();
}

/// Run `f(arg)` on the stack that ends at `top`, then come back.
///
/// # Safety
/// The stack must be no one else's, and deep enough for `f`.
pub(crate) unsafe fn on_stack(f: extern "C" fn(*mut u8), arg: *mut u8, top: *mut u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { arch::call_on_stack(f, arg, top) }
}

/// C calls a Dovy function (chapter 15.8): 1 on a thread of Dovy's, where
/// the function runs as the fiber that called C; 0 on another thread,
/// where the caller runs it with `dovy_rt_run_foreign`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_callback_enter() -> u8 {
    u8::from(fiber::callback_enter())
}

/// For a library that keeps a stack of its own per thread, such as the
/// autorelease pools of Objective-C: until `dovy_rt_stay_leave` the fiber
/// stays on this thread and is not preempted, so what it opens there and
/// what other fibers open there nest. Should it wait meanwhile, the thread
/// runs no other fiber but those that cannot run elsewhere: `main`, and
/// one that keeps the thread as well. Returns 0 on a thread Dovy did not start,
/// where there is nothing to leave.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stay_enter() -> u8 {
    u8::from(fiber::stay_enter())
}

/// Ends what `dovy_rt_stay_enter` began.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_stay_leave() {
    fiber::stay_leave();
}

/// Run `entry(slots)` on a temporary fiber while this thread, which Dovy
/// did not start, waits; the first call sets up the runtime of a C
/// library.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_run_foreign(entry: extern "C" fn(*mut u8), slots: *mut u8) {
    fiber::run_foreign(entry, slots);
}

/// Before Python starts in a program with a pinned interpreter (12.11):
/// `PYTHONHOME`, unless it is set, becomes `lib/cpython` next to the
/// executable, where a release build ships the interpreter, or else
/// `dev`, the interpreter `dovy` keeps in its cache (a C string, empty
/// when there is none).
///
/// # Safety
/// `dev` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_python_home(dev: *const u8) {
    const NAME: &[u8] = b"PYTHONHOME\0";
    if crate::sys::env_set(NAME) {
        return;
    }
    let mut buf = [0u8; 4096];
    let n = crate::sys::exe_path(&mut buf[..4000]);
    if n > 0 {
        let sep = if cfg!(windows) { b'\\' } else { b'/' };
        if let Some(dir) = buf[..n].iter().rposition(|b| *b == sep || *b == b'/') {
            let tail: &[u8] = if cfg!(windows) { b"\\lib\\cpython\0" } else { b"/lib/cpython\0" };
            buf[dir..dir + tail.len()].copy_from_slice(tail);
            if crate::sys::path_exists(&buf[..dir + tail.len()]) {
                crate::sys::env_default(NAME, &buf[..dir + tail.len()]);
                return;
            }
        }
    }
    // SAFETY: `dev` is a C string, by the caller.
    if unsafe { *dev } != 0 {
        let mut len = 0;
        while unsafe { *dev.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: the string and its NUL.
        let value = unsafe { core::slice::from_raw_parts(dev, len + 1) };
        crate::sys::env_default(NAME, value);
    }
}

/// The Dovy function C called returns.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_callback_leave() {
    fiber::callback_leave();
}

/// The Dovy function C called failed. The failure cannot unwind through
/// the C frames above it, so the program ends (chapter 15.9).
///
/// # Safety
/// `failure` must be a failure block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_callback_failed(failure: *mut u8) -> ! {
    crate::sys::write_stderr(b"a Dovy function called from C failed, and a failure cannot return into C\n");
    crate::unwind::uncaught(failure)
}

/// A C string's block: the next newer block, then the bytes.
const LINK: usize = 16;

/// `s.toC()`: a copy of `s` ending in a zero byte, on the fiber's list.
///
/// # Safety
/// `s` must point to a valid string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_to_c(s: *const Str) -> *mut u8 {
    // SAFETY: guaranteed by the caller; the block has room for the link,
    // the bytes and the zero.
    unsafe {
        let bytes = (*s).bytes();
        let block = raw_alloc(LINK + bytes.len() + 1);
        let head = fiber::c_strings();
        block.cast::<*mut u8>().write(*head);
        *head = block;
        let p = block.add(LINK);
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        p.add(bytes.len()).write(0);
        p
    }
}

/// The address of the elements of the list block `list`, which is counted
/// once more until [`dovy_rt_buffer_release`]: a buffer lent to foreign
/// code (chapter 15.3). Null for an empty list.
///
/// # Safety
/// `list` must be null or a list block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_buffer_hold(list: *mut u8) -> *mut u8 {
    if list.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: guaranteed by the caller.
    unsafe {
        // Foreign code may give it back on another thread.
        crate::make_atomic(list);
        crate::dovy_rt_retain(list);
        list.add(crate::LIST_HEAD)
    }
}

/// Give back the count [`dovy_rt_buffer_hold`] took.
///
/// # Safety
/// `data` must be null or what `dovy_rt_buffer_hold` gave, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_buffer_release(data: *mut u8) {
    if data.is_null() {
        return;
    }
    // SAFETY: guaranteed by the caller.
    unsafe { crate::dovy_rt_release(data.sub(crate::LIST_HEAD)) }
}

/// Where the fiber's C strings are now, for `dovy_rt_c_release`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_c_mark() -> i64 {
    // SAFETY: the current fiber's list.
    unsafe { *fiber::c_strings() as i64 }
}

/// Free the C strings made since `mark`.
#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_c_release(mark: i64) {
    let head = fiber::c_strings();
    // SAFETY: the blocks on the list were made by `dovy_rt_to_c` and are
    // freed once, newest first, down to the mark.
    unsafe {
        while !(*head).is_null() && *head as i64 != mark {
            let block = *head;
            *head = block.cast::<*mut u8>().read();
            raw_free(block);
        }
    }
}

/// `String.fromC(p)`: a copy of the C string at `p`; empty for null.
///
/// # Safety
/// `p` must be null or point to bytes ending in a zero byte; `out` to
/// writable memory for a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dovy_rt_from_c(out: *mut Str, p: *const u8) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let mut len = 0;
        if !p.is_null() {
            while p.add(len).read() != 0 {
                len += 1;
            }
        }
        let s = crate::new_str(len, |dst| core::ptr::copy_nonoverlapping(p, dst.as_mut_ptr(), len));
        out.write(s);
    }
}

#[cfg(all(target_arch = "x86_64", not(windows)))]
mod arch {
    /// Call `f(arg)` with the stack pointer at `top`, then come back.
    #[unsafe(naked)]
    pub unsafe extern "C" fn call_on_stack(f: extern "C" fn(*mut u8), arg: *mut u8, top: *mut u8) {
        core::arch::naked_asm!(
            "push rbp",
            "mov rbp, rsp",
            "and rdx, -16",
            "mov rsp, rdx",
            "mov rax, rdi",
            "mov rdi, rsi",
            "call rax",
            "mov rsp, rbp",
            "pop rbp",
            "ret",
        )
    }
}

#[cfg(all(target_arch = "aarch64", not(windows)))]
mod arch {
    /// Call `f(arg)` with the stack pointer at `top`, then come back.
    #[unsafe(naked)]
    pub unsafe extern "C" fn call_on_stack(f: extern "C" fn(*mut u8), arg: *mut u8, top: *mut u8) {
        core::arch::naked_asm!(
            "stp x29, x30, [sp, #-16]!",
            "mov x29, sp",
            "and x2, x2, #-16",
            "mov sp, x2",
            "mov x9, x0",
            "mov x0, x1",
            "blr x9",
            "mov sp, x29",
            "ldp x29, x30, [sp], #16",
            "ret",
        )
    }
}

/// Elsewhere the runtime's own code, which `on_stack` runs, stays on the
/// fiber's stack; C calls on Windows go to the thread's (`windows_call`).
#[cfg(any(windows, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
mod arch {
    pub unsafe fn call_on_stack(f: extern "C" fn(*mut u8), arg: *mut u8, _top: *mut u8) {
        f(arg)
    }
}

/// A C call on Windows runs on what is left of its carrier's own stack. A
/// library may measure its thread's stack once, from the bounds in the
/// thread environment block, and check every later call against them: a
/// Java virtual machine does, and takes a call from the stack of another
/// fiber for an overflow.
///
/// `limits` are the three words of the block a switch keeps for that stack:
/// its lowest address, its limit and its base. The call moves the limit as
/// the system gives the stack more memory, and leaves it there for the
/// next. The unwind information lets a stack trace of a callback go on into
/// the Dovy code that called C.
#[cfg(windows)]
mod windows_call {
    unsafe extern "C" {
        #[link_name = "dovy_rt_call_on_thread"]
        pub fn call_on_thread(f: extern "C" fn(*mut u8), arg: *mut u8, top: *mut u8, limits: *mut usize);
    }

    #[cfg(target_arch = "x86_64")]
    core::arch::global_asm!(
        ".text",
        ".globl dovy_rt_call_on_thread",
        ".def dovy_rt_call_on_thread",
        ".scl 2",
        ".type 32",
        ".endef",
        ".p2align 4",
        "dovy_rt_call_on_thread:",
        ".seh_proc dovy_rt_call_on_thread",
        "push rbp",
        ".seh_pushreg rbp",
        "mov rbp, rsp",
        ".seh_setframe rbp, 0",
        ".seh_endprologue",
        "push qword ptr gs:[0x08]",
        "push qword ptr gs:[0x10]",
        "push qword ptr gs:[0x1478]",
        "push r9",
        "mov rax, rcx",
        "mov rcx, rdx",
        "and r8, -16",
        "mov r10, [r9]",
        "mov r11, [r9 + 8]",
        "mov rdx, [r9 + 16]",
        "mov rsp, r8",
        "mov gs:[0x1478], r10",
        "mov gs:[0x10], r11",
        "mov gs:[0x08], rdx",
        "sub rsp, 32",
        "call rax",
        "mov r9, [rbp - 32]",
        "mov r11, gs:[0x10]",
        "mov [r9 + 8], r11",
        "mov r10, [rbp - 24]",
        "mov r11, [rbp - 16]",
        "mov rdx, [rbp - 8]",
        "mov rsp, rbp",
        "mov gs:[0x1478], r10",
        "mov gs:[0x10], r11",
        "mov gs:[0x08], rdx",
        "pop rbp",
        "ret",
        ".seh_endproc",
    );

    #[cfg(target_arch = "aarch64")]
    core::arch::global_asm!(
        ".text",
        ".globl dovy_rt_call_on_thread",
        ".def dovy_rt_call_on_thread",
        ".scl 2",
        ".type 32",
        ".endef",
        ".p2align 2",
        "dovy_rt_call_on_thread:",
        ".seh_proc dovy_rt_call_on_thread",
        "stp x29, x30, [sp, #-48]!",
        ".seh_save_fplr_x 48",
        "mov x29, sp",
        ".seh_set_fp",
        ".seh_endprologue",
        "ldr x9, [x18, #0x1478]",
        "ldr x10, [x18, #0x10]",
        "stp x9, x10, [x29, #16]",
        "ldr x9, [x18, #0x08]",
        "stp x9, x3, [x29, #32]",
        "mov x12, x0",
        "mov x0, x1",
        "and x2, x2, #-16",
        "ldp x9, x10, [x3]",
        "ldr x11, [x3, #16]",
        "mov sp, x2",
        "str x9, [x18, #0x1478]",
        "str x10, [x18, #0x10]",
        "str x11, [x18, #0x08]",
        "blr x12",
        "ldp x11, x3, [x29, #32]",
        "ldr x10, [x18, #0x10]",
        "str x10, [x3, #8]",
        "ldp x9, x10, [x29, #16]",
        "mov sp, x29",
        "str x9, [x18, #0x1478]",
        "str x10, [x18, #0x10]",
        "str x11, [x18, #0x08]",
        ".seh_startepilogue",
        "ldp x29, x30, [sp], #48",
        ".seh_save_fplr_x 48",
        ".seh_endepilogue",
        "ret",
        ".seh_endfunclet",
        ".seh_endproc",
    );
}

/// `fabsf` for Microsoft's C library, which has it as an inline function of
/// its header only, with no symbol to link: `f32.abs` calls it by name, as
/// a kernel's GPU form needs. The linker takes this one when nothing else
/// defines `fabsf`, so C code compiled with its own copy still links.
#[cfg(all(windows, target_env = "msvc"))]
mod msvc_fabsf {
    #[unsafe(no_mangle)]
    pub extern "C" fn dovy_rt_fabsf(x: f32) -> f32 {
        f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
    }

    core::arch::global_asm!(".section .drectve,\"yn\"", ".ascii \" /ALTERNATENAME:fabsf=dovy_rt_fabsf\"", ".text",);
}
