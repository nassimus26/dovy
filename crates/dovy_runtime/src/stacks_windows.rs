// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Looks at the stacks of other threads and of parked fibers on Windows, for
//! the diagnostics thread, which alone calls this. Where the other systems
//! interrupt a carrier with a signal, that thread suspends the carrier,
//! copies its registers and its stack, and lets it go on; the copy is
//! unwound afterwards, since the unwinder may want a lock that the suspended
//! thread holds. Compiled code keeps no chain of frame pointers here: the
//! system's unwinder reads the tables that every image has.

use crate::diag::DEPTH;
use core::ffi::{c_char, c_void};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicUsize, Ordering};

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenThread(access: u32, inherit: i32, id: u32) -> Handle;
    fn SuspendThread(h: Handle) -> u32;
    fn ResumeThread(h: Handle) -> u32;
    fn GetThreadContext(h: Handle, context: *mut u8) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn GetModuleHandleA(name: *const c_char) -> Handle;
    fn GetProcAddress(module: Handle, name: *const c_char) -> *mut c_void;
    #[cfg(target_arch = "x86_64")]
    fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, history: *mut c_void) -> *mut u32;
    fn RtlVirtualUnwind(
        kind: u32,
        base: u64,
        pc: u64,
        entry: *mut u32,
        context: *mut u8,
        handler_data: *mut *mut c_void,
        establisher: *mut u64,
        pointers: *mut c_void,
    ) -> *mut c_void;
}

type QueryThread = unsafe extern "system" fn(Handle, u32, *mut usize, u32, *mut u32) -> i32;

/// `NtQueryInformationThread` of `ntdll`, which is in every process; no
/// import library that programs are linked with has it.
fn query_thread() -> Option<QueryThread> {
    static FOUND: AtomicUsize = AtomicUsize::new(0);
    let mut f = FOUND.load(Ordering::Relaxed);
    if f == 0 {
        // SAFETY: two names that end in a zero.
        f = unsafe { GetProcAddress(GetModuleHandleA(c"ntdll.dll".as_ptr()), c"NtQueryInformationThread".as_ptr()) }
            as usize;
        FOUND.store(f, Ordering::Relaxed);
    }
    // SAFETY: null, or the function of that name.
    unsafe { core::mem::transmute::<usize, Option<QueryThread>>(f) }
}

/// `CONTEXT`, and where it holds the general registers, the stack pointer
/// and the program counter. On x64 the stack pointer is one of the sixteen
/// registers, `rax` to `r15`; on Arm the registers are `x0` to `x30`.
#[repr(C, align(16))]
struct Context([u8; SIZE]);
#[cfg(target_arch = "x86_64")]
mod layout {
    pub const SIZE: usize = 1232;
    pub const FLAGS: usize = 0x30;
    /// CONTEXT_CONTROL and CONTEXT_INTEGER.
    pub const WANTED: u32 = 0x10_0003;
    pub const GENERAL: usize = 0x78;
    pub const COUNT: usize = 16;
    pub const SP: usize = 0x98;
    pub const PC: usize = 0xF8;
    /// The frame pointer among the general registers.
    pub const FP: usize = 5;
}
#[cfg(target_arch = "aarch64")]
mod layout {
    pub const SIZE: usize = 912;
    pub const FLAGS: usize = 0;
    pub const WANTED: u32 = 0x40_0003;
    pub const GENERAL: usize = 8;
    pub const COUNT: usize = 31;
    pub const SP: usize = 0x100;
    pub const PC: usize = 0x108;
    pub const FP: usize = 29;
}
use layout::*;

impl Context {
    fn get(&self, at: usize) -> usize {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap_or([0; 8])) as usize
    }

    fn set(&mut self, at: usize, v: usize) {
        self.0[at..at + 8].copy_from_slice(&(v as u64).to_le_bytes());
    }
}

/// The registers of code that does not run, and the end of its stack.
#[derive(Clone, Copy)]
pub(crate) struct Registers {
    pub pc: usize,
    pub sp: usize,
    pub high: usize,
    pub general: [usize; 31],
}

impl Registers {
    pub const fn new() -> Registers {
        Registers { pc: 0, sp: 0, high: 0, general: [0; 31] }
    }

