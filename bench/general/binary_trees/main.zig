// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const Node = struct { left: ?*Node, right: ?*Node };
const gpa = std.heap.c_allocator;

fn make(depth: usize) *Node {
    const n = gpa.create(Node) catch @panic("out of memory");
    if (depth == 0) {
        n.* = .{ .left = null, .right = null };
    } else {
        n.* = .{ .left = make(depth - 1), .right = make(depth - 1) };
    }
    return n;
}

fn check(n: *const Node) i64 {
    var c: i64 = 1;
    if (n.left) |l| c += check(l);
    if (n.right) |r| c += check(r);
    return c;
}

fn release(n: *Node) void {
    if (n.left) |l| release(l);
    if (n.right) |r| release(r);
    gpa.destroy(n);
}

pub fn main(init: std.process.Init) !void {
    const maxDepth = @max(try sizeArg(init, 10), 6);
    var buffer: [1024]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    const stretch = make(maxDepth + 1);
    try out.interface.print("stretch tree of depth {d}\t check: {d}\n", .{ maxDepth + 1, check(stretch) });
    release(stretch);
    const longLived = make(maxDepth);
    var depth: usize = 4;
    while (depth <= maxDepth) : (depth += 2) {
        const iterations = @as(i64, 1) << @intCast(maxDepth - depth + 4);
        var total: i64 = 0;
        var i: i64 = 0;
        while (i < iterations) : (i += 1) {
            const t = make(depth);
            total += check(t);
            release(t);
        }
        try out.interface.print("{d}\t trees of depth {d}\t check: {d}\n", .{ iterations, depth, total });
    }
    try out.interface.print("long lived tree of depth {d}\t check: {d}\n", .{ maxDepth, check(longLived) });
    try out.interface.flush();
}
