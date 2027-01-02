// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The processor's own counters (chapters 19.14 and 20.9): instructions,
//! cycles, cache misses and mispredicted branches.
//!
//! Each system gives a program what it may see of itself: Linux every
//! counter of each thread, unless the machine is virtual or the
//! administrator closed them; macOS the instructions and the cycles of the
//! process, the system's work for it included; Windows the cycles. What is
//! not given is said, with why.
//!
//! On Linux the CPU profiler can also be driven by a counter (`--event`): the
//! counter interrupts the carrier itself each time it reached a count, so
//! that the stacks are those that cause the event.

use crate::diag::Text;

/// How many counters [`read`] gives.
pub(crate) const KINDS: usize = 4;

/// What a program sees of itself: `None` where the system does not tell.
pub(crate) type Counts = [Option<u64>; KINDS];

/// Write the counters, those of the whole program on a first line and those
/// of this thread on a second, after its number, as
/// `INSTRUCTIONS CYCLES CACHE-MISSES BRANCH-MISSES`, `-` for what is not known;
/// then on a third why, if something is not. Each figure takes 20 digits, so
/// that reading them always costs the same. `from` names the function of the
/// system that counts for one thread, where programs have to look it up.
pub(crate) fn text(from: &[u8], out: &mut Text) {
    let (all, here) = (read(), os::here(from));
    counts(&all, out);
    out.push(b"\n");
    figure(crate::sys::thread_id() as u64, out);
    out.push(b" ");
    counts(&here, out);
    if all.iter().any(Option::is_none) {
        out.push(b"\n");
        out.push(why());
    }
}

fn counts(counts: &Counts, out: &mut Text) {
    for (i, c) in counts.iter().enumerate() {
        if i > 0 {
            out.push(b" ");
        }
        match c {
            Some(n) => figure(*n, out),
            None => out.push(b"-"),
        }
    }
}

fn figure(mut n: u64, out: &mut Text) {
    let mut digits = [b'0'; 20];
    for d in digits.iter_mut().rev() {
        *d = b'0' + (n % 10) as u8;
        n /= 10;
    }
    out.push(&digits);
}

pub(crate) use os::{read, why};

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) use os::{Place, events_taken, follow_event, name_of, stop_event, thread_starts};

/// Linux: `perf_event_open`, one descriptor for each carrier and counter.
#[cfg(any(target_os = "linux", target_os = "android"))]
mod os {
    use super::{Counts, KINDS};
    use crate::sys;
    use core::ffi::{c_int, c_long, c_ulong, c_void};
    use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

    /// What a carrier keeps of its counters.
    pub(crate) struct Place {
        /// The system's number of its thread; 0 before it started.
        thread: AtomicI32,
        /// Its descriptors: one more than each, 0 before it is opened, and
        /// -1 when the system refused.
        counters: [AtomicI32; KINDS],
        /// The counter that drives the profiler, as above, and what it had
        /// counted when its last stack was taken.
        event: AtomicI32,
        counted: AtomicU64,
    }

    impl Place {
        pub(crate) const fn new() -> Place {
            Place {
                thread: AtomicI32::new(0),
                counters: [const { AtomicI32::new(0) }; KINDS],
                event: AtomicI32::new(0),
                counted: AtomicU64::new(0),
            }
        }
    }

    /// An event: how `perf_event_open` calls it, by type and number, and how
    /// the command line does.
    struct Event {
        kind: u32,
        number: u64,
        name: &'static [u8],
    }

    const HARDWARE: u32 = 0;
    const SOFTWARE: u32 = 1;

    /// The counters first, in the order of [`Counts`], then those that only
    /// drive the profiler.
    const EVENTS: [Event; KINDS + 1] = [
        Event { kind: HARDWARE, number: 1, name: b"instructions" },
        Event { kind: HARDWARE, number: 0, name: b"cycles" },
        Event { kind: HARDWARE, number: 3, name: b"cache-misses" },
        Event { kind: HARDWARE, number: 5, name: b"branch-misses" },
        Event { kind: SOFTWARE, number: 2, name: b"page-faults" },
    ];

