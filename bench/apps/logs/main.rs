// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Rust, written as main.dovy is: split, a HashMap of route
// structs, a sorted Vec of latencies.

use std::collections::HashMap;
use std::fmt::Write;

#[derive(Default)]
struct Route {
    name: String,
    count: i64,
    errors: i64,
    total: i64,
    worst: i64,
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
        write!(text, "2026-12-11T{:02}:{:02}:{:02}Z host-{} ", second / 3600, second / 60 % 60, second % 60, x % 20).unwrap();
        text.push_str(methods[(x / 20 % 6) as usize]);
        text.push(' ');
        text.push_str(path);
        if path.starts_with("/api/") {
            write!(text, "/{}", x / 720 % 100000).unwrap();
        }
        writeln!(text, " {status} {micros}").unwrap();
    }
    text
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let text = log(size);
    let mut routes: HashMap<String, Route> = HashMap::new();
    let mut hosts: HashMap<String, i64> = HashMap::new();
    let mut hours = [0i64; 24];
    let mut latencies: Vec<i64> = Vec::new();
    let mut errors = 0i64;
    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(' ').collect();
        let parts: Vec<&str> = fields[3].split('/').collect();
        let path = if parts.len() == 4 { format!("/{}/{}/:id", parts[1], parts[2]) } else { fields[3].to_string() };
        let key = format!("{} {}", fields[2], path);
        let status: i32 = fields[4].parse().unwrap();
        let micros: i64 = fields[5].parse().unwrap();
        let route = routes.entry(key).or_insert_with_key(|k| Route { name: k.clone(), ..Default::default() });
        route.count += 1;
        route.total += micros;
        if micros > route.worst {
            route.worst = micros;
        }
        if status >= 500 {
            route.errors += 1;
            errors += 1;
            *hosts.entry(fields[1].to_string()).or_insert(0) += 1;
        }
        let hour: usize = fields[0][11..13].parse().unwrap();
        hours[hour] += 1;
        latencies.push(micros);
    }
    latencies.sort();
    let n = latencies.len();
    println!("{} {} {} {} {}", n, routes.len(), errors, latencies[n / 2], latencies[n * 99 / 100]);
    let mut busiest: Vec<&Route> = routes.values().collect();
    busiest.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    for r in busiest.iter().take(5) {
        println!("{} {} {} {} {}", r.name, r.count, r.errors, r.total / r.count, r.worst);
    }
    let (mut worst_host, mut worst_count) = ("", 0i64);
    for (host, &c) in &hosts {
        if c > worst_count || (c == worst_count && host.as_str() < worst_host) {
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
