// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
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
            for (1..n - 1) |j| {
                next[i][j] = (grid[i - 1][j] + grid[i + 1][j] + grid[i][j - 1] + grid[i][j + 1] + grid[i][j]) * 0.2;
            }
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
