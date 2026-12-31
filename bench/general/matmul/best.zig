// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Zig at its best: rows, and four turns of the middle loop at once.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

// Four rows of `b` at a time, so that a row of `c` is read and written once
// for the four.
fn addRows(noalias c: []f64, x: [4]f64, noalias b: []const f64) void {
    const n = c.len;
    for (c, b[0..n], b[n..][0..n], b[2 * n ..][0..n], b[3 * n ..][0..n]) |*o, b0, b1, b2, b3| {
        const two = @mulAdd(f64, x[1], b1, @mulAdd(f64, x[0], b0, o.*));
        o.* = @mulAdd(f64, x[3], b3, @mulAdd(f64, x[2], b2, two));
    }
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
        const row = c[i * n ..][0..n];
        var k: usize = 0;
        while (k + 4 <= n) : (k += 4) addRows(row, a[i * n + k ..][0..4].*, b[k * n ..][0 .. 4 * n]);
        while (k < n) : (k += 1) {
            for (row, b[k * n ..][0..n]) |*o, y| o.* += a[i * n + k] * y;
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