    /// `struct perf_event_attr`, as its first version was.
    #[repr(C)]
    struct Attributes {
        kind: u32,
        size: u32,
        config: u64,
        /// A count, or with [`FREQUENCY`] how many times a second.
        sample: u64,
        sample_type: u64,
        read_format: u64,
        flags: u64,
        wakeup: u32,
        breakpoint_type: u32,
        breakpoint: u64,
    }

    /// Of `flags`. The system's own work is left out: seeing it takes a
    /// right that programs do not have.
    const NO_KERNEL: u64 = 1 << 5;
    const NO_HYPERVISOR: u64 = 1 << 6;
    const FREQUENCY: u64 = 1 << 10;
    /// Of `read_format`: for how long the event was asked for, and for how
    /// long it was counted, where the processor has too few counters.
    const TIMES: u64 = 1 | 2;
    const CLOSE_ON_EXEC: c_ulong = 8;

    #[cfg(target_arch = "x86_64")]
    const PERF_EVENT_OPEN: c_long = 298;
    #[cfg(not(target_arch = "x86_64"))]
    const PERF_EVENT_OPEN: c_long = 241;
    #[cfg(target_arch = "x86_64")]
    const GETTID: c_long = 186;
    #[cfg(not(target_arch = "x86_64"))]
    const GETTID: c_long = 178;

    const SIGPROF: c_int = 27;
    const F_SETFL: c_int = 4;
    const F_SETSIG: c_int = 10;
    const F_SETOWN_EX: c_int = 15;
    const O_NONBLOCK: c_int = 0o4000;
    const O_ASYNC: c_int = 0o20000;

    const EPERM: c_int = 1;
    const EACCES: c_int = 13;

    /// `struct f_owner_ex`, whose kind 0 is a thread.
    #[repr(C)]
    struct Owner {
        kind: c_int,
        thread: c_int,
    }

