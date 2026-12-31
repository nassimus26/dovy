// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping a list of f32 in place in Rust: the plain loop, which rustc turns
// into vectors.

fn clamp_all(xs: &mut [f32], lo: f32, hi: f32) {
    for x in xs {
        *x = x.max(lo).min(hi);
    }
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut xs: Vec<f32> = (0..n).map(|i| (i % 23) as f32 - 11.0).collect();
    let mut total = 0.0f64;
    for k in 0..200 {
        let bound = (10 - k % 10) as f32;
        clamp_all(&mut xs, -bound, bound);
        total += xs[k % n] as f64;
    }
    let sum: f64 = xs.iter().map(|&x| x as f64).sum();
    println!("{}\n{}", total, sum);
}
