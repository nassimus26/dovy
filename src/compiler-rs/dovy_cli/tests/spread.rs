// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The multiplier of integer hashes (`src/compiler-rs/dovy_runtime/src/spread.rs`,
//! chapter 28.3).

#[path = "../../dovy_runtime/src/spread.rs"]
mod spread;

/// Consecutive keys that fill a table once hardly meet: no place gets
/// more than a few of them, whatever the random numbers.
#[test]
fn consecutive_keys_lie_evenly() {
    let mut state = 7u64;
    let mut next = || {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        state ^ state >> 29
    };
    for _ in 0..200 {
        let a = spread::even_multiplier(next(), [next(), next()]);
        assert_eq!(a & 1, 1);
        for bits in [6, 10, 13, 18] {
            let mut table = vec![0u8; 1 << bits];
            for k in 0..1u64 << bits {
                table[((k.wrapping_mul(a) & 0x3fff_ffff) >> (30 - bits)) as usize] += 1;
            }
            assert!(*table.iter().max().unwrap() <= 4, "{a:#x} {bits}");
        }
    }
}
