// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in Rust, written as main.dovy is: threads and bounded
// standard channels.

use std::sync::mpsc::{sync_channel, Receiver};
use std::thread;

fn main() {
    let size: i64 = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let (first_tx, first_rx) = sync_channel::<i64>(64);
    let mut last: Receiver<i64> = first_rx;
    for _ in 0..4 {
        let (tx, rx) = sync_channel::<i64>(64);
        let input = last;
        thread::spawn(move || {
            for v in input {
                tx.send(v + 1).unwrap();
            }
        });
        last = rx;
    }
    thread::spawn(move || {
        for i in 0..size {
            first_tx.send(i).unwrap();
        }
    });
    let sum: i64 = last.iter().sum();
    println!("{}", sum);
}
