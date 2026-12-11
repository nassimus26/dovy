// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Rust, written as main.dovy is: a String built piece by piece,
// a Vec<String> of its words, a HashMap of counts.

use std::collections::HashMap;

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let syllables = ["ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"];
    let mut text = String::new();
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let parts = 1 + x % 3;
        let mut y = x;
        for _ in 0..parts {
            text.push_str(syllables[(y % 12) as usize]);
            y /= 12;
        }
        text.push(' ');
    }
    let words: Vec<String> = text.trim().split(' ').map(String::from).collect();
    let mut counts: HashMap<String, i64> = HashMap::new();
    for w in &words {
        *counts.entry(w.clone()).or_insert(0) += 1;
    }
    let (mut best, mut once) = (0i64, 0usize);
    for (word, &n) in &counts {
        if n > best {
            best = n;
        }
        if n == 1 {
            once += word.len();
        }
    }
    let upper = words.iter().map(|w| w.to_uppercase()).filter(|w| w.starts_with("KA")).count();
    println!("{} {} {} {} {}", words.len(), counts.len(), best, once, upper);
}
