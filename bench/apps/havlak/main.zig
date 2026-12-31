// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in Zig: main.dovy says what it is. Blocks, loops and nodes are known
// by their number, and a search uses again the memory of the one before.

const std = @import("std");
const Allocator = std.mem.Allocator;
const mod = 1000000007;
const none = std.math.maxInt(u32);
const List = std.ArrayList(u32);

const BasicBlock = struct { in: List = .empty, out: List = .empty };

const Graph = struct {
    gpa: Allocator,
    blocks: std.ArrayList(BasicBlock) = .empty,

    fn connect(g: *Graph, from: u32, to: u32) !void {
        const count = @max(from, to) + 1;
        if (g.blocks.items.len < count) try g.blocks.appendNTimes(g.gpa, .{}, count - g.blocks.items.len);
        try g.blocks.items[from].out.append(g.gpa, to);
        try g.blocks.items[to].in.append(g.gpa, from);
    }

    fn diamond(g: *Graph, start: u32) !u32 {
        try g.connect(start, start + 1);
        try g.connect(start, start + 2);
        try g.connect(start + 1, start + 3);
        try g.connect(start + 2, start + 3);
        return start + 3;
    }

    fn straight(g: *Graph, start: u32) !u32 {
        try g.connect(start, start + 1);
        return start + 1;
    }

    /// A loop around two others, each around a diamond.
    fn baseLoop(g: *Graph, from: u32) !u32 {
        const header = try g.straight(from);
        const first = try g.diamond(header);
        const between = try g.straight(first);
        const second = try g.diamond(between);
        const footer = try g.straight(second);
        try g.connect(second, between);
        try g.connect(first, header);
        try g.connect(footer, from);
        return g.straight(footer);
    }

    fn enlarge(g: *Graph) !void {
        var n: u32 = 2;
        for (0..10) |_| {
            try g.connect(2, n + 1);
            n += 1;
            for (0..10) |_| {
                const top = n;
                n = try g.straight(n);
                for (0..5) |_| n = try g.baseLoop(n);
                const bottom = try g.straight(n);
                try g.connect(n, top);
                n = bottom;
            }
            try g.connect(n, 1);
        }
    }
};

/// A loop with the blocks and the loops in it.
const Loop = struct {
    blocks: List = .empty,
    children: List = .empty,
    header: u32,
    parent: u32 = none,
    nesting: u32 = 0,
    depth: u32 = 0,
    reducible: bool,
};

/// The loops found. Loop 0 is the root of all.
const LoopGraph = struct {
    gpa: Allocator,
    loops: std.ArrayList(Loop) = .empty,

    fn init(gpa: Allocator) !LoopGraph {
        var g: LoopGraph = .{ .gpa = gpa };
        try g.loops.append(gpa, .{ .header = none, .reducible = true });
        return g;
    }

    fn setParent(g: *LoopGraph, child: u32, parent: u32) !void {
        g.loops.items[child].parent = parent;
        try add(g.gpa, &g.loops.items[parent].children, child);
    }

    fn nestFrom(g: *LoopGraph, at: u32, depth: u32) void {
        const loop = &g.loops.items[at];
        loop.depth = depth;
        for (loop.children.items) |child| {
            g.nestFrom(child, depth + 1);
            loop.nesting = @max(loop.nesting, g.loops.items[child].nesting + 1);
        }
    }

    fn nest(g: *LoopGraph) !void {
        for (1..g.loops.items.len) |i| {
            if (g.loops.items[i].parent == none) try g.setParent(@intCast(i), 0);
        }
        g.nestFrom(0, 0);
    }
};

/// What is known of a block, by its number in the depth-first search. Blocks
/// of one loop become one: `parent` leads to the block that stands for all.
const Node = struct {
    parent: u32,
    block: u32 = none,
    loop: u32 = none,
    last: u32 = 0,
    back: List = .empty,
    others: List = .empty,
};

