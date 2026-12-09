// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The f64 dot product in Rust, written as main.dovy is.

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut sum: f64 = 0.0;
    for i in 0..a.len() {
        sum += a[i] * b[i];
    }
    sum
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let a: Vec<f64> = (0..n).map(|i| (i % 7) as f64 * 0.5).collect();
    let b: Vec<f64> = (0..n).map(|i| (i % 5) as f64 * 0.25).collect();
    let mut total = 0.0f64;
    for _ in 0..200 {
        total += dot(&a, &b) as f64;
    }
    println!("{}", total);
}
