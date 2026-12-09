// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The f32 dot product in Rust, written as main.dovy is.

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sum: f32 = 0.0;
    for i in 0..a.len() {
        sum += a[i] * b[i];
    }
    sum
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let a: Vec<f32> = (0..n).map(|i| (i % 7) as f32 * 0.5).collect();
    let b: Vec<f32> = (0..n).map(|i| (i % 5) as f32 * 0.25).collect();
    let mut total = 0.0f64;
    for _ in 0..200 {
        total += dot(&a, &b) as f64;
    }
    println!("{}", total);
}