const Finder = struct {
    gpa: Allocator,
    graph: *const Graph,
    nodes: []Node = &.{},
    number: []u32 = &.{},
    pool: List = .empty,

    fn search(f: *Finder, block: u32, current: u32) u32 {
        f.nodes[current].block = block;
        f.number[block] = current;
        var last = current;
        for (f.graph.blocks.items[block].out.items) |target| {
            if (f.number[target] == none) last = f.search(target, last + 1);
        }
        f.nodes[current].last = last;
        return last;
    }

    fn find(f: *Finder, start: u32) u32 {
        var root = start;
        while (f.nodes[root].parent != root) root = f.nodes[root].parent;
        var at = start;
        while (f.nodes[at].parent != root) {
            const next = f.nodes[at].parent;
            f.nodes[at].parent = root;
            at = next;
        }
        return root;
    }

    fn findLoops(f: *Finder, found: *LoopGraph) !void {
        const gpa = f.gpa;
        const graph = f.graph;
        const size = graph.blocks.items.len;
        if (f.nodes.len < size) {
            f.nodes = try gpa.alloc(Node, size);
            @memset(f.nodes, .{ .parent = none });
            f.number = try gpa.alloc(u32, size);
        }
        const nodes = f.nodes;
        for (nodes, 0..) |*n, i| {
            n.back.clearRetainingCapacity();
            n.others.clearRetainingCapacity();
            n.* = .{ .parent = @intCast(i), .back = n.back, .others = n.others };
        }
        @memset(f.number, none);
        _ = f.search(0, 0);

        // An edge from a block below in the search's tree goes back, and the
        // others don't.
        for (nodes, 0..) |*n, w| {
            if (n.block == none) continue;
            for (graph.blocks.items[n.block].in.items) |from| {
                const v = f.number[from];
                if (v == none) continue;
                if (w <= v and v <= n.last) try add(gpa, &n.back, v) else try addNew(gpa, &n.others, v);
            }
        }

        // From the last block to the first, so that inner loops come before the
        // ones around them: goes up from the edges back to `w`, and collects the
        // body of its loop in `pool`.
        const pool = &f.pool;
        var w: u32 = @intCast(size);
        while (w > 0) {
            w -= 1;
            const head = &nodes[w];
            if (head.block == none) continue;
            var kind: enum { non_header, reducible, self, irreducible } = .non_header;
            pool.clearRetainingCapacity();
            for (head.back.items) |v| {
                if (v != w) try pool.append(gpa, f.find(v)) else kind = .self;
            }
            if (pool.items.len > 0) kind = .reducible;
            var at: usize = 0;
            while (at < pool.items.len) : (at += 1) {
                for (nodes[pool.items[at]].others.items) |other| {
                    const y = f.find(other);
                    if (y < w or y > head.last) {
                        // Another way into the loop.
                        kind = .irreducible;
                        try addNew(gpa, &head.others, y);
                    } else if (y != w) {
                        try addNew(gpa, pool, y);
                    }
                }
            }
            if (kind == .non_header) continue;
            const made: u32 = @intCast(found.loops.items.len);
            try found.loops.append(found.gpa, .{ .header = head.block, .reducible = kind != .irreducible });
            const blocks = &found.loops.items[made].blocks;
            try add(found.gpa, blocks, head.block);
            head.loop = made;
            for (pool.items) |i| {
                const n = &nodes[i];
                n.parent = w;
                if (n.loop != none) try found.setParent(n.loop, made) else try add(found.gpa, blocks, n.block);
            }
        }
    }
};

/// Most lists here stay short, so the first room is for four.
fn add(gpa: Allocator, list: *List, x: u32) !void {
    if (list.capacity == 0) try list.ensureTotalCapacityPrecise(gpa, 4);
    try list.append(gpa, x);
}

fn addNew(gpa: Allocator, list: *List, x: u32) !void {
    for (list.items) |y| if (x == y) return;
    try add(gpa, list, x);
}

fn mix(check: i64, n: i64) i64 {
    return @rem(check * 31 + n, mod);
}

pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const size = if (args.len > 1) try std.fmt.parseInt(usize, args[1], 10) else 50;
    var kept: std.heap.ArenaAllocator = .init(std.heap.c_allocator);
    defer kept.deinit();
    var scratch: std.heap.ArenaAllocator = .init(std.heap.c_allocator);
    defer scratch.deinit();
    var graph: Graph = .{ .gpa = kept.allocator() };
    _ = try graph.baseLoop(0);
    try graph.connect(0, 2);
    var finder: Finder = .{ .gpa = kept.allocator(), .graph = &graph };
    var all: LoopGraph = try .init(kept.allocator());
    for (0..30 * size) |_| try finder.findLoops(&all);
    try graph.enlarge();
    try finder.findLoops(&all);
    var again: usize = 0;
    for (0..size) |_| {
        _ = scratch.reset(.retain_capacity);
        var loops: LoopGraph = try .init(scratch.allocator());
        try finder.findLoops(&loops);
        again += loops.loops.items.len;
    }
    try all.nest();
    var check: i64 = 0;
    for (all.loops.items) |l| {
        const header: i64 = if (l.header == none) -1 else l.header;
        check = mix(check, l.depth * 10 + l.nesting);
        check = mix(check, @intCast(l.blocks.items.len * 100 + l.children.items.len));
        check = mix(check, header * 2 + @intFromBool(l.reducible));
    }
    var buffer: [256]u8 = undefined;
    var stdout = std.Io.File.stdout().writer(init.io, &buffer);
    try stdout.interface.print("{d} {d} {d} {d} {d}\n", .{ all.loops.items.len, graph.blocks.items.len, again, all.loops.items[0].nesting, check });
    try stdout.interface.flush();
}
