// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Rust, written as main.dovy is, with the standard stable sort.

#[derive(Clone, Copy)]
struct Record {
    id: i64,
    score: i64,
}

fn main() {
    let size: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut x: i64 = 1;
    let mut records = Vec::new();
    let mut numbers = Vec::new();
    for i in 0..size {
        x = x * 48271 % 2147483647;
        records.push(Record { id: i as i64, score: x % 1000 });
        numbers.push(x);
    }
    let mut by_score = records.clone();
    by_score.sort_by_key(|r| r.score);
    let mut check = 0i64;
    for r in &by_score {
        check = (check * 31 + r.id) % 1000000007;
    }
    let mut sorted = numbers.clone();
    sorted.sort();
    println!("{} {} {} {}", check, sorted[0], sorted[size / 2], sorted[size - 1]);
}
