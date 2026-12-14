// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in Mk, written as main.dovy is: a List of edge Lists, and
// Dijkstra's shortest paths from four sources with std.coll's
// PriorityQueue, stale entries skipped.
import std.coll

struct Edge {
    to: int
    weight: int
}

struct Item {
    dist: int
    node: int
}

impl Eq for Item {
    Eq(&self, other: &Item): bool {
        return self.dist == other.dist
    }
}

impl Ord for Item {
    Less(&self, other: &Item): bool {
        return self.dist < other.dist
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var adj := try List[List[Edge]].WithCapacity(a, n)
    var x := 1
    for _ in 0..n {
        var edges := List[Edge].New(a)
        for _ in 0..4 {
            x = x * 48271 % 2147483647
            try edges.Push(Edge(to: x % n, weight: 1 + x / 7 % 100))
        }
        try adj.Push(edges)
    }
    dist := try a.Slice[int](n)
    var total_reached := 0
    for k in 0..4 {
        source := k * n / 4
        dist.Fill(-1)
        dist[source] = 0
        var scratch := try Arena.New(sys.heap)
        defer scratch.Free()
        var queue := coll.PriorityQueue[Item].New(&scratch)
        try queue.Push(Item(dist: 0, node: source))
        for it := queue.Pop() {
            if it.dist > dist[it.node] {
                continue
            }
            for e in &adj[it.node] {
                nd := it.dist + e.weight
                if dist[e.to] < 0 || nd < dist[e.to] {
                    dist[e.to] = nd
                    try queue.Push(Item(dist: nd, node: e.to))
                }
            }
        }
        var reached := 0
        var total := 0
        var far := 0
        for d in dist {
            if d >= 0 {
                reached += 1
                total += d
                if d > far {
                    far = d
                }
            }
        }
        total_reached += reached
        try sys.Print("{source} {reached} {total} {far}\n", (source, reached, total, far))
    }
    try sys.Print("{total_reached}\n", (total_reached))
}
