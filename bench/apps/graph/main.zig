// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in Zig, written as main.dovy is: an ArrayList of edge lists, and
// Dijkstra's shortest paths from four sources with the standard
// library's PriorityQueue, stale entries skipped.

const std = @import("std");
const gpa = std.heap.c_allocator;

const Edge = struct { to: usize, weight: i64 };
const Item = struct { dist: i64, node: usize };

fn closer(_: void, a: Item, b: Item) std.math.Order {
    return std.math.order(a.dist, b.dist);
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const n: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const count: usize = @intCast(n);
    const adj = try gpa.alloc(std.ArrayList(Edge), count);
    for (adj) |*a| a.* = .empty;
    var x: i64 = 1;
    for (0..count) |u| {
        for (0..4) |_| {
            x = @mod(x * 48271, 2147483647);
            try adj[u].append(gpa, .{ .to = @intCast(@mod(x, n)), .weight = 1 + @mod(@divTrunc(x, 7), 100) });
        }
    }
    const dist = try gpa.alloc(i64, count);
    var buffer: [1024]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    var total_reached: i64 = 0;
    for (0..4) |k| {
        const source: usize = @intCast(@divTrunc(@as(i64, @intCast(k)) * n, 4));
        @memset(dist, -1);
        dist[source] = 0;
        var queue: std.PriorityQueue(Item, void, closer) = .empty;
        defer queue.deinit(gpa);
        try queue.push(gpa, .{ .dist = 0, .node = source });
        while (queue.pop()) |it| {
            if (it.dist > dist[it.node]) continue;
            for (adj[it.node].items) |e| {
                const nd = it.dist + e.weight;
                if (dist[e.to] < 0 or nd < dist[e.to]) {
                    dist[e.to] = nd;
                    try queue.push(gpa, .{ .dist = nd, .node = e.to });
                }
            }
        }
        var reached: i64 = 0;
        var total: i64 = 0;
        var far: i64 = 0;
        for (dist) |d| {
            if (d >= 0) {
                reached += 1;
                total += d;
                far = @max(far, d);
            }
        }
        total_reached += reached;
        try out.interface.print("{d} {d} {d} {d}\n", .{ source, reached, total, far });
    }
    try out.interface.print("{d}\n", .{total_reached});
    try out.interface.flush();
}
