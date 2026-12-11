// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Rust, written as main.dovy is: a String grown with `+=`.

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let mut text = String::new();
    for i in 0..size {
        text += &format!("x{i},");
    }
    let sevens = text.chars().filter(|c| *c == '7').count();
    println!("{} {}", text.len(), sevens);
}
