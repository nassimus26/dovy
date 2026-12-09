// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Rust, written as main.dovy is: boxed nodes, freed when
// the last owner goes.

struct Node {
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
}

fn make(depth: i32) -> Box<Node> {
    if depth == 0 {
        Box::new(Node { left: None, right: None })
    } else {
        Box::new(Node { left: Some(make(depth - 1)), right: Some(make(depth - 1)) })
    }
}

fn check(node: &Node) -> i64 {
    let mut n = 1;
    if let Some(l) = &node.left {
        n += check(l);
    }
    if let Some(r) = &node.right {
        n += check(r);
    }
    n
}

fn main() {
    let size: i32 = std::env::args().nth(1).map_or(10, |s| s.parse().unwrap());
    let max_depth = size.max(6);
    println!("stretch tree of depth {}\t check: {}", max_depth + 1, check(&make(max_depth + 1)));
    let long_lived = make(max_depth);
    let mut depth = 4;
    while depth <= max_depth {
        let iterations = 1i64 << (max_depth - depth + 4);
        let mut total = 0;
        for _ in 0..iterations {
            total += check(&make(depth));
        }
        println!("{}\t trees of depth {}\t check: {}", iterations, depth, total);
        depth += 2;
    }
    println!("long lived tree of depth {}\t check: {}", max_depth, check(&long_lived));
}
