// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Rust at its best: main.rs with the name made in one buffer.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

// The standard map with a cheap hash, as the other languages have, in place of
// Rust's default one, which is made to resist attacks.
type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fast>>;
type Set<T> = HashSet<T, BuildHasherDefault<Fast>>;

#[derive(Clone, Copy, Default)]
struct Fast(u64);

impl Fast {
    fn add(&mut self, word: u64) {
        let wide = (self.0 ^ word) as u128 * 0x9E37_79B9_7F4A_7C15_u128;
        self.0 = (wide >> 64) as u64 ^ wide as u64;
    }
}

impl Hasher for Fast {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.add(u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]));
        }
        let mut last = bytes.len() as u64;
        for &b in chunks.remainder() {
            last = last << 8 | b as u64;
        }
        self.add(last);
    }
    fn write_u8(&mut self, _: u8) {}
    fn write_i64(&mut self, v: i64) {
        self.add(v as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

const PRODUCTS: i64 = 1000;

struct Product {
    price: i64,
    stock: i64,
}

// Appends `v` in decimal.
fn digits(out: &mut String, v: i64) {
    let mut buf = [0u8; 20];
    let mut at = 20;
    let mut u = v.unsigned_abs();
    loop {
        at -= 1;
        buf[at] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if v < 0 {
        out.push('-');
    }
    out.push_str(std::str::from_utf8(&buf[at..]).unwrap());
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let customers = size / 10 + 1;
    let mut shelf: Map<String, Product> = Map::default();
    for k in 0..PRODUCTS {
        shelf.insert(format!("sku-{k}"), Product { price: 1 + k % 97, stock: 50 + k % 50 });
    }
    let mut revenue: Map<String, i64> = Map::default();
    let mut orders: Map<i64, Vec<i64>> = Map::default();
    let mut pairs: Set<i64> = Set::default();
    let (mut rejected, mut removed, mut restocks) = (0, 0, 0);
    let mut name = String::new();
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let c = x % customers;
        let k = x / 13 % PRODUCTS;
        let qty = 1 + x / 7 % 5;
        name.clear();
        name.push_str("sku-");
        digits(&mut name, k);
        let Some(p) = shelf.get_mut(name.as_str()) else {
            shelf.insert(name.clone(), Product { price: 1 + k % 97, stock: 100 });
            restocks += 1;
            continue;
        };
        if p.stock < qty {
            rejected += 1;
            shelf.remove(name.as_str());
            removed += 1;
            continue;
        }
        p.stock -= qty;
        let total = qty * p.price;
        match revenue.get_mut(name.as_str()) {
            Some(r) => *r += total,
            None => {
                revenue.insert(name.clone(), total);
            }
        }
        orders.entry(c).or_default().push(total);
        pairs.insert(c * PRODUCTS + k);
    }
    let mut ranked: Vec<(&String, &i64)> = revenue.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (name, r) in ranked.iter().take(3) {
        println!("{name} {r}");
    }
    let (mut best, mut best_spent) = (-1i64, -1i64);
    for (&c, totals) in &orders {
        let spent: i64 = totals.iter().sum();
        if spent > best_spent || (spent == best_spent && c < best) {
            best = c;
            best_spent = spent;
        }
    }
    let mut mine = orders[&best].clone();
    mine.sort_unstable();
    let stock_left: i64 = shelf.values().map(|p| p.stock).sum();
    println!("{} {} {} {}", orders.len(), best, best_spent, mine[mine.len() / 2]);
    println!("{} {} {} {} {}", pairs.len(), rejected, removed, restocks, stock_left);
}
