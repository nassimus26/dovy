// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Rust: two Vec<Vec<f64>>, the same loops, the rows borrowed
// once for the inner loop, as Rust code is written.

fn main() {
    let n: usize = std::env::args().nth(1).map_or(20, |s| s.parse().unwrap());
    let mut grid: Vec<Vec<f64>> =
        (0..n).map(|i| (0..n).map(|j| ((i * 31 + j * 17) % 10) as f64).collect()).collect();
    let mut next: Vec<Vec<f64>> = vec![vec![0.0; n]; n];
    for _ in 0..20 {
        for i in 1..n - 1 {
            let (up, here, down) = (&grid[i - 1], &grid[i], &grid[i + 1]);
            let out = &mut next[i];
            for j in 1..n - 1 {
                out[j] = (up[j] + down[j] + here[j - 1] + here[j + 1] + here[j]) * 0.2;
            }
        }
        std::mem::swap(&mut grid, &mut next);
    }
    let mut sum = 0.0;
    for row in &grid {
        for v in row {
            sum += v;
        }
    }
    println!("{}", sum);
    println!("{}", grid[n / 2][n / 2]);
}
