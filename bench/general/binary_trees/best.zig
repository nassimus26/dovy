// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Zig at its best: the nodes of a tree come from one block
// filled from its start and let go all at once.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

// A child is the place of its node in the block, 0 for none: the root, at 0,
// is nobody's child.
const Node = struct { left: u32, right: u32 };

// Room for every node of a tree, filled from its start and let go at once.
const Pool = struct {
    nodes: []Node,
    used: u32 = 0,

    fn init(depth: usize) !Pool {
        return .{ .nodes = try std.heap.c_allocator.alloc(Node, @as(usize, 2) << @intCast(depth)) };
    }
};

fn make(pool: *Pool, depth: usize) u32 {
    const at = pool.used;
    pool.used += 1;
    pool.nodes[at] = if (depth == 0) .{ .left = 0, .right = 0 } else .{ .left = make(pool, depth - 1), .right = make(pool, depth - 1) };
    return at;
}

fn check(nodes: []const Node, at: u32) i64 {
    const n = nodes[at];
    var c: i64 = 1;
    if (n.left != 0) c += check(nodes, n.left);
    if (n.right != 0) c += check(nodes, n.right);
    return c;
}

fn tree(pool: *Pool, depth: usize) i64 {
    pool.used = 0;
    return check(pool.nodes, make(pool, depth));
}

pub fn main(init: std.process.Init) !void {
    const maxDepth = @max(try sizeArg(init, 10), 6);
    var buffer: [1024]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    var pool = try Pool.init(maxDepth + 1);
    try out.interface.print("stretch tree of depth {d}\t check: {d}\n", .{ maxDepth + 1, tree(&pool, maxDepth + 1) });
    var longPool = try Pool.init(maxDepth);
    const longLived = make(&longPool, maxDepth);
    var depth: usize = 4;
    while (depth <= maxDepth) : (depth += 2) {
        const iterations = @as(i64, 1) << @intCast(maxDepth - depth + 4);
        var total: i64 = 0;
        var i: i64 = 0;
        while (i < iterations) : (i += 1) {
            total += tree(&pool, depth);
        }
        try out.interface.print("{d}\t trees of depth {d}\t check: {d}\n", .{ iterations, depth, total });
    }
    try out.interface.print("long lived tree of depth {d}\t check: {d}\n", .{ maxDepth, check(longPool.nodes, longLived) });
    try out.interface.flush();
}
