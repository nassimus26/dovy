// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// int-sum in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

fn total(xs: []const i64) i64 {
    var sum: i64 = 0;
    for (xs) |v| sum += v;
    return sum;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const xs = try std.heap.c_allocator.alloc(i64, n);
    for (xs, 0..) |*v, i| v.* = @as(i64, @intCast(i % 1000)) - 500;
    var all: i64 = 0;
    for (0..500) |k| all += total(xs) + @as(i64, @intCast(k));
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{all});
    try out.interface.flush();
}
