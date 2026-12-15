// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in Rust, written as main.dovy is: SIZE numbers split into four
// equal ranges, one OS thread each (std::thread::scope). A worker tests
// each of its numbers for primality by trial division and counts the
// primes per bucket in a HashMap of its own; the main thread merges them.

use std::collections::HashMap;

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

fn work(lo: i64, hi: i64) -> HashMap<i64, i64> {
    let mut counts = HashMap::new();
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
    let parts: Vec<HashMap<i64, i64>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..WORKERS)
            .map(|w| s.spawn(move || work(w * size / WORKERS, (w + 1) * size / WORKERS)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut merged: HashMap<i64, i64> = HashMap::new();
    for part in parts {
        for (key, n) in part {
            *merged.entry(key).or_insert(0) += n;
        }
    }
    let primes: i64 = merged.values().sum();
    let best = merged.values().copied().max().unwrap_or(0);
    let mut keys: Vec<i64> = merged.keys().copied().collect();
    keys.sort();
    let mut check = 0i64;
    for key in keys {
        check = (check * 31 + key * merged[&key]) % 1000000007;
    }
    println!("{} {} {} {}", merged.len(), primes, best, check);
}
