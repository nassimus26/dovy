// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Zig, written as main.dovy is.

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
    const a = try gpa.alloc(f64, n * n);
    const b = try gpa.alloc(f64, n * n);
    const c = try gpa.alloc(f64, n * n);
    @memset(c, 0);
    for (0..n * n) |i| {
        a[i] = @floatFromInt(i % 7 + 1);
        b[i] = @as(f64, @floatFromInt(i % 5)) - 1;
    }
    for (0..n) |i| {
        for (0..n) |k| {
            const x = a[i * n + k];
            for (0..n) |j| c[i * n + j] = c[i * n + j] + x * b[k * n + j];
        }
    }
    var sum: f64 = 0;
    var trace: f64 = 0;
    for (c) |v| sum += v;
    for (0..n) |i| trace += c[i * n + i];
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d}\n", .{ @as(i64, @intFromFloat(sum)), @as(i64, @intFromFloat(trace)) });
    try out.interface.flush();
}
