// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Rust at its best: every word a slice of the text, the standard
// map with a cheaper hash, and the upper-case copies written over one
// buffer.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

// FNV-1a, for short text: the standard map's own hash is made to resist
// chosen keys, which a program counting its own words doesn't need.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Fnv {
        Fnv(14695981039346656037)
    }
}

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(1099511628211);
        }
    }
}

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
    let words: Vec<&str> = text.trim().split(' ').collect();
    let mut counts: HashMap<&str, i64, BuildHasherDefault<Fnv>> = HashMap::default();
    for &w in &words {
        *counts.entry(w).or_insert(0) += 1;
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
    let mut buffer = String::new();
    let mut upper = 0;
    for w in &words {
        buffer.clear();
        buffer.push_str(w);
        buffer.make_ascii_uppercase();
        if buffer.starts_with("KA") {
            upper += 1;
        }
    }
    println!("{} {} {} {} {}", words.len(), counts.len(), best, once, upper);
}
