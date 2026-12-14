// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// simd-dot, with @Vector(8, f32), in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const V = @Vector(8, f32);

fn dot(a: []const f32, b: []const f32) f32 {
    var acc: V = @splat(0);
    var i: usize = 0;
    while (i + 8 <= a.len) : (i += 8) {
        const x: V = a[i..][0..8].*;
        const y: V = b[i..][0..8].*;
        acc = x * y + acc;
    }
    if (i < a.len) {
        var xs: [8]f32 = @splat(0);
        var ys: [8]f32 = @splat(0);
        @memcpy(xs[0 .. a.len - i], a[i..]);
        @memcpy(ys[0 .. a.len - i], b[i..]);
        const x: V = xs;
        const y: V = ys;
        acc = x * y + acc;
    }
    var sum = acc[0];
    inline for (1..8) |k| sum += acc[k];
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
