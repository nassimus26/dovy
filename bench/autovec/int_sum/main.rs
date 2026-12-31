// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of a list of integers in Rust: the plain loop, which rustc turns
// into vectors; a release build doesn't check it for overflow.

fn total(xs: &[i64]) -> i64 {
    xs.iter().sum()
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let xs: Vec<i64> = (0..n as i64).map(|i| i % 1000 - 500).collect();
    let mut all = 0;
    for k in 0..500 {
        all += total(std::hint::black_box(&xs)) + k;
    }
    println!("{}", all);
}
