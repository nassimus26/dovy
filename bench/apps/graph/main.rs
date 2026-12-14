// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in Rust, written as main.dovy is: a Vec of edge Vecs, and
// Dijkstra's shortest paths from four sources with the standard
// library's BinaryHeap, stale entries skipped.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

fn main() {
    let n: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut adj: Vec<Vec<(usize, i64)>> = vec![Vec::new(); n as usize];
    let mut x: i64 = 1;
    for u in 0..n as usize {
        for _ in 0..4 {
            x = x * 48271 % 2147483647;
            adj[u].push(((x % n) as usize, 1 + x / 7 % 100));
        }
    }
    let mut total_reached = 0;
    for k in 0..4 {
        let source = (k * n / 4) as usize;
        let mut dist = vec![-1i64; n as usize];
        dist[source] = 0;
        let mut heap = BinaryHeap::new();
        heap.push(Reverse((0i64, source)));
        while let Some(Reverse((d, u))) = heap.pop() {
            if d > dist[u] {
                continue;
            }
            for &(v, w) in &adj[u] {
                let nd = d + w;
                if dist[v] < 0 || nd < dist[v] {
                    dist[v] = nd;
                    heap.push(Reverse((nd, v)));
                }
            }
        }
        let (mut reached, mut total, mut far) = (0i64, 0i64, 0i64);
        for &d in &dist {
            if d >= 0 {
                reached += 1;
                total += d;
                far = far.max(d);
            }
        }
        total_reached += reached;
        println!("{} {} {} {}", source, reached, total, far);
    }
    println!("{}", total_reached);
}
