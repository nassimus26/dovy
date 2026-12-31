// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in Rust at its best: four vectors of 8 lanes, each with
// its own running sum, and fused multiply-adds.

use std::arch::x86_64::*;

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (a_chunks, a_rest) = a.as_chunks::<32>();
    let (b_chunks, b_rest) = b.as_chunks::<32>();
    // The program is built for x86-64-v3, which has these instructions.
    let lanes: [f32; 8] = unsafe {
        let mut s: [__m256; 4] = [_mm256_setzero_ps(); 4];
        for (x, y) in a_chunks.iter().zip(b_chunks) {
            for k in 0..4 {
                s[k] = _mm256_fmadd_ps(_mm256_loadu_ps(x[8 * k..].as_ptr()), _mm256_loadu_ps(y[8 * k..].as_ptr()), s[k]);
            }
        }
        std::mem::transmute(_mm256_add_ps(_mm256_add_ps(s[0], s[1]), _mm256_add_ps(s[2], s[3])))
    };
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum();
    lanes.iter().sum::<f32>() + rest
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
