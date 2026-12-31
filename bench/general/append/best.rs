// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Rust at its best: the pieces written straight into the text, and
// the sevens counted over its bytes.

use std::fmt::Write;

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut text = String::new();
    for i in 0..size {
        write!(text, "x{i},").unwrap();
    }
    let sevens = text.bytes().filter(|&c| c == b'7').count();
    println!("{} {}", text.len(), sevens);
}
