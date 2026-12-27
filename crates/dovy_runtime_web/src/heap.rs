// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The heap: the module's linear memory after its data and stack, in
//! pages of 64 KB. A page holds blocks of one size class, or a block of
//! more than 32 KB takes a run of whole pages. What a page is stands in a
//! table, so freeing a block needs only its address. Blocks are aligned
//! to 16 bytes and carry no header of the heap's own.

use core::alloc::{GlobalAlloc, Layout};

#[cfg(target_arch = "wasm32")]
const PAGE: usize = 1 << 16;
/// A microcontroller has as little as 16 KB of memory, and each class in
/// use takes a page: the smallest that holds two blocks of the compiler's
/// largest class. A task's stack starts at a page, as its guard needs.
#[cfg(not(target_arch = "wasm32"))]
const PAGE: usize = 1 << 9;
/// Classes 1 to 16 are the compiler's (`dovy_mir::size_class`): steps of
/// 16 bytes up to 256. Classes 17 to 44 go up to 32 KB, four per doubling.
const SMALL: usize = 16;
const CLASSES: usize = 45;
/// A run of pages holding one block, and the pages after its first.
const RUN: u32 = 254;
const REST: u32 = 255;

/// For each page, what it is in the low 8 bits (0: free) and, for the
/// first page of a run or of a free run, the run's length above them.
#[cfg(target_arch = "wasm32")]
static mut PAGES: [u32; 1 << 16] = [0; 1 << 16];
/// On a microcontroller the table stands at the start of the heap, and
/// this is where its entry for the address 0 would be.
#[cfg(not(target_arch = "wasm32"))]
static mut PAGES: *mut u32 = core::ptr::null_mut();
/// The pages in use or freed, `FIRST..END`.
static mut FIRST: usize = 0;
static mut END: usize = 0;
/// The free blocks of each class, linked through their first word.
static mut FREE: [usize; CLASSES] = [0; CLASSES];

unsafe extern "C" {
    static __heap_base: u8;
    #[cfg(not(target_arch = "wasm32"))]
    static __heap_end: u8;
}

fn class_size(class: usize) -> usize {
    if class <= SMALL {
        return class * 16;
    }
    let k = class - SMALL - 1;
    (5 + k % 4) << (6 + k / 4)
}

fn class_of(size: usize) -> usize {
    if size <= SMALL * 16 {
        return size.div_ceil(16).max(1);
    }
    // `4 << e` < size <= `8 << e`.
    let e = (size - 1).ilog2() as usize - 2;
    SMALL + 1 + (e - 6) * 4 + (((size - 1) >> e) - 4)
}

/// The entry of the page `i` in the table.
#[inline(always)]
unsafe fn entry(i: usize) -> *mut u32 {
    // SAFETY: the caller asks for a page of the heap.
    #[cfg(target_arch = "wasm32")]
    unsafe {
        (&raw mut PAGES).cast::<u32>().add(i)
    }
    // SAFETY: as above.
    #[cfg(not(target_arch = "wasm32"))]
    unsafe {
        PAGES.wrapping_add(i)
    }
}

/// The first page blocks may take.
#[cfg(target_arch = "wasm32")]
unsafe fn first_page() -> usize {
    (&raw const __heap_base as usize).div_ceil(PAGE)
}

/// As above, after the table, whose entries it sets to 0.
#[cfg(not(target_arch = "wasm32"))]
unsafe fn first_page() -> usize {
    // SAFETY: the memory from `__heap_base` to `__heap_end` is the heap's.
    unsafe {
        let table = (&raw const __heap_base as usize).next_multiple_of(4) as *mut u32;
        let low = table as usize / PAGE;
        let count = (&raw const __heap_end as usize / PAGE).saturating_sub(low);
        for k in 0..count {
            table.add(k).write(0);
        }
        PAGES = table.wrapping_sub(low);
        (table.add(count) as usize).div_ceil(PAGE)
    }
}

