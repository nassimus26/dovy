// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Rust, written as main.dovy is: an order book over the
// standard collections. The shelf is a HashMap from product name to its
// price and stock; SIZE orders from a Lehmer generator look their product
// up by name, sell from its stock or reject the order and take the
// product off the shelf, which the next order for it puts back. Sales go
// to a HashMap of revenue per name, a HashMap from customer to the Vec of
// their order totals, and a HashSet of (customer, product) pairs.

use std::collections::{HashMap, HashSet};

const PRODUCTS: i64 = 1000;

struct Product {
    price: i64,
    stock: i64,
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let customers = size / 10 + 1;
    let mut shelf: HashMap<String, Product> = HashMap::new();
    for k in 0..PRODUCTS {
        shelf.insert(format!("sku-{k}"), Product { price: 1 + k % 97, stock: 50 + k % 50 });
    }
    let mut revenue: HashMap<String, i64> = HashMap::new();
    let mut orders: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut pairs: HashSet<i64> = HashSet::new();
    let (mut rejected, mut removed, mut restocks) = (0, 0, 0);
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let c = x % customers;
        let k = x / 13 % PRODUCTS;
        let qty = 1 + x / 7 % 5;
        let name = format!("sku-{k}");
        let Some(p) = shelf.get_mut(&name) else {
            shelf.insert(name, Product { price: 1 + k % 97, stock: 100 });
            restocks += 1;
            continue;
        };
        if p.stock < qty {
            rejected += 1;
            shelf.remove(&name);
            removed += 1;
            continue;
        }
        p.stock -= qty;
        let total = qty * p.price;
        *revenue.entry(name).or_insert(0) += total;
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
    mine.sort();
    let stock_left: i64 = shelf.values().map(|p| p.stock).sum();
    println!("{} {} {} {}", orders.len(), best, best_spent, mine[mine.len() / 2]);
    println!("{} {} {} {} {}", pairs.len(), rejected, removed, restocks, stock_left);
}
