// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Rust, written as main.dovy is.

fn distance(a: &[u8], b: &[u8]) -> i64 {
    let (s, t) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let m = s.len();
    let n = t.len();
    let mut prev: Vec<i64> = (0..=m as i64).collect();
    let mut curr: Vec<i64> = vec![0; m + 1];
    for i in 1..=n {
        curr[0] = i as i64;
        let c = t[i - 1];
        for j in 1..=m {
            let cost = if s[j - 1] == c { 0 } else { 1 };
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[m]
}

fn main() {
    let size: usize = std::env::args().nth(1).map(|s| s.parse().unwrap()).unwrap_or(60);
    let letters = [b'a', b'b', b'c', b'd'];
    let mut words: Vec<Vec<u8>> = Vec::new();
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let len = 8 + x % 57;
        let mut w = Vec::new();
        for _ in 0..len {
            x = x * 48271 % 2147483647;
            w.push(letters[(x % 4) as usize]);
        }
        words.push(w);
    }
    let mut sum: i64 = 0;
    let mut pairs: i64 = 0;
    for i in 0..words.len() {
        for j in i + 1..words.len() {
            sum += distance(&words[i], &words[j]);
            pairs += 1;
        }
    }
    println!("{} {}", pairs, sum);
}