    /// Those that `fiber::arch::switch` pushed at `sp`, as it returns. None
    /// when they are not there any more: the fiber may have gone on, and its
    /// stack may have ended with it.
    pub fn parked(sp: usize) -> Option<Registers> {
        let mut words = [0usize; 32];
        // SAFETY: `words` is as long as said.
        if !unsafe { crate::diag::copy_from(sp, words.as_mut_ptr().cast(), core::mem::size_of_val(&words)) } {
            return None;
        }
        let word = |i: usize| words[i];
        let mut r = Registers::new();
        #[cfg(target_arch = "x86_64")]
        {
            // After `xmm6` to `xmm15` and three words of the thread's block:
            // rsi, rdi, rbx, rbp and r12 to r15, then the return address.
            for (i, to) in [6, 7, 3, 5, 12, 13, 14, 15].into_iter().enumerate() {
                r.general[to] = word(23 + i);
            }
            (r.pc, r.sp) = (word(31), sp + 32 * 8);
            r.general[4] = r.sp;
        }
        #[cfg(target_arch = "aarch64")]
        {
            for i in 0..12 {
                r.general[19 + i] = word(i);
            }
            (r.pc, r.sp) = (word(11), sp + 24 * 8);
        }
        r.high = word(22);
        Some(r)
    }

    /// Those that a carrier with nothing to do keeps at `at`, on the stack it
    /// waits on. None when they are not there any more.
    pub fn kept(at: usize) -> Option<Registers> {
        let mut r = Registers::new();
        // SAFETY: `r` is as long as said, and any words are its fields.
        unsafe { crate::diag::copy_from(at, (&raw mut r).cast(), core::mem::size_of::<Registers>()) }.then_some(r)
    }

    /// Whether the stack pointer is in a stack that ends at `high`.
    fn fits(&self) -> bool {
        self.sp.is_multiple_of(8) && self.sp < self.high && self.high - self.sp <= 1 << 30
    }

    /// Where the registers of the code that runs are to be found: its own
    /// function's caller goes on there.
    pub fn here() -> Registers {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn RtlCaptureContext(context: *mut u8);
        }
        let mut ctx = Context([0; SIZE]);
        // SAFETY: the context is writable, and aligned as asked.
        unsafe { RtlCaptureContext(ctx.0.as_mut_ptr()) };
        let mut r = Registers::of(&ctx);
        r.high = end_of_stack();
        r
    }

    fn of(ctx: &Context) -> Registers {
        let mut r = Registers::new();
        for i in 0..COUNT {
            r.general[i] = ctx.get(GENERAL + i * 8);
        }
        (r.pc, r.sp) = (ctx.get(PC), ctx.get(SP));
        r
    }
}

/// The end of the stack this thread runs on, from its information block,
/// which `fiber::arch::switch` keeps for each fiber.
fn end_of_stack() -> usize {
    let v: usize;
    // SAFETY: a field of that block.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("mov {}, gs:[0x08]", out(reg) v, options(nostack, readonly, preserves_flags));
        #[cfg(target_arch = "aarch64")]
        core::arch::asm!("ldr {}, [x18, #0x08]", out(reg) v, options(nostack, readonly, preserves_flags));
    }
    v
}

/// A thread that stands still until this is dropped.
pub(crate) struct Stopped(Handle);

/// The thread that has others stand, 0 for none; [`ENDS`] once the program
/// ends.
static LOOKS: AtomicUsize = AtomicUsize::new(0);
const ENDS: usize = usize::MAX;

/// The right to stop threads.
pub(crate) struct Look(());

impl Look {
    /// None once the program ends.
    pub fn begin() -> Option<Look> {
        LOOKS.compare_exchange(0, crate::sys::thread_id(), Ordering::Acquire, Ordering::Relaxed).ok().map(|_| Look(()))
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        LOOKS.store(0, Ordering::Release);
    }
}

/// The program ends, on this thread: no thread is stopped from now on. The
/// system ends every other thread first, and one that was ended while this one
/// stood would leave it so.
pub(crate) fn no_more_looks() {
    let me = crate::sys::thread_id();
    loop {
        match LOOKS.compare_exchange_weak(0, ENDS, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) | Err(ENDS) => return,
            // It fails while it looks.
            Err(by) if by == me => return,
            Err(_) => core::hint::spin_loop(),
        }
    }
}

impl Stopped {
    /// Suspend the thread with this number: where it is, or none when it has
    /// ended. Until it goes on, nothing may be asked for that another thread
    /// may hold: no lock, no memory of C's.
    pub fn thread(_: &Look, id: usize) -> Option<(Stopped, Registers)> {
        // SAFETY: a handle that is closed when this is dropped; the context
        // is writable, aligned as asked, and says what is wanted.
        unsafe {
            // Found first: the thread may hold the loader's lock as it stands.
            let query = query_thread();
            // THREAD_SUSPEND_RESUME, _GET_CONTEXT and _QUERY_INFORMATION.
            let h = OpenThread(0x4A, 0, id as u32);
            if h.is_null() {
                return None;
            }
            if SuspendThread(h) == u32::MAX {
                CloseHandle(h);
                return None;
            }
            let stopped = Stopped(h);
            let mut ctx = Context([0; SIZE]);
            ctx.0[FLAGS..FLAGS + 4].copy_from_slice(&WANTED.to_le_bytes());
            // The call comes back once the thread stands.
            if GetThreadContext(h, ctx.0.as_mut_ptr()) == 0 {
                return None;
            }
            let mut r = Registers::of(&ctx);
            // THREAD_BASIC_INFORMATION: its second word is the thread's
            // information block, whose second one is the end of its stack.
            let mut about = [0usize; 6];
            if let Some(query) = query
                && query(h, 0, about.as_mut_ptr(), 48, null_mut()) >= 0
                && about[1] != 0
            {
                r.high = (about[1] as *const usize).add(1).read_volatile();
            }
            if !r.fits() {
                r.high = r.sp;
            }
            Some((stopped, r))
        }
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        // SAFETY: a thread that `thread` suspended.
        unsafe {
            ResumeThread(self.0);
            CloseHandle(self.0);
        }
    }
}

