// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dot in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

fn dot(a: []const f64, b: []const f64) f64 {
    var sum: f64 = 0;
    for (a, b) |x, y| sum += x * y;
    return sum;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const a = try gpa.alloc(f64, n);
    const b = try gpa.alloc(f64, n);
    for (0..n) |i| {
        a[i] = @as(f64, @floatFromInt(i % 7)) * 0.5;
        b[i] = @as(f64, @floatFromInt(i % 5)) * 0.25;
    }
    var total: f64 = 0;
    for (0..200) |_| total += dot(a, b);
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{total});
    try out.interface.flush();
}
