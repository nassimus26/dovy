// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in Rust at its best: main.rs with a cheap hash.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

// The standard map with a cheap hash, as the other languages have, in place of
// Rust's default one, which is made to resist attacks.
type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fast>>;

#[derive(Clone, Copy, Default)]
struct Fast(u64);

impl Fast {
    fn add(&mut self, word: u64) {
        let wide = (self.0 ^ word) as u128 * 0x9E37_79B9_7F4A_7C15_u128;
        self.0 = (wide >> 64) as u64 ^ wide as u64;
    }
}

impl Hasher for Fast {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.add(u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]));
        }
        let mut last = bytes.len() as u64;
        for &b in chunks.remainder() {
            last = last << 8 | b as u64;
        }
        self.add(last);
    }
    fn write_u8(&mut self, _: u8) {}
    fn write_i64(&mut self, v: i64) {
        self.add(v as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

const WORKERS: i64 = 4;
const BUCKETS: i64 = 5000;

fn is_prime(v: i64) -> bool {
    if v < 2 {
        return false;
    }
    if v % 2 == 0 {
        return v == 2;
    }
    let mut d = 3;
    while d * d <= v {
        if v % d == 0 {
            return false;
        }
        d += 2;
    }
    true
}

fn work(lo: i64, hi: i64) -> Map<i64, i64> {
    let mut counts = Map::default();
    for i in lo..hi {
        let x = (i + 1) * 2654435761 % 4294967291;
        if is_prime(x % 100000000) {
            *counts.entry(x % BUCKETS).or_insert(0) += 1;
        }
    }
    counts
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let parts: Vec<Map<i64, i64>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..WORKERS)
            .map(|w| s.spawn(move || work(w * size / WORKERS, (w + 1) * size / WORKERS)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut merged: Map<i64, i64> = Map::default();
    for part in parts {
        for (key, n) in part {
            *merged.entry(key).or_insert(0) += n;
        }
    }
    let primes: i64 = merged.values().sum();
    let best = merged.values().copied().max().unwrap_or(0);
    let mut keys: Vec<i64> = merged.keys().copied().collect();
    keys.sort_unstable();
    let mut check = 0i64;
    for key in keys {
        check = (check * 31 + key * merged[&key]) % 1000000007;
    }
    println!("{} {} {} {}", merged.len(), primes, best, check);
}
