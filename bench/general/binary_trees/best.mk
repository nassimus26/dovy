// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Mk at its best: the nodes of a tree live side by side in
// one slice and name their children by position, so a tree is let go all at
// once.

struct Node {
    left: i32
    right: i32
}

struct Pool {
    nodes: mut []Node
    used: int
}

Make(p: mut Pool, depth: int): i32 {
    n := if depth == 0 {
        Node(left: -1, right: -1)
    } else {
        l := Make(mut p, depth - 1)
        Node(left: l, right: Make(mut p, depth - 1))
    }
    at := p.used
    p.nodes[at] = n
    p.used = at + 1
    return Cast[i32](at)
}

Check(nodes: []Node, at: i32): i64 {
    n := nodes[at]
    var c: i64 = 1
    if n.left >= 0 {
        c += Check(nodes, n.left)
    }
    if n.right >= 0 {
        c += Check(nodes, n.right)
    }
    return c
}

Tree(p: mut Pool, depth: int): i64 {
    p.used = 0
    root := Make(mut p, depth)
    return Check(p.nodes[..], root)
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    var max_depth := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 10 }
    if max_depth < 6 {
        max_depth = 6
    }
    var pool := Pool(nodes: try sys.arena.Slice[Node](2 << (max_depth + 1)), used: 0)
    stretch_check := Tree(mut pool, max_depth + 1)
    try sys.Print("stretch tree of depth {d}\t check: {stretch_check}\n", (d: max_depth + 1, stretch_check))
    var long_pool := Pool(nodes: try sys.arena.Slice[Node](2 << max_depth), used: 0)
    long_lived := Make(mut long_pool, max_depth)
    var depth := 4
    for depth <= max_depth {
        iterations := 1 << (max_depth - depth + 4)
        var total: i64 = 0
        for _ in 0..iterations {
            total += Tree(mut pool, depth)
        }
        try sys.Print("{iterations}\t trees of depth {depth}\t check: {total}\n", (iterations, depth, total))
        depth += 2
    }
    try sys.Print("long lived tree of depth {max_depth}\t check: {c}\n", (max_depth, c: Check(long_pool.nodes[..], long_lived)))
}
