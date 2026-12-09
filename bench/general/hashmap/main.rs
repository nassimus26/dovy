// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Rust, written as main.dovy is, with the standard HashMap.

use std::collections::HashMap;

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let range = size / 2 + 1;
    let mut counts: HashMap<i64, i64> = HashMap::new();
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        *counts.entry(x % range).or_insert(0) += 1;
    }
    let (mut hits, mut total) = (0i64, 0i64);
    for k in 0..range {
        if let Some(c) = counts.get(&k) {
            hits += 1;
            total += c * k % 1000;
        }
    }
    println!("{} {} {}", counts.len(), hits, total);
}
