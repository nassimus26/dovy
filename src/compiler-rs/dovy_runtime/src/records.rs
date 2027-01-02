// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The runtime's own records of tasks: memory of one size each, which a
//! carrier takes for the tasks it starts and gives back for those it saw
//! end.
//!
//! They came from `malloc`, a call each way for every task. On glibc a
//! thread that is not the first grows its heap four kilobytes at a time,
//! each a system call that stops the page faults of all threads: a program
//! that started half a million tasks before it waited for them made fifty
//! thousand such calls. Here a carrier carves records from slabs, keeps the
//! ones given back, and hands them on in batches when it holds many more
//! than it takes, as when one carrier starts the tasks that others await.

use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering};

/// Records handed from a carrier to the others at a time.
const BATCH: usize = 64;

/// Records a slab holds: the first of a carrier, for programs with few
/// tasks, and the ones after.
const FIRST_SLAB: usize = 16;
const SLAB: usize = 256;

/// After how many slabs a carrier takes its records from a large page, and
/// the bytes of one. A program that starts tasks much faster than they end
/// has hundreds of thousands of them, and each page of four kilobytes, ten
/// records, costs a page fault of the carrier that starts them.
const LARGE_FROM: usize = 9;
const LARGE: usize = 2 << 20;

/// The bytes of a cache line.
const LINE: usize = 128;

/// The records of one size that a thread keeps for its next tasks.
pub(crate) struct Shelf {
    /// Free records, linked through their first word, and how many.
    first: *mut u8,
    count: usize,
    /// A full batch more, or null.
    aside: *mut u8,
    /// The part of its slab not used yet, and how many records that is.
    next: *mut u8,
    left: usize,
    slabs: usize,
}

/// The batches of one size that any thread may take: the first record of
/// each holds the next batch in its second word.
pub(crate) struct Batches {
    busy: AtomicBool,
    first: core::cell::UnsafeCell<*mut u8>,
    /// The shelf of the threads that are not carriers.
    others: core::cell::UnsafeCell<Shelf>,
}

// SAFETY: `busy` guards the cells.
unsafe impl Sync for Batches {}

impl Batches {
    pub(crate) const fn new() -> Self {
        Batches {
            busy: AtomicBool::new(false),
            first: core::cell::UnsafeCell::new(null_mut()),
            others: core::cell::UnsafeCell::new(Shelf::new()),
        }
    }
}

impl Shelf {
    pub(crate) const fn new() -> Self {
        Shelf { first: null_mut(), count: 0, aside: null_mut(), next: null_mut(), left: 0, slabs: 0 }
    }

    /// The next free record here, or null.
    ///
    /// # Safety
    /// Only this thread uses the shelf.
    #[inline]
    unsafe fn pop(&mut self) -> *mut u8 {
        if self.first.is_null() {
            self.first = core::mem::replace(&mut self.aside, null_mut());
            self.count = BATCH;
            if self.first.is_null() {
                self.count = 0;
                return null_mut();
            }
        }
        let r = self.first;
        // SAFETY: a record on the list is free, and holds the next one.
        self.first = unsafe { r.cast::<*mut u8>().read() };
        self.count -= 1;
        r
    }

    /// A record of `size` bytes from the slab.
    ///
    /// # Safety
    /// As for [`Shelf::pop`].
    unsafe fn carve(&mut self, size: usize) -> *mut u8 {
        if self.left == 0 {
            let large = self.slabs >= LARGE_FROM && crate::pool::large_pages();
            let big = if large { crate::sys::alloc_aligned(LARGE, LARGE) } else { null_mut() };
            let n = if !big.is_null() {
                crate::sys::advise_large(big, LARGE);
                self.next = big;
                LARGE / size
            } else {
                // From the start of a cache line: records of whole lines then
                // share none, so that a carrier that runs one task does not
                // wait for the one that runs its neighbour.
                let n = if self.slabs == 0 { FIRST_SLAB } else { SLAB };
                let slab = crate::raw_alloc(n * size + LINE);
                // SAFETY: at most `LINE` bytes on, which were asked for.
                self.next = unsafe { slab.add(slab.align_offset(LINE)) };
                n
            };
            self.left = n;
            self.slabs += 1;
        }
        let r = self.next;
        self.left -= 1;
        // SAFETY: the slab has room for `left` records after this one.
        self.next = unsafe { r.add(size) };
        r
    }

    /// Put `r` on the shelf; the first record of a batch too many, or null.
    ///
    /// # Safety
    /// As for [`Shelf::pop`]; nothing uses `r`, a record of this size.
    #[inline]
    unsafe fn push(&mut self, r: *mut u8) -> *mut u8 {
        let mut over = null_mut();
        if self.count == BATCH {
            over = core::mem::replace(&mut self.aside, self.first);
            self.first = null_mut();
            self.count = 0;
        }
        // SAFETY: guaranteed by the caller.
        unsafe { r.cast::<*mut u8>().write(self.first) };
        self.first = r;
        self.count += 1;
        over
    }
}

/// Memory for one record of `T`: from `shelf`, the running carrier's own,
/// or the one other threads share when it is null.
///
/// # Safety
/// Only this thread uses `shelf`; `all` and `shelf` are used for `T` alone.
pub(crate) unsafe fn take<T>(shelf: *mut Shelf, all: &'static Batches) -> *mut T {
    let size = const {
        assert!(core::mem::size_of::<T>() >= 16 && core::mem::align_of::<T>() <= 16);
        core::mem::size_of::<T>().next_multiple_of(if core::mem::size_of::<T>() > LINE { LINE } else { 16 })
    };
    // SAFETY: guaranteed by the caller, and `busy` where it is held.
    unsafe {
        if !shelf.is_null() {
            let r = (*shelf).pop();
            if !r.is_null() {
                return r.cast();
            }
            // A racy look first: most programs never hand a batch on.
            if !core::ptr::read_volatile(all.first.get()).is_null() {
                crate::fiber::short_lock(&all.busy);
                let batch = *all.first.get();
                if !batch.is_null() {
                    *all.first.get() = batch.cast::<*mut u8>().add(1).read();
                }
                all.busy.store(false, Ordering::Release);
                if !batch.is_null() {
                    (*shelf).first = batch;
                    (*shelf).count = BATCH;
                    return (*shelf).pop().cast();
                }
            }
            return (*shelf).carve(size).cast();
        }
        crate::fiber::short_lock(&all.busy);
        let others = &mut *all.others.get();
        let mut r = others.pop();
        if r.is_null() {
            r = others.carve(size);
        }
        all.busy.store(false, Ordering::Release);
        r.cast()
    }
}

/// Give back the memory of a record that [`take`] gave, on any thread.
///
/// # Safety
/// As for [`take`]; nothing uses `r` any more, and what it held is dropped.
pub(crate) unsafe fn give<T>(shelf: *mut Shelf, all: &'static Batches, r: *mut T) {
    // SAFETY: guaranteed by the caller, and `busy` where it is held.
    unsafe {
        let over = if shelf.is_null() { null_mut() } else { (*shelf).push(r.cast()) };
        if !shelf.is_null() && over.is_null() {
            return;
        }
        crate::fiber::short_lock(&all.busy);
        let over = if shelf.is_null() { (*all.others.get()).push(r.cast()) } else { over };
        if !over.is_null() {
            over.cast::<*mut u8>().add(1).write(*all.first.get());
            *all.first.get() = over;
        }
        all.busy.store(false, Ordering::Release);
    }
}