/// The most of a stack that is copied, from its innermost end.
const COPIED: usize = 256 * 1024;

/// The copy of a stack, used by the diagnostics thread alone.
static mut COPY: *mut u8 = null_mut();

/// Copy the stack that ends at `r.high`, as much of it as there is room for;
/// how much, 0 without memory for it. A thread may stand in the middle of a
/// switch, with the stack pointer of one fiber and the end of another's
/// stack, and one that was parked may run on and end: what is not one piece
/// of memory that can be read is no stack.
pub(crate) fn copy(r: &Registers) -> usize {
    // SAFETY: only the diagnostics thread uses the copy.
    unsafe {
        if COPY.is_null() || !r.fits() {
            return 0;
        }
        let n = (r.high - r.sp).min(COPIED);
        if crate::diag::copy_from(r.sp, COPY, n) { n } else { 0 }
    }
}

/// Make the room for [`copy`], before any thread is stopped.
pub(crate) fn make_room() {
    // SAFETY: as in `copy`.
    unsafe {
        if COPY.is_null() {
            COPY = crate::heap::pages::get(COPIED + 4096);
        }
    }
}

/// The return addresses in Dovy code of the stack that [`copy`] copied `n`
/// bytes of, innermost first, into `out` from `from` on; where they end.
pub(crate) fn copied_frames(r: &Registers, n: usize, out: &mut [usize; DEPTH], from: usize) -> usize {
    let mut k = from;
    if n != 0 && k < out.len() {
        // SAFETY: the copy holds the `n` bytes that were at `r.sp`.
        unsafe {
            let at = COPY as usize;
            unwind(r, r.sp + n, at, &mut |_, ret| {
                out[k] = ret;
                k += 1;
                k < out.len()
            });
        }
    }
    k
}

/// How many bytes above its stack pointer the frame of the function with the
/// unwind information at `info` has, its return address included: what the
/// unwinder reads is among them. A frame may be larger than all that was
/// copied of a stack.
///
/// # Safety
/// `info` is `UNWIND_INFO` of the image at `base`.
#[cfg(target_arch = "x86_64")]
unsafe fn frame_bytes(base: usize, mut info: usize) -> usize {
    let mut bytes = 8;
    loop {
        // SAFETY: guaranteed by the caller: the first byte has the flags in
        // its high part, the third counts the codes of two bytes that follow
        // the fourth. A code's second byte is the step (low) and what it says.
        unsafe {
            let byte = |i: usize| (info as *const u8).add(i).read();
            let half = |i: usize| (info as *const u16).add(i).read_unaligned() as usize;
            let count = usize::from(byte(2));
            let mut i = 0;
            while i < count {
                let step = byte(4 + i * 2 + 1);
                let says = usize::from(step >> 4);
                let (more, codes) = match step & 15 {
                    0 => (8, 1),
                    1 if says == 0 => (half(2 + i + 1) * 8, 2),
                    1 => (half(2 + i + 1) | half(2 + i + 2) << 16, 3),
                    2 => (says * 8 + 8, 1),
                    4 | 8 => (0, 2),
                    5 | 9 => (0, 3),
                    10 => (48, 1),
                    _ => (0, 1),
                };
                bytes += more;
                i += codes;
            }
            // UNW_FLAG_CHAININFO: more steps in the information of another
            // entry, whose third word says where that is.
            if byte(0) >> 3 & 4 == 0 {
                return bytes;
            }
            info = base + ((info + 4 + count.next_multiple_of(2) * 2 + 8) as *const u32).read() as usize;
        }
    }
}

/// The unwind information of the function at `pc`, and the image it is in;
/// null without any.
#[cfg(target_arch = "x86_64")]
fn tables(pc: usize) -> (*mut u32, u64) {
    let mut base = 0u64;
    // SAFETY: a lookup in the loaded images' tables.
    let entry = unsafe { RtlLookupFunctionEntry(pc as u64, &mut base, null_mut()) };
    (entry, base)
}

