// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in Mk: main.dovy says what it is. Blocks, loops and nodes are known
// by their number, and a search uses again the memory of the one before.

import std.math

const Mod = 1000000007
const None = -1

struct BasicBlock {
    ins: List[int]
    outs: List[int]
}

struct Graph {
    blocks: List[BasicBlock]
}

Graph.Connect(mut self, a: &Arena into self, start: int, end: int): OutOfMemory!void {
    for self.blocks.Len() <= math.Max(start, end) {
        try self.blocks.Push(BasicBlock(ins: List[int].New(a), outs: List[int].New(a)))
    }
    try self.blocks[start].outs.Push(end)
    try self.blocks[end].ins.Push(start)
}

Graph.Diamond(mut self, a: &Arena into self, start: int): OutOfMemory!int {
    try self.Connect(a, start, start + 1)
    try self.Connect(a, start, start + 2)
    try self.Connect(a, start + 1, start + 3)
    try self.Connect(a, start + 2, start + 3)
    return start + 3
}

Graph.Straight(mut self, a: &Arena into self, start: int): OutOfMemory!int {
    try self.Connect(a, start, start + 1)
    return start + 1
}

// A loop around two others, each around a diamond.
Graph.BaseLoop(mut self, a: &Arena into self, start: int): OutOfMemory!int {
    header := try self.Straight(a, start)
    first := try self.Diamond(a, header)
    between := try self.Straight(a, first)
    second := try self.Diamond(a, between)
    footer := try self.Straight(a, second)
    try self.Connect(a, second, between)
    try self.Connect(a, first, header)
    try self.Connect(a, footer, start)
    return try self.Straight(a, footer)
}

Graph.Enlarge(mut self, a: &Arena into self): OutOfMemory!void {
    var n := 2
    for _ in 0..10 {
        try self.Connect(a, 2, n + 1)
        n += 1
        for _ in 0..10 {
            top := n
            n = try self.Straight(a, n)
            for _ in 0..5 { n = try self.BaseLoop(a, n) }
            bottom := try self.Straight(a, n)
            try self.Connect(a, n, top)
            n = bottom
        }
        try self.Connect(a, n, 1)
    }
}

// A loop with the blocks and the loops in it.
struct Loop {
    header: int
    reducible: bool
    blocks: List[int]
    children: List[int]
    parent: int
    nesting: int
    depth: int
}

// The loops found. Loop 0 is the root of all.
struct LoopGraph {
    loops: List[Loop]
}

LoopGraph.New(a: &Arena): OutOfMemory!LoopGraph from a {
    var g := LoopGraph(loops: List[Loop].New(a))
    _ = try g.Add(a, None, true)
    return g
}

LoopGraph.Add(mut self, a: &Arena into self, header: int, reducible: bool): OutOfMemory!int {
    try self.loops.Push(Loop(header, reducible, blocks: List[int].New(a), children: List[int].New(a), parent: None, nesting: 0, depth: 0))
    at := self.loops.Len() - 1
    if header != None { try self.loops[at].blocks.Push(header) }
    return at
}

LoopGraph.SetParent(mut self, child: int, parent: int): OutOfMemory!void {
    self.loops[child].parent = parent
    try self.loops[parent].children.Push(child)
}

LoopGraph.NestFrom(mut self, at: int, depth: int) {
    self.loops[at].depth = depth
    for i in 0..self.loops[at].children.Len() {
        child := self.loops[at].children[i]
        self.NestFrom(child, depth + 1)
        self.loops[at].nesting = math.Max(self.loops[at].nesting, self.loops[child].nesting + 1)
    }
}

LoopGraph.Nest(mut self): OutOfMemory!void {
    for i in 1..self.loops.Len() {
        if self.loops[i].parent == None { try self.SetParent(i, 0) }
    }
    self.NestFrom(0, 0)
}

enum Kind {
    NonHeader
    Reducible
    Own
    Irreducible
}

// What is known of a block, by its number in the depth-first search. Blocks
// of one loop become one: `parent` leads to the block that stands for all.
struct Node {
    parent: int
    block: int
    loop: int
    last: int
    back: List[int]
    others: List[int]
}

struct Finder {
    nodes: List[Node]
    number: List[int]
    pool: List[int]
}

Finder.Prepare(mut self, a: &Arena into self, size: int): OutOfMemory!void {
    for self.nodes.Len() < size {
        try self.nodes.Push(Node(parent: 0, block: None, loop: None, last: 0, back: List[int].New(a), others: List[int].New(a)))
        try self.number.Push(None)
    }
    for i in 0..size {
        n := mut self.nodes[i]
        n.parent = i
        n.block = None
        n.loop = None
        n.back.Clear()
        n.others.Clear()
        self.number[i] = None
    }
}

