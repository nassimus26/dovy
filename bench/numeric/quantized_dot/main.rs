// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes in Rust, summed in 32
// bits as main.dovy's lanes are.

fn dot(a: &[i8], b: &[i8]) -> i64 {
    let mut sum: i32 = 0;
    for i in 0..a.len() {
        sum += a[i] as i32 * b[i] as i32;
    }
    sum as i64
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let a: Vec<i8> = (0..n as i64).map(|i| (i % 251 - 125) as i8).collect();
    let b: Vec<i8> = (0..n as i64).map(|i| (i % 241 - 120) as i8).collect();
    let mut total: i64 = 0;
    for _ in 0..1000 {
        total += dot(&a, &b);
    }
    println!("{}", total);
}
