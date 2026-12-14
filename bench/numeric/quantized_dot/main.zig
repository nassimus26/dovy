// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// quantized-dot in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

fn dot(a: []const i8, b: []const i8) i64 {
    var sum: i32 = 0;
    for (a, b) |x, y| sum += @as(i32, x) * @as(i32, y);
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
