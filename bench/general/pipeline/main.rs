// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in Rust, written as main.dovy is, with iterator adapters.

fn main() {
    let size: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut x: i64 = 1;
    let mut xs = Vec::with_capacity(size);
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        xs.push(x % 100000);
    }
    let mut result = 0i64;
    for round in 1..=10i64 {
        let r = xs.iter().map(|v| v * round + 1).filter(|v| v % 2 == 0).map(|v| v / 2).fold(0, |a, b| (a + b) % 1000000007);
        result = (result + r) % 1000000007;
    }
    println!("{}", result);
}