/// On Arm all code keeps a chain of frame records, which needs no tables.
#[cfg(target_arch = "aarch64")]
fn tables(_: usize) -> (*mut u32, u64) {
    (null_mut(), 0)
}

/// Call `f` with each return address in Dovy code on the stack from `r.sp` to
/// `end`, whose words are at `at`, innermost first, and where it was: 16
/// bytes below its caller's stack pointer, as a frame record is. `f` says
/// whether to go on.
///
/// # Safety
/// The words can be read, and are those of code that stands at `r`.
pub(crate) unsafe fn unwind(r: &Registers, end: usize, at: usize, f: &mut dyn FnMut(usize, usize) -> bool) {
    /// No stack is walked further.
    const STEPS: usize = 4096;
    let (low, len) = (r.sp, end - r.sp);
    let shift = at.wrapping_sub(low);
    let top = at + len;
    // An address of the stack, in the copy.
    let moved = |v: usize| if v >= low && v < end { v.wrapping_add(shift) } else { v };
    let mut ctx = Context([0; SIZE]);
    ctx.0[FLAGS..FLAGS + 4].copy_from_slice(&WANTED.to_le_bytes());
    for i in 0..COUNT {
        ctx.set(GENERAL + i * 8, moved(r.general[i]));
    }
    ctx.set(SP, at);
    ctx.set(PC, r.pc);
    let inside = |a: usize, bytes: usize| a >= at && a.is_multiple_of(8) && a <= top && top - a >= bytes;
    for step in 0..STEPS {
        let (pc, sp, fp) = (ctx.get(PC), ctx.get(SP), ctx.get(GENERAL + FP * 8));
        let (entry, base) = tables(pc);
        if entry.is_null() {
            // A Dovy function without unwind information keeps a frame record
            // at its frame pointer. Other code without any calls nothing, and
            // is only found where the stack was interrupted.
            let chained = cfg!(target_arch = "aarch64") || crate::trace::is_dovy(pc + usize::from(step == 0));
            let (sp, ret) = if chained && inside(fp, 16) && fp >= sp {
                // SAFETY: two words of the copy.
                let (up, ret) = unsafe { ((fp as *const usize).read(), (fp as *const usize).add(1).read()) };
                ctx.set(GENERAL + FP * 8, moved(up));
                // The system's code on Arm signs what it saves, above the
                // bits of an address.
                (fp + 16, if cfg!(target_arch = "aarch64") { ret & ((1 << 47) - 1) } else { ret })
            } else if step == 0 && inside(sp, 8) {
                // SAFETY: a word of the copy.
                #[cfg(target_arch = "x86_64")]
                let next = unsafe { (sp + 8, (sp as *const usize).read()) };
                #[cfg(target_arch = "aarch64")]
                let next = (sp, r.general[30]);
                next
            } else {
                return;
            };
            ctx.set(SP, sp);
            ctx.set(PC, ret);
        } else {
            // Its frame must be in the copy, from its stack pointer or, past
            // its prologue, from the register that keeps where it was: the
            // unwinder believes both.
            #[cfg(target_arch = "x86_64")]
            {
                // SAFETY: the entry's first word is where the function starts
                // and its third where its unwind information is, whose second
                // byte is the length of the prologue and whose fourth names
                // the register, and says how far above the frame it points.
                let (start, bytes, prologue, register) = unsafe {
                    let info = base as usize + entry.add(2).read() as usize;
                    let byte = |i: usize| (info as *const u8).add(i).read();
                    (base as usize + entry.read() as usize, frame_bytes(base as usize, info), byte(1), byte(3))
                };
                let set = register & 15 != 0 && pc >= start + usize::from(prologue);
                let kept =
                    ctx.get(GENERAL + usize::from(register & 15) * 8).wrapping_sub(usize::from(register >> 4) * 16);
                if !inside(if set { kept } else { sp }, bytes) {
                    return;
                }
            }
            let (mut data, mut establisher) = (null_mut(), 0u64);
            // SAFETY: `entry` is that of the function at `pc`, whose registers
            // the context holds; what it saved is in the copy.
            unsafe {
                RtlVirtualUnwind(0, base, pc as u64, entry, ctx.0.as_mut_ptr(), &mut data, &mut establisher, null_mut())
            };
            for i in 0..COUNT {
                let v = ctx.get(GENERAL + i * 8);
                ctx.set(GENERAL + i * 8, moved(v));
            }
        }
        let (now, ret) = (ctx.get(SP), ctx.get(PC));
        // On Arm, a function that saves nothing leaves the stack pointer.
        if ret == 0 || !inside(now, 0) || now < sp || (now == sp && ret == pc) {
            return;
        }
        if crate::trace::is_dovy(ret) && !f(now.wrapping_sub(shift).wrapping_sub(16), ret) {
            return;
        }
    }
}
