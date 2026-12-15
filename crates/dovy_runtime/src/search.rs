// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Searching bytes sixteen at a time (chapter 17.4): `indexOf`, `contains`
//! and `split` of a `String`. A needle's first and last bytes are compared
//! with sixteen positions of the text at once, in the target's vectors
//! (SSE2 on x86-64, NEON on Arm, both always there), and only a position
//! where both match is compared whole, so a text is read about once
//! whatever the needle. Other targets compare a position at a time.

/// Where `needle`, which is not empty, first starts in `hay` at or after
/// `from`.
#[inline]
pub fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let (n, m) = (hay.len(), needle.len());
    if from > n || n - from < m {
        return None;
    }
    let k = m - 1;
    let (first, last) = (needle[0], needle[k]);
    let mut i = from;
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    {
        let p = hay.as_ptr();
        while i + k + 16 <= n {
            // SAFETY: sixteen bytes from `i` and from `i + k` are within `hay`.
            let mut mask = unsafe {
                if k == 0 {
                    vector::equal(p.add(i), first)
                } else {
                    vector::both(p.add(i), p.add(i + k), first, last)
                }
            };
            while mask != 0 {
                let j = (mask.trailing_zeros() / vector::STRIDE) as usize;
                let at = i + j;
                if k < 2 || hay[at + 1..at + k] == needle[1..k] {
                    return Some(at);
                }
                mask &= !(vector::LANE << (j as u32 * vector::STRIDE));
            }
            i += 16;
        }
    }
    while i + m <= n {
        if hay[i] == first && hay[i + k] == last && hay[i..i + m] == *needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod vector {
    use core::arch::x86_64::{
        __m128i, _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi8,
    };

    /// The bits a position of the sixteen takes in a mask, and how many.
    pub const LANE: u64 = 1;
    pub const STRIDE: u32 = 1;

    /// A bit for each of the sixteen bytes from `a` that is `x`.
    ///
    /// # Safety
    /// Sixteen bytes from `a` must be readable.
    #[inline(always)]
    pub unsafe fn equal(a: *const u8, x: u8) -> u64 {
        // SAFETY: SSE2 is part of x86-64; the reads are the caller's.
        unsafe {
            let v = _mm_cmpeq_epi8(_mm_loadu_si128(a.cast::<__m128i>()), _mm_set1_epi8(x as i8));
            _mm_movemask_epi8(v) as u32 as u64
        }
    }

    /// A bit for each position `j` of the sixteen where `a[j]` is `x` and
    /// `b[j]` is `y`.
    ///
    /// # Safety
    /// Sixteen bytes from `a` and from `b` must be readable.
    #[inline(always)]
    pub unsafe fn both(a: *const u8, b: *const u8, x: u8, y: u8) -> u64 {
        // SAFETY: as in `equal`.
        unsafe {
            let u = _mm_cmpeq_epi8(_mm_loadu_si128(a.cast::<__m128i>()), _mm_set1_epi8(x as i8));
            let v = _mm_cmpeq_epi8(_mm_loadu_si128(b.cast::<__m128i>()), _mm_set1_epi8(y as i8));
            _mm_movemask_epi8(_mm_and_si128(u, v)) as u32 as u64
        }
    }
}

#[cfg(target_arch = "aarch64")]
mod vector {
    use core::arch::aarch64::{
        uint8x16_t, vandq_u8, vceqq_u8, vdupq_n_u8, vget_lane_u64, vld1q_u8, vreinterpret_u64_u8, vreinterpretq_u16_u8,
        vshrn_n_u16,
    };

    /// NEON has no byte mask: narrowing each pair of bytes by four bits
    /// gives four bits a position.
    pub const LANE: u64 = 0xf;
    pub const STRIDE: u32 = 4;

    #[inline(always)]
    unsafe fn mask(v: uint8x16_t) -> u64 {
        // SAFETY: NEON is part of AArch64.
        unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(v)))) }
    }

    /// # Safety
    /// Sixteen bytes from `a` must be readable.
    #[inline(always)]
    pub unsafe fn equal(a: *const u8, x: u8) -> u64 {
        // SAFETY: the reads are the caller's.
        unsafe { mask(vceqq_u8(vld1q_u8(a), vdupq_n_u8(x))) }
    }

    /// # Safety
    /// Sixteen bytes from `a` and from `b` must be readable.
    #[inline(always)]
    pub unsafe fn both(a: *const u8, b: *const u8, x: u8, y: u8) -> u64 {
        // SAFETY: the reads are the caller's.
        unsafe { mask(vandq_u8(vceqq_u8(vld1q_u8(a), vdupq_n_u8(x)), vceqq_u8(vld1q_u8(b), vdupq_n_u8(y)))) }
    }
}
