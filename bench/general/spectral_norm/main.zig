// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

fn a(i: usize, j: usize) f64 {
    return 1.0 / @as(f64, @floatFromInt((i + j) * (i + j + 1) / 2 + i + 1));
}

fn times(v: []const f64, out: []f64) void {
    for (out, 0..) |*o, i| {
        var sum: f64 = 0;
        for (v, 0..) |x, j| sum += a(i, j) * x;
        o.* = sum;
    }
}

fn timesTransposed(v: []const f64, out: []f64) void {
    for (out, 0..) |*o, i| {
        var sum: f64 = 0;
        for (v, 0..) |x, j| sum += a(j, i) * x;
        o.* = sum;
    }
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 100);
    const gpa = std.heap.c_allocator;
    const u = try gpa.alloc(f64, n);
    const v = try gpa.alloc(f64, n);
    const tmp = try gpa.alloc(f64, n);
    @memset(u, 1);
    @memset(v, 0);
    @memset(tmp, 0);
    for (0..10) |_| {
        times(u, tmp);
        timesTransposed(tmp, v);
        times(v, tmp);
        timesTransposed(tmp, u);
    }
    var vbv: f64 = 0;
    var vv: f64 = 0;
    for (0..n) |i| {
        vbv += u[i] * v[i];
        vv += v[i] * v[i];
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{@sqrt(vbv / vv)});
    try out.interface.flush();
}