Finder.Search(mut self, g: &Graph, block: int, current: int): int {
    self.nodes[current].block = block
    self.number[block] = current
    var last := current
    for target in &g.blocks[block].outs {
        if self.number[*target] == None { last = self.Search(g, *target, last + 1) }
    }
    self.nodes[current].last = last
    return last
}

Finder.Find(mut self, start: int): int {
    var root := start
    for self.nodes[root].parent != root { root = self.nodes[root].parent }
    var at := start
    for self.nodes[at].parent != root {
        next := self.nodes[at].parent
        self.nodes[at].parent = root
        at = next
    }
    return root
}

AddNew(list: mut List[int], x: int): OutOfMemory!void {
    for y in &*list {
        if *y == x { return }
    }
    try list.Push(x)
}

// An edge from a block below in the search's tree goes back, and the others
// don't.
Finder.SortEdges(mut self, g: &Graph): OutOfMemory!void {
    for w in 0..g.blocks.Len() {
        n := mut self.nodes[w]
        if n.block == None { continue }
        for start in &g.blocks[n.block].ins {
            v := self.number[*start]
            if v == None { continue }
            if w <= v && v <= n.last {
                try n.back.Push(v)
            } else {
                try AddNew(mut n.others, v)
            }
        }
    }
}

Finder.FindLoops(mut self, a: &Arena into self, g: &Graph, b: &Arena into found, found: mut LoopGraph): OutOfMemory!void {
    size := g.blocks.Len()
    try self.Prepare(a, size)
    _ = self.Search(g, 0, 0)
    try self.SortEdges(g)

    // From the last block to the first, so that inner loops come before the
    // ones around them: goes up from the edges back to `w`, and collects the
    // body of its loop in `pool`.
    var w := size
    for w > 0 {
        w -= 1
        block := self.nodes[w].block
        last := self.nodes[w].last
        if block == None { continue }
        var kind := Kind.NonHeader
        self.pool.Clear()
        for i in 0..self.nodes[w].back.Len() {
            v := self.nodes[w].back[i]
            if v != w {
                root := self.Find(v)
                try self.pool.Push(root)
            } else {
                kind = .Own
            }
        }
        if self.pool.Len() > 0 { kind = .Reducible }
        var at := 0
        for at < self.pool.Len() {
            x := self.pool[at]
            for i in 0..self.nodes[x].others.Len() {
                y := self.Find(self.nodes[x].others[i])
                if y < w || y > last {
                    // Another way into the loop.
                    kind = .Irreducible
                    try AddNew(mut self.nodes[w].others, y)
                } else if y != w {
                    try AddNew(mut self.pool, y)
                }
            }
            at += 1
        }
        if kind == .NonHeader { continue }
        made := try found.Add(b, block, kind != .Irreducible)
        self.nodes[w].loop = made
        for i in 0..self.pool.Len() {
            n := mut self.nodes[self.pool[i]]
            n.parent = w
            if n.loop != None {
                try found.SetParent(n.loop, made)
            } else {
                try found.loops[made].blocks.Push(n.block)
            }
        }
    }
}

Mix(check: int, n: int): int { return (check * 31 + n) % Mod }

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 50 }
    a := sys.arena
    var g := Graph(blocks: List[BasicBlock].New(a))
    _ = try g.BaseLoop(a, 0)
    try g.Connect(a, 0, 2)
    var finder := Finder(nodes: List[Node].New(a), number: List[int].New(a), pool: List[int].New(a))
    var all := try LoopGraph.New(a)
    for _ in 0..30 * size { try finder.FindLoops(a, &g, a, mut all) }
    try g.Enlarge(a)
    try finder.FindLoops(a, &g, a, mut all)
    var again := 0
    for _ in 0..size {
        var b := try Arena.New(sys.heap)
        defer b.Free()
        var loops := try LoopGraph.New(&b)
        try finder.FindLoops(a, &g, &b, mut loops)
        again += loops.loops.Len()
    }
    try all.Nest()
    var check := 0
    for l in &all.loops {
        check = Mix(check, l.depth * 10 + l.nesting)
        check = Mix(check, l.blocks.Len() * 100 + l.children.Len())
        check = Mix(check, l.header * 2 + if l.reducible { 1 } else { 0 })
    }
    found := all.loops.Len()
    blocks := g.blocks.Len()
    deepest := all.loops[0].nesting
    try sys.Print("{found} {blocks} {again} {deepest} {check}\n")
}
