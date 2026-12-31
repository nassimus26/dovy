// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Rust at its best: the nodes of a tree live side by side
// in one Vec and name their children by position, so a tree is let go all at
// once.

struct Node { left: u32, right: u32 }

const NONE: u32 = u32::MAX;

fn make(pool: &mut Vec<Node>, depth: i32) -> u32 {
    let node = if depth == 0 {
        Node { left: NONE, right: NONE }
    } else {
        let left = make(pool, depth - 1);
        Node { left, right: make(pool, depth - 1) }
    };
    pool.push(node);
    pool.len() as u32 - 1
}

fn check(pool: &[Node], at: u32) -> i64 {
    let node = &pool[at as usize];
    let mut n = 1;
    if node.left != NONE {
        n += check(pool, node.left);
    }
    if node.right != NONE {
        n += check(pool, node.right);
    }
    n
}

fn tree(pool: &mut Vec<Node>, depth: i32) -> i64 {
    pool.clear();
    let root = make(pool, depth);
    check(pool, root)
}

fn main() {
    let size: i32 = std::env::args().nth(1).map_or(10, |s| s.parse().unwrap());
    let max_depth = size.max(6);
    let mut pool = Vec::with_capacity(2 << (max_depth + 1));
    println!("stretch tree of depth {}\t check: {}", max_depth + 1, tree(&mut pool, max_depth + 1));
    let mut long_pool = Vec::with_capacity(2 << max_depth);
    let long_lived = make(&mut long_pool, max_depth);
    let mut depth = 4;
    while depth <= max_depth {
        let iterations = 1i64 << (max_depth - depth + 4);
        let mut total = 0;
        for _ in 0..iterations {
            total += tree(&mut pool, depth);
        }
        println!("{}\t trees of depth {}\t check: {}", iterations, depth, total);
        depth += 2;
    }
    println!("long lived tree of depth {}\t check: {}", max_depth, check(&long_pool, long_lived));
}
