// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Rust at its best: every line written over one buffer, and the
// field read where it is.

use std::fmt::Write;

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let (mut total, mut bytes) = (0i64, 0usize);
    let mut line = String::new();
    for i in 0..size {
        line.clear();
        write!(line, "item-{}:{}", i, i * 7 % 1000).unwrap();
        bytes += line.len();
        let (_, field) = line.split_once(':').unwrap();
        total += field.parse::<i64>().unwrap_or(0);
    }
    println!("{} {}", total, bytes);
}
