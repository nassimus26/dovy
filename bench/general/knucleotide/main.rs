// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Rust, written as main.dovy is, with the standard HashMap.

use std::collections::HashMap;

fn count(seq: &[i64], k: usize) -> HashMap<i64, i64> {
    let mut counts = HashMap::new();
    let mask = (1i64 << (2 * k)) - 1;
    let mut key = 0i64;
    for (i, &c) in seq.iter().enumerate() {
        key = ((key << 2) | c) & mask;
        if i + 1 >= k {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
}

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut seq = Vec::new();
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        seq.push(x / 8 % 4);
    }
    let target = [2i64, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3];
    for k in [1usize, 2, 3, 4, 6, 12, 18] {
        let counts = count(&seq, k);
        let best = counts.values().copied().max().unwrap_or(0);
        let key = target[..k].iter().fold(0i64, |a, &c| (a << 2) | c);
        println!("{} {} {} {}", k, counts.len(), best, counts.get(&key).copied().unwrap_or(0));
    }
}
