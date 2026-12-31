// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in Rust at its best: the terms of a row four at a time.

use std::arch::x86_64::*;

fn multiply<const TRANSPOSED: bool>(v: &[f64], out: &mut [f64]) {
    let n = v.len();
    for (i, o) in out.iter_mut().enumerate() {
        let (chunks, rest) = v.as_chunks::<4>();
        // The program is built for x86-64-v3, which has these instructions.
        let mut total = unsafe {
            let (one, half, four) = (_mm256_set1_pd(1.0), _mm256_set1_pd(0.5), _mm256_set1_pd(4.0));
            let row = _mm256_set1_pd(i as f64);
            let mut column = _mm256_setr_pd(0.0, 1.0, 2.0, 3.0);
            let mut sum = _mm256_setzero_pd();
            for x in chunks {
                let d = _mm256_add_pd(row, column);
                let a = _mm256_mul_pd(_mm256_mul_pd(d, _mm256_add_pd(d, one)), half);
                let a = _mm256_add_pd(_mm256_add_pd(a, if TRANSPOSED { column } else { row }), one);
                sum = _mm256_add_pd(sum, _mm256_div_pd(_mm256_loadu_pd(x.as_ptr()), a));
                column = _mm256_add_pd(column, four);
            }
            let lanes: [f64; 4] = std::mem::transmute(sum);
            lanes[0] + lanes[1] + lanes[2] + lanes[3]
        };
        for (j, x) in (n - rest.len()..).zip(rest) {
            total += x / ((i + j) * (i + j + 1) / 2 + if TRANSPOSED { j } else { i } + 1) as f64;
        }
        *o = total;
    }
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let (mut u, mut v, mut tmp) = (vec![1.0; n], vec![0.0; n], vec![0.0; n]);
    for _ in 0..10 {
        multiply::<false>(&u, &mut tmp);
        multiply::<true>(&tmp, &mut v);
        multiply::<false>(&v, &mut tmp);
        multiply::<true>(&tmp, &mut u);
    }
    let vbv: f64 = u.iter().zip(&v).map(|(a, b)| a * b).sum();
    let vv: f64 = v.iter().map(|a| a * a).sum();
    println!("{}", (vbv / vv).sqrt());
}
