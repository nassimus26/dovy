// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in Rust at its best: four vectors of 4 lanes, each with
// its own running sum, and fused multiply-adds.

use std::arch::x86_64::*;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (a_chunks, a_rest) = a.as_chunks::<16>();
    let (b_chunks, b_rest) = b.as_chunks::<16>();
    // The program is built for x86-64-v3, which has these instructions.
    let lanes: [f64; 4] = unsafe {
        let mut s: [__m256d; 4] = [_mm256_setzero_pd(); 4];
        for (x, y) in a_chunks.iter().zip(b_chunks) {
            for k in 0..4 {
                s[k] = _mm256_fmadd_pd(_mm256_loadu_pd(x[4 * k..].as_ptr()), _mm256_loadu_pd(y[4 * k..].as_ptr()), s[k]);
            }
        }
        std::mem::transmute(_mm256_add_pd(_mm256_add_pd(s[0], s[1]), _mm256_add_pd(s[2], s[3])))
    };
    let rest: f64 = a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum();
    lanes.iter().sum::<f64>() + rest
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
