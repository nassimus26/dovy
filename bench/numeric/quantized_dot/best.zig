// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// quantized-dot in Zig at its best: sixteen bytes widened at a time, their
// products added in pairs, two vectors of sums.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const Sums = @Vector(8, i32);

inline fn pairs(a: @Vector(16, i8), b: @Vector(16, i8)) Sums {
    const x: @Vector(16, i32) = a;
    const y: @Vector(16, i32) = b;
    const p = x * y;
    return @shuffle(i32, p, undefined, [_]i32{ 0, 2, 4, 6, 8, 10, 12, 14 }) + @shuffle(i32, p, undefined, [_]i32{ 1, 3, 5, 7, 9, 11, 13, 15 });
}

fn dot(a: []const i8, b: []const i8) i64 {
    var s0: Sums = @splat(0);
    var s1: Sums = @splat(0);
    var i: usize = 0;
    while (i + 32 <= a.len) : (i += 32) {
        s0 += pairs(a[i..][0..16].*, b[i..][0..16].*);
        s1 += pairs(a[i + 16 ..][0..16].*, b[i + 16 ..][0..16].*);
    }
    var sum: i32 = @reduce(.Add, s0 + s1);
    while (i < a.len) : (i += 1) sum += @as(i32, a[i]) * @as(i32, b[i]);
    return sum;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const a = try gpa.alloc(i8, n);
    const b = try gpa.alloc(i8, n);
    for (0..n) |i| {
        a[i] = @intCast(@as(i64, @intCast(i % 251)) - 125);
        b[i] = @intCast(@as(i64, @intCast(i % 241)) - 120);
    }
    var total: i64 = 0;
    for (0..1000) |_| total += dot(a, b);
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{total});
    try out.interface.flush();
}
