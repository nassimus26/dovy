// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The multiplier of integer hashes, shared by both runtimes.

/// `key` with other lower 30 bits: an odd multiplier that spreads `0, 1, 2...`
/// evenly over any table (chapter 28.3).
///
/// A hash table multiplies a key by it and takes the product's upper bits.
/// Multiples of a fraction `x` leave gaps of nearly one size when no term of
/// `x` as a continued fraction is large, and clumps when one is, as a number
/// picked at random often has. So the terms are picked, each from 1 to 4 by
/// two bits of `random`, and the first multiplier from there on is taken that
/// has no term above 5 once it is a whole number: one of millions, and nobody
/// outside the process knows which.
pub fn even_multiplier(key: u64, random: [u64; 2]) -> u64 {
    let mut bits = u128::from(random[0]) | u128::from(random[1]) << 64;
    // p / q, from the last term to the first.
    let (mut p, mut q) = (0u64, 1u64);
    while q < 1 << 31 {
        let term = (bits & 3) as u64 + 1;
        bits >>= 2;
        (p, q) = (q, term * q + p);
    }
    let mut x = ((p << 30) / q) as u32 | 1;
    while !small_terms(x) {
        x = (x + 2) & 0x3fff_ffff;
    }
    key & !0x3fff_ffff | u64::from(x)
}

/// Whether no term of `x / 2^30` as a continued fraction is above 5.
fn small_terms(x: u32) -> bool {
    let (mut p, mut q) = (x, 1u32 << 30);
    while p != 0 {
        if q / p > 5 {
            return false;
        }
        (p, q) = (q % p, p);
    }
    true
}
