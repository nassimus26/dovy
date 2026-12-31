// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// simd-dot in Zig at its best: four vectors of sums, multiplied and added in one
// step.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const LANES = 8;
const V = @Vector(LANES, f32);

inline fn load(xs: []const f32, at: usize) V {
    return xs[at..][0..LANES].*;
}

fn dot(a: []const f32, b: []const f32) f32 {
    var sums: [4]V = @splat(@splat(0));
    const n = a.len;
    var i: usize = 0;
    while (i + 4 * LANES <= n) : (i += 4 * LANES) {
        inline for (&sums, 0..) |*s, k| s.* = @mulAdd(V, load(a, i + k * LANES), load(b, i + k * LANES), s.*);
    }
    var lanes: [LANES]f32 = (sums[0] + sums[1]) + (sums[2] + sums[3]);
    while (i < n) : (i += 1) lanes[i % LANES] += a[i] * b[i];
    var sum: f32 = 0;
    for (lanes) |x| sum += x;
    return sum;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const a = try gpa.alloc(f32, n);
    const b = try gpa.alloc(f32, n);
    for (0..n) |i| {
        a[i] = @as(f32, @floatFromInt(i % 7)) * 0.5;
        b[i] = @as(f32, @floatFromInt(i % 5)) * 0.25;
    }
    var total: f64 = 0;
    for (0..200) |_| total += dot(a, b);
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{total});
    try out.interface.flush();
}
