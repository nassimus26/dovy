// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Rust at its best: the standard map, made large enough for every
// key of the range, which is known, with a cheaper hash.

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

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let range = size / 2 + 1;
    let mut counts: Counts = Counts::with_capacity_and_hasher(range as usize, Default::default());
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
