// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Rust, written as main.dovy is: format!, the fields collected
// in a Vec, parse.

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let (mut total, mut bytes) = (0i64, 0usize);
    for i in 0..size {
        let line = format!("item-{}:{}", i, i * 7 % 1000);
        bytes += line.len();
        let fields: Vec<&str> = line.split(':').collect();
        total += fields[1].parse::<i64>().unwrap_or(0);
    }
    println!("{} {}", total, bytes);
}