/// `n` pages side by side, the first one's index, or 0 when the memory is
/// at its limit.
unsafe fn take_pages(n: usize) -> usize {
    // SAFETY: one thread; the table covers all 4 GB.
    unsafe {
        if FIRST == 0 {
            FIRST = first_page();
            END = FIRST;
        }
        let mut i = FIRST;
        while i < END {
            let p = *entry(i);
            let mut len = (p >> 8) as usize;
            if p & 255 == 0 {
                // Free runs next to each other are joined as they are met.
                while i + len < END && *entry(i + len) & 255 == 0 {
                    len += (*entry(i + len) >> 8) as usize;
                }
                *entry(i) = (len as u32) << 8;
                if len >= n {
                    if len > n {
                        *entry(i + n) = ((len - n) as u32) << 8;
                    }
                    return i;
                }
            }
            i += len;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if END + n > &raw const __heap_end as usize / PAGE {
            return 0;
        }
        #[cfg(target_arch = "wasm32")]
        let have = core::arch::wasm32::memory_size(0);
        #[cfg(target_arch = "wasm32")]
        if END + n > have {
            // Grown by a sixteenth at least, so that a heap that grows page
            // by page does not move the memory each time.
            let want = (END + n - have).max(have / 16);
            if core::arch::wasm32::memory_grow(0, want) == usize::MAX
                && core::arch::wasm32::memory_grow(0, END + n - have) == usize::MAX
            {
                return 0;
            }
        }
        let at = END;
        END += n;
        at
    }
}

unsafe fn fill(class: usize) -> bool {
    // SAFETY: one thread; a fresh page.
    unsafe {
        let i = take_pages(1);
        if i == 0 {
            return false;
        }
        *entry(i) = 1 << 8 | class as u32;
        let size = class_size(class);
        let mut at = PAGE / size;
        while at > 0 {
            at -= 1;
            let b = i * PAGE + at * size;
            *(b as *mut usize) = FREE[class];
            FREE[class] = b;
        }
        true
    }
}

/// A block of the class `class`, or 0.
pub fn alloc_class(class: usize) -> usize {
    // SAFETY: one thread; the free lists hold free blocks.
    unsafe {
        if FREE[class] == 0 && !fill(class) {
            // The memory is full: a larger block does too, and the page
            // says what it is when it comes back.
            let Some(larger) = (class + 1..CLASSES).find(|&c| FREE[c] != 0) else {
                return if crate::fiber::free_spares() { alloc_class(class) } else { 0 };
            };
            return alloc_class(larger);
        }
        let b = FREE[class];
        FREE[class] = *(b as *const usize);
        b
    }
}

/// A block of `size` bytes, or 0.
pub fn alloc(size: usize) -> usize {
    if size <= PAGE / 2 {
        return alloc_class(class_of(size));
    }
    let n = size.div_ceil(PAGE);
    // SAFETY: one thread; fresh pages.
    unsafe {
        let mut i = take_pages(n);
        if i == 0 && crate::fiber::free_spares() {
            i = take_pages(n);
        }
        if i != 0 {
            *entry(i) = (n as u32) << 8 | RUN;
            for k in 1..n {
                *entry(i + k) = 1 << 8 | REST;
            }
        }
        i * PAGE
    }
}

/// The bytes the block `b` has room for.
pub fn room(b: usize) -> usize {
    // SAFETY: the table covers every page.
    let p = unsafe { *entry(b / PAGE) };
    if p & 255 == RUN { (p >> 8) as usize * PAGE } else { class_size((p & 255) as usize) }
}

/// Give back a block of [`alloc`] or [`alloc_class`].
pub fn free(b: usize) {
    // SAFETY: one thread; the block is not used any more.
    unsafe {
        let i = b / PAGE;
        let p = *entry(i);
        if p & 255 == RUN {
            let n = (p >> 8) as usize;
            for k in 1..n {
                *entry(i + k) = 0;
            }
            *entry(i) = (n as u32) << 8;
        } else {
            let class = (p & 255) as usize;
            *(b as *mut usize) = FREE[class];
            FREE[class] = b;
        }
    }
}

/// The block `b` with room for `size` bytes, moved if need be, or 0.
pub fn realloc(b: usize, size: usize) -> usize {
    let have = room(b);
    if size <= have {
        return b;
    }
    let new = alloc(size);
    if new != 0 {
        // SAFETY: two live blocks of `have` bytes at least.
        unsafe { core::ptr::copy_nonoverlapping(b as *const u8, new as *mut u8, have) };
        free(b);
    }
    new
}

/// The runtime's own records use the same heap.
struct Heap;

#[global_allocator]
static HEAP: Heap = Heap;

// SAFETY: blocks are aligned to 16 bytes, more than anything here asks.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        alloc(layout.size()) as *mut u8
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        free(p as usize)
    }
    unsafe fn realloc(&self, p: *mut u8, _: Layout, size: usize) -> *mut u8 {
        realloc(p as usize, size) as *mut u8
    }
}