    unsafe extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
        #[link_name = "read"]
        fn read_from(fd: c_int, buffer: *mut c_void, count: usize) -> isize;
        fn close(fd: c_int) -> c_int;
        fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
    }

    /// The error of the last counter the system refused.
    static REFUSED: AtomicI32 = AtomicI32::new(0);

    /// Held while descriptors are opened and read: two fibers that measure
    /// at once, or one and the profiler.
    static BUSY: AtomicBool = AtomicBool::new(false);

    fn alone<T>(f: impl FnOnce() -> T) -> T {
        while BUSY.swap(true, Ordering::Acquire) {
            sys::pause(1000);
        }
        let result = f();
        BUSY.store(false, Ordering::Release);
        result
    }

    /// Called by a carrier's thread as it starts.
    pub(crate) fn thread_starts(at: &Place) {
        // SAFETY: a system call without arguments.
        at.thread.store(unsafe { syscall(GETTID) } as i32, Ordering::Release);
    }

    /// Open `e` for `thread`, from now on; with `hz`, so that it reaches its
    /// count about that often.
    fn open(e: &Event, thread: i32, hz: u64) -> Option<c_int> {
        let attributes = Attributes {
            kind: e.kind,
            size: size_of::<Attributes>() as u32,
            config: e.number,
            sample: hz,
            sample_type: 0,
            read_format: TIMES,
            flags: NO_KERNEL | NO_HYPERVISOR | if hz > 0 { FREQUENCY } else { 0 },
            wakeup: 1,
            breakpoint_type: 0,
            breakpoint: 0,
        };
        // SAFETY: the attributes live through the call; any processor, no group.
        let fd = unsafe {
            syscall(
                PERF_EVENT_OPEN,
                &raw const attributes,
                c_long::from(thread),
                -1 as c_long,
                -1 as c_long,
                CLOSE_ON_EXEC as c_long,
            )
        } as c_int;
        if fd < 0 {
            // SAFETY: errno is thread-local and always readable.
            REFUSED.store(unsafe { *sys::errno_location() }, Ordering::Relaxed);
            return None;
        }
        Some(fd)
    }

    /// What the descriptor kept in `at` counted, as if it had counted all the
    /// time it was asked to.
    fn count(at: &AtomicI32) -> Option<u64> {
        let fd = at.load(Ordering::Acquire);
        if fd <= 0 {
            return None;
        }
        let mut words = [0u64; 3];
        // SAFETY: `words` takes the count and the two times.
        let n = unsafe { read_from(fd - 1, words.as_mut_ptr().cast(), size_of_val(&words)) };
        let [count, asked, ran] = words;
        if n != size_of_val(&words) as isize {
            return None;
        }
        Some(if ran == 0 || ran >= asked {
            count
        } else {
            (u128::from(count) * u128::from(asked) / u128::from(ran)) as u64
        })
    }

    /// Open the counters of the carriers that have none yet.
    fn open_all() {
        crate::fiber::each_place(|at| {
            let thread = at.thread.load(Ordering::Acquire);
            for (e, fd) in EVENTS.iter().zip(&at.counters) {
                if thread != 0 && fd.load(Ordering::Relaxed) == 0 {
                    fd.store(open(e, thread, 0).map_or(-1, |fd| fd + 1), Ordering::Release);
                }
            }
        });
    }

    /// What every carrier has counted since it was first asked.
    pub(crate) fn read() -> Counts {
        alone(|| {
            open_all();
            let mut sums: Counts = [Some(0); KINDS];
            crate::fiber::each_place(|at| {
                if at.thread.load(Ordering::Acquire) != 0 {
                    for (sum, fd) in sums.iter_mut().zip(&at.counters) {
                        *sum = sum.zip(count(fd)).map(|(a, b)| a + b);
                    }
                }
            });
            sums
        })
    }

    /// What the carrier that runs this has counted, as in [`read`].
    pub(crate) fn here(_: &[u8]) -> Counts {
        let mut all: Counts = [None; KINDS];
        alone(|| {
            crate::fiber::my_place(|at| {
                for (to, fd) in all.iter_mut().zip(&at.counters) {
                    *to = count(fd);
                }
            })
        });
        all
    }

    pub(crate) fn why() -> &'static [u8] {
        match REFUSED.load(Ordering::Relaxed) {
            EPERM | EACCES => {
                b"the system does not let programs read the processor's counters: \
                  /proc/sys/kernel/perf_event_paranoid is above 2, or the container forbids perf_event_open"
            }
            _ => b"this machine does not give the processor's counters: most virtual machines hide them",
        }
    }

    /// The number of the event that the command line calls `name`.
    pub(crate) fn name_of(name: &[u8]) -> Option<(usize, &'static [u8])> {
        EVENTS.iter().position(|e| e.name == name).map(|at| (at, EVENTS[at].name))
    }

    /// Have the event number `event` interrupt the carriers that it does not
    /// yet, about `hz` times a second while it happens; false when the system
    /// refuses.
    pub(crate) fn follow_event(event: usize, hz: u64) -> bool {
        let mut all = true;
        crate::fiber::each_place(|at| {
            let thread = at.thread.load(Ordering::Acquire);
            if thread == 0 || at.event.load(Ordering::Relaxed) != 0 {
                return;
            }
            let Some(fd) = open(&EVENTS[event], thread, hz) else {
                all = false;
                return;
            };
            let owner = Owner { kind: 0, thread };
            // SAFETY: the descriptor is open, and `owner` lives through the
            // call. The signal goes to the thread whose event it is.
            let told = unsafe {
                fcntl(fd, F_SETOWN_EX, &raw const owner) == 0
                    && fcntl(fd, F_SETSIG, SIGPROF) == 0
                    && fcntl(fd, F_SETFL, O_ASYNC | O_NONBLOCK) == 0
            };
            if !told {
                // SAFETY: opened above, and kept nowhere.
                unsafe { close(fd) };
                all = false;
                return;
            }
            at.counted.store(0, Ordering::Relaxed);
            at.event.store(fd + 1, Ordering::Release);
        });
        all
    }

    /// The events of the carrier `at` since its last stack was taken.
    pub(crate) fn events_taken(at: &Place) -> u64 {
        let now = count(&at.event).unwrap_or(0);
        now.saturating_sub(at.counted.swap(now, Ordering::Relaxed))
    }

    pub(crate) fn stop_event() {
        crate::fiber::each_place(|at| {
            let fd = at.event.swap(0, Ordering::AcqRel);
            if fd > 0 {
                // SAFETY: opened by `follow_event`, and no longer kept.
                unsafe { close(fd - 1) };
            }
        });
    }
}

