// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// simd-clamp, with @Vector(8, f32), in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const V = @Vector(8, f32);

fn clampAll(xs: []f32, lo: f32, hi: f32) void {
    const l: V = @splat(lo);
    const h: V = @splat(hi);
    var i: usize = 0;
    while (i + 8 <= xs.len) : (i += 8) {
        const v: V = xs[i..][0..8].*;
        xs[i..][0..8].* = @min(@max(v, l), h);
    }
    if (i < xs.len) {
        var tail: [8]f32 = @splat(0);
        @memcpy(tail[0 .. xs.len - i], xs[i..]);
        const v: V = tail;
        tail = @min(@max(v, l), h);
        @memcpy(xs[i..], tail[0 .. xs.len - i]);
    }
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const xs = try std.heap.c_allocator.alloc(f32, n);
    for (xs, 0..) |*v, i| v.* = @as(f32, @floatFromInt(i % 23)) - 11.0;
    var total: f64 = 0;
    for (0..200) |k| {
        const bound: f32 = @floatFromInt(10 - k % 10);
        clampAll(xs, -bound, bound);
        total += xs[k % n];
    }
    var sum: f64 = 0;
    for (xs) |v| sum += v;
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n{d}\n", .{ total, sum });
    try out.interface.flush();
}
