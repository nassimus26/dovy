// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// `y = a * x + y` over lists of f32 in Rust: the plain loop, which rustc
// turns into vectors.

fn saxpy(a: f32, x: &[f32], y: &mut [f32]) {
    for (y, x) in y.iter_mut().zip(x) {
        *y += a * x;
    }
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let x: Vec<f32> = (0..n).map(|i| (i % 13) as f32 * 0.25).collect();
    let mut y: Vec<f32> = (0..n).map(|i| (i % 7) as f32).collect();
    for k in 0..200 {
        saxpy(if k % 2 == 0 { 0.5 } else { -0.5 }, &x, &mut y);
    }
    let sum: f64 = y.iter().map(|&v| v as f64).sum();
    println!("{}", sum);
}
