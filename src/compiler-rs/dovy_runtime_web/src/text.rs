// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the native runtime (`dovy_runtime`: `lib.rs`) does on bytes alone,
//! the same here: number text, string hashes, cutting a text and changing
//! its case.

use crate::search;

pub fn fold_mul(a: u64, b: u64) -> u64 {
    let p = u128::from(a) * u128::from(b);
    (p as u64) ^ ((p >> 64) as u64)
}

pub fn hash_bytes(p: &[u8], k: [u64; 4]) -> u64 {
    const M5: u64 = 0x1d8e_4e27_c47d_124f;
    let r8 = |i: usize| u64::from_le_bytes(p[i..i + 8].try_into().unwrap());
    let r4 = |i: usize| u64::from(u32::from_le_bytes(p[i..i + 4].try_into().unwrap()));
    let n = p.len();
    let mut seed = k[0];
    let (a, b) = match n {
        0 => return fold_mul(seed ^ k[1], M5),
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
    fold_mul(M5 ^ n as u64, fold_mul(a ^ k[1], b ^ seed))
}

/// The top bit of each byte of a word.
pub const TOPS: u64 = 0x8080_8080_8080_8080;

/// Copy `n` bytes that do not overlap.
///
/// # Safety
/// `src` has `n` readable bytes and `dst` `n` writable ones, apart.
pub unsafe fn copy_short(dst: *mut u8, src: *const u8, n: usize) {
    // SAFETY: each read and write stays within the `n` bytes.
    unsafe {
        if n > 16 {
            core::ptr::copy_nonoverlapping(src, dst, n);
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

#[cfg(target_arch = "wasm32")]
pub fn decimal(mut v: u64, negative: bool, buf: &mut [u8; 21]) -> usize {
    const PAIRS: &[u8; 200] = b"0001020304050607080910111213141516171819\
2021222324252627282930313233343536373839\
4041424344454647484950515253545556575859\
6061626364656667686970717273747576777879\
8081828384858687888990919293949596979899";
    let mut at = buf.len();
    while v >= 100 {
        let pair = (v % 100) as usize * 2;
        v /= 100;
        at -= 2;
        buf[at..at + 2].copy_from_slice(&PAIRS[pair..pair + 2]);
    }
    if v >= 10 {
        let pair = v as usize * 2;
        at -= 2;
        buf[at..at + 2].copy_from_slice(&PAIRS[pair..pair + 2]);
    } else {
        at -= 1;
        buf[at] = b'0' + v as u8;
    }
    if negative {
        at -= 1;
        buf[at] = b'-';
    }
    at
}

/// On a microcontroller, digit by digit and by divisions of 32 bits, as on
/// paper with digits of 16: the table of pairs takes 200 bytes, and one
/// division of 64 bits calls a function of 900.
#[cfg(not(target_arch = "wasm32"))]
pub fn decimal(mut v: u64, negative: bool, buf: &mut [u8; 21]) -> usize {
    let mut at = buf.len();
    loop {
        let (mut more, mut rest) = (0, 0);
        for shift in [48, 32, 16, 0] {
            let part = rest << 16 | (v >> shift) as u32 & 0xffff;
            more = more << 16 | u64::from(part / 10);
            rest = part % 10;
        }
        at -= 1;
        buf[at] = b'0' + rest as u8;
        v = more;
        if v == 0 {
            break;
        }
    }
    if negative {
        at -= 1;
        buf[at] = b'-';
    }
    at
}

fn equal_bytes(w: u64, pattern: u64) -> u64 {
    const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
    let x = w ^ pattern;
    !((x & LOW).wrapping_add(LOW) | x | LOW)
}

pub fn each_piece(hay: &[u8], needle: &[u8], mut piece: impl FnMut(usize, usize)) {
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
                piece(done, at);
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
                piece(done, at);
                done = at + 1;
                found &= found - 1;
            }
        }
    } else if !needle.is_empty() {
        let mut from = 0;
        loop {
            let at = search::find(hay, needle, from).map_or(-1, |at| at as i64);
            if at < 0 {
                break;
            }
            piece(done, at as usize);
            from = at as usize + needle.len();
            done = from;
        }
    }
    piece(done, n);
}

pub fn letters(w: u64, first: u8) -> u64 {
    const ONES: u64 = 0x0101_0101_0101_0101;
    // Adding to an ASCII byte never carries into the next one: the top
    // bit says whether the byte reached the bound.
    let from = w.wrapping_add(ONES * u64::from(0x80 - first));
    let past = w.wrapping_add(ONES * u64::from(0x80 - first - 26));
    from & !past & TOPS
}

pub fn each_word(bytes: &[u8], mut f: impl FnMut(usize, u64)) {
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
