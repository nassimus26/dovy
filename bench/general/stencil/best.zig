// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Zig at its best: a function for the inner cells of a row, whose
// rows are declared not to overlap, so that it is compiled to vectors.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

// The inner cells of one row, from the row above, the row itself and the row
// below, which nothing else writes.
fn inner(noalias out: []f64, noalias up: []const f64, noalias mid: []const f64, noalias down: []const f64) void {
    const n = out.len;
    for (out, up, down, mid[0..n], mid[1..][0..n], mid[2..][0..n]) |*o, u, d, left, here, right| {
        o.* = (u + d + left + right + here) * 0.2;
    }
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 20);
    const gpa = std.heap.c_allocator;
    var grid = try gpa.alloc([]f64, n);
    var next = try gpa.alloc([]f64, n);
    for (0..n) |i| {
        grid[i] = try gpa.alloc(f64, n);
        next[i] = try gpa.alloc(f64, n);
        @memset(next[i], 0);
        for (0..n) |j| grid[i][j] = @floatFromInt((i * 31 + j * 17) % 10);
    }
    for (0..20) |_| {
        for (1..n - 1) |i| {
            inner(next[i][1 .. n - 1], grid[i - 1][1 .. n - 1], grid[i], grid[i + 1][1 .. n - 1]);
        }
        std.mem.swap([][]f64, &grid, &next);
    }
    var sum: f64 = 0;
    for (grid) |row| {
        for (row) |v| sum += v;
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n{d}\n", .{ sum, grid[n / 2][n / 2] });
    try out.interface.flush();
}
