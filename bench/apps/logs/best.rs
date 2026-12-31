// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Rust at its best: the fields without a list for each line, the key
// made in one buffer, the numbers written by hand.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

// The standard map with a cheap hash, as the other languages have, in place of
// Rust's default one, which is made to resist attacks.
type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fast>>;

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

#[derive(Default)]
struct Route {
    name: String,
    count: i64,
    errors: i64,
    total: i64,
    worst: i64,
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

fn two(out: &mut String, v: i64) {
    out.push((b'0' + (v / 10) as u8) as char);
    out.push((b'0' + (v % 10) as u8) as char);
}

fn log(size: i64) -> String {
    let methods = ["GET", "GET", "GET", "POST", "PUT", "DELETE"];
    let paths = ["/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"];
    let mut text = String::new();
    let mut x: i64 = 1;
    for i in 0..size {
        x = x * 48271 % 2147483647;
        let second = i * 86400 / size;
        let path = paths[(x / 120 % 6) as usize];
        let roll = x / 7 % 100;
        let status = if roll < 90 { 200 } else if roll < 94 { 404 } else if roll < 97 { 500 } else { 503 };
        let micros = 100 + x / 3 % 5000 + if status >= 500 { 20000 } else { 0 };
        text.push_str("2026-12-11T");
        two(&mut text, second / 3600);
        text.push(':');
        two(&mut text, second / 60 % 60);
        text.push(':');
        two(&mut text, second % 60);
        text.push_str("Z host-");
        digits(&mut text, x % 20);
        text.push(' ');
        text.push_str(methods[(x / 20 % 6) as usize]);
        text.push(' ');
        text.push_str(path);
        if path.starts_with("/api/") {
            text.push('/');
            digits(&mut text, x / 720 % 100000);
        }
        text.push(' ');
        digits(&mut text, status);
        text.push(' ');
        digits(&mut text, micros);
        text.push('\n');
    }
    text
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let text = log(size);
    let mut routes: Map<String, Route> = Map::default();
    let mut hosts: Map<&str, i64> = Map::default();
    let mut hours = [0i64; 24];
    let mut latencies: Vec<i64> = Vec::new();
    let mut errors = 0i64;
    let mut key = String::new();
    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        let mut fields = [""; 6];
        for (f, part) in fields.iter_mut().zip(line.split(' ')) {
            *f = part;
        }
        let path = fields[3];
        key.clear();
        key.push_str(fields[2]);
        key.push(' ');
        let mut slashes = path.match_indices('/').map(|(i, _)| i);
        match (slashes.nth(2), slashes.next()) {
            // An id after two names makes the path a route.
            (Some(third), None) => {
                key.push_str(&path[..third]);
                key.push_str("/:id");
            }
            _ => key.push_str(path),
        }
        let status: i32 = fields[4].parse().unwrap();
        let micros: i64 = fields[5].parse().unwrap();
        if !routes.contains_key(key.as_str()) {
            routes.insert(key.clone(), Route { name: key.clone(), ..Default::default() });
        }
        let route = routes.get_mut(key.as_str()).unwrap();
        route.count += 1;
        route.total += micros;
        if micros > route.worst {
            route.worst = micros;
        }
        if status >= 500 {
            route.errors += 1;
            errors += 1;
            *hosts.entry(fields[1]).or_insert(0) += 1;
        }
        let hour: usize = fields[0][11..13].parse().unwrap();
        hours[hour] += 1;
        latencies.push(micros);
    }
    latencies.sort_unstable();
    let n = latencies.len();
    println!("{} {} {} {} {}", n, routes.len(), errors, latencies[n / 2], latencies[n * 99 / 100]);
    let mut busiest: Vec<&Route> = routes.values().collect();
    busiest.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    for r in busiest.iter().take(5) {
        println!("{} {} {} {} {}", r.name, r.count, r.errors, r.total / r.count, r.worst);
    }
    let (mut worst_host, mut worst_count) = ("", 0i64);
    for (&host, &c) in &hosts {
        if c > worst_count || (c == worst_count && host < worst_host) {
            worst_host = host;
            worst_count = c;
        }
    }
    let mut hour = 0;
    for h in 0..24 {
        if hours[h] > hours[hour] {
            hour = h;
        }
    }
    println!("{} {} {} {}", worst_host, worst_count, hour, hours[hour]);
}
