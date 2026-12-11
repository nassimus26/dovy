// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Rust: three Vec<f64>, the same three loops, the inner one over
// the two rows as slices, as Rust code is written.

fn main() {
    let n: usize = std::env::args().nth(1).map_or(20, |s| s.parse().unwrap());
    let a: Vec<f64> = (0..n * n).map(|i| (i % 7 + 1) as f64).collect();
    let b: Vec<f64> = (0..n * n).map(|i| (i % 5) as f64 - 1.0).collect();
    let mut c = vec![0.0f64; n * n];
    for i in 0..n {
        for k in 0..n {
            let x = a[i * n + k];
            let row = &b[k * n..(k + 1) * n];
            for (cj, bj) in c[i * n..(i + 1) * n].iter_mut().zip(row) {
                *cj += x * bj;
            }
        }
    }
    let sum: f64 = c.iter().sum();
    let mut trace = 0.0;
    for i in 0..n {
        trace += c[i * n + i];
    }
    println!("{} {}", sum as i64, trace as i64);
}