/// macOS: what the system accounts to the process.
#[cfg(target_os = "macos")]
mod os {
    use super::Counts;
    use core::ffi::{c_int, c_void};

    /// The flavour of `proc_pid_rusage` that has the two counters, and where
    /// they are in it, in words.
    const USAGE_V4: c_int = 4;
    const INSTRUCTIONS: usize = 31;
    const CYCLES: usize = 32;

    pub(crate) fn read() -> Counts {
        unsafe extern "C" {
            fn getpid() -> c_int;
            fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
        }
        // `struct rusage_info_v4` has 37 words.
        let mut words = [0u64; 64];
        // SAFETY: the buffer is larger than the structure.
        let given = unsafe { proc_pid_rusage(getpid(), USAGE_V4, words.as_mut_ptr().cast()) } == 0;
        let of = |i: usize| (given && words[i] != 0).then_some(words[i]);
        [of(INSTRUCTIONS), of(CYCLES), None, None]
    }

    /// The instructions and cycles of this thread, from the function of the
    /// system called `from`, which its headers do not have: where there is
    /// none, nothing is known.
    pub(crate) fn here(from: &[u8]) -> Counts {
        type Counter = unsafe extern "C" fn(kind: c_int, to: *mut u64, size: usize) -> c_int;
        unsafe extern "C" {
            fn dlsym(handle: *mut c_void, name: *const u8) -> *mut c_void;
        }
        /// `RTLD_DEFAULT`: everywhere.
        const ANYWHERE: *mut c_void = -2isize as *mut c_void;
        let mut name = [0u8; 32];
        if from.is_empty() || from.len() >= name.len() {
            return [None; super::KINDS];
        }
        name[..from.len()].copy_from_slice(from);
        let mut words = [0u64; 2];
        // SAFETY: the name ends with a NUL; the function writes the size given.
        let given = unsafe {
            let at = dlsym(ANYWHERE, name.as_ptr());
            !at.is_null()
                && core::mem::transmute::<*mut c_void, Counter>(at)(1, words.as_mut_ptr(), size_of_val(&words)) == 0
        };
        let of = |i: usize| (given && words[i] != 0).then_some(words[i]);
        [of(0), of(1), None, None]
    }

    pub(crate) fn why() -> &'static [u8] {
        b"macOS tells a program its instructions and cycles, a virtual machine neither; \
          cache and branch misses are Linux's"
    }
}

/// Windows: the cycles the system accounts to the process.
#[cfg(windows)]
mod os {
    use super::Counts;

    pub(crate) fn read() -> Counts {
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn QueryProcessCycleTime(process: *mut core::ffi::c_void, cycles: *mut u64) -> i32;
        }
        let mut cycles = 0;
        // SAFETY: this process, and a word to write to.
        let given = unsafe { QueryProcessCycleTime(GetCurrentProcess(), &raw mut cycles) } != 0;
        [None, given.then_some(cycles), None, None]
    }

    pub(crate) fn here(_: &[u8]) -> Counts {
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut core::ffi::c_void;
            fn QueryThreadCycleTime(thread: *mut core::ffi::c_void, cycles: *mut u64) -> i32;
        }
        let mut cycles = 0;
        // SAFETY: this thread, and a word to write to.
        let given = unsafe { QueryThreadCycleTime(GetCurrentThread(), &raw mut cycles) } != 0;
        [None, given.then_some(cycles), None, None]
    }

    pub(crate) fn why() -> &'static [u8] {
        b"Windows tells a program its cycles only; the other counters are Linux's"
    }
}

/// Elsewhere nothing is known.
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
mod os {
    pub(crate) fn read() -> super::Counts {
        [None; super::KINDS]
    }

    pub(crate) fn here(_: &[u8]) -> super::Counts {
        [None; super::KINDS]
    }

    pub(crate) fn why() -> &'static [u8] {
        b"this system does not tell a program the processor's counters"
    }
}
