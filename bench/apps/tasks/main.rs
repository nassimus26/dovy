// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in Rust, written as main.dovy is. Rust's standard library has no
// lightweight tasks, so the SIZE jobs go to one thread per core, which
// take the next job number from an atomic counter and send each Collatz
// length on a bounded channel of 1024 (sync_channel), while the main
// thread receives every result.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::thread;

fn collatz(mut n: i64) -> i64 {
    let mut steps = 0;
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 };
        steps += 1;
    }
    steps
}

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let (tx, rx) = sync_channel::<i64>(1024);
    let next = Arc::new(AtomicI64::new(0));
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    let mut workers = Vec::new();
    for _ in 0..cores {
        let tx = tx.clone();
        let next = next.clone();
        workers.push(thread::spawn(move || loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= size {
                return;
            }
            tx.send(collatz(i + 1)).unwrap();
        }));
    }
    drop(tx);
    let (mut total, mut longest) = (0i64, 0i64);
    for _ in 0..size {
        let steps = rx.recv().unwrap();
        total += steps;
        longest = longest.max(steps);
    }
    for w in workers {
        w.join().unwrap();
    }
    println!("{} {}", total, longest);
}
