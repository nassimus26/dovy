// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Rust at its best: a base in a byte, and the standard map
// with a cheaper hash, made large enough from the start: there are no more
// k-mers than places in the sequence, nor than 4^k.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

// The standard map with a hash of one multiplication: its own is made to
// resist chosen keys, which a program counting its own numbers doesn't need.
#[derive(Default)]
struct Fast(u64);

impl Hasher for Fast {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(*b as u64);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0 ^ n).wrapping_mul(0x9E3779B97F4A7C15).rotate_left(26);
    }
    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64);
    }
}

type Counts = HashMap<i64, i64, BuildHasherDefault<Fast>>;

fn count(seq: &[u8], k: usize) -> Counts {
    let mut counts = Counts::with_capacity_and_hasher(seq.len().min(1 << (2 * k)), Default::default());
    let mask = (1i64 << (2 * k)) - 1;
    let mut key = 0i64;
    for (i, &c) in seq.iter().enumerate() {
        key = ((key << 2) | c as i64) & mask;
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
        seq.push((x / 8 % 4) as u8);
    }
    let target = [2i64, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3];
    for k in [1usize, 2, 3, 4, 6, 12, 18] {
        let counts = count(&seq, k);
        let best = counts.values().copied().max().unwrap_or(0);
        let key = target[..k].iter().fold(0i64, |a, &c| (a << 2) | c);
        println!("{} {} {} {}", k, counts.len(), best, counts.get(&key).copied().unwrap_or(0));
    }
}
