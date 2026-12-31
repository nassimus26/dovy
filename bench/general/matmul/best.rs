// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Rust at its best: main.rs's three loops, with four turns of the
// middle one done together, so that a row of `c` is read and written once
// for the four.

fn main() {
    let n: usize = std::env::args().nth(1).map_or(20, |s| s.parse().unwrap());
    let a: Vec<f64> = (0..n * n).map(|i| (i % 7 + 1) as f64).collect();
    let b: Vec<f64> = (0..n * n).map(|i| (i % 5) as f64 - 1.0).collect();
    let mut c = vec![0.0f64; n * n];
    for (c, a) in c.chunks_exact_mut(n).zip(a.chunks_exact(n)) {
        let (fours, rest) = a.as_chunks::<4>();
        let mut rows = b.chunks_exact(n);
        for x in fours {
            let b: [&[f64]; 4] = std::array::from_fn(|_| rows.next().unwrap());
            for (j, c) in c.iter_mut().enumerate() {
                *c = x[3].mul_add(b[3][j], x[2].mul_add(b[2][j], x[1].mul_add(b[1][j], x[0].mul_add(b[0][j], *c))));
            }
        }
        for (x, b) in rest.iter().zip(rows) {
            for (c, b) in c.iter_mut().zip(b) {
                *c += x * b;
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
