// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in Rust, the loop of main.dovy.

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let (mut x, mut inside, mut under) = (1i64, 0i64, 0i64);
    let mut distance = 0.0f64;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let u = x as f64 / 2147483647.0;
        x = x * 48271 % 2147483647;
        let v = x as f64 / 2147483647.0;
        let d2 = u * u + v * v;
        if d2 < 1.0 {
            inside += 1;
            distance += d2.sqrt();
        }
        if v < u * u {
            under += 1;
        }
    }
    let pi = 4.0 * inside as f64 / size as f64;
    println!("{} {:?} {:?} {}", inside, pi, distance, under);
}
