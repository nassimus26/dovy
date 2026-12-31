// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Rust at its best: the standard library's stable sort for the records
// and its unstable one for the numbers, both in place.

#[derive(Clone, Copy)]
struct Record {
    id: i64,
    score: i64,
}

fn main() {
    let size: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut x: i64 = 1;
    let mut records = Vec::with_capacity(size);
    let mut numbers = Vec::with_capacity(size);
    for i in 0..size {
        x = x * 48271 % 2147483647;
        records.push(Record { id: i as i64, score: x % 1000 });
        numbers.push(x);
    }
    records.sort_by_key(|r| r.score);
    let mut check = 0i64;
    for r in &records {
        check = (check * 31 + r.id) % 1000000007;
    }
    numbers.sort_unstable();
    println!("{} {} {} {}", check, numbers[0], numbers[size / 2], numbers[size - 1]);
}
