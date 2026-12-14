// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// saxpy in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

fn saxpy(a: f32, x: []const f32, y: []f32) void {
    for (x, y) |xi, *yi| yi.* = a * xi + yi.*;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const x = try gpa.alloc(f32, n);
    const y = try gpa.alloc(f32, n);
    for (0..n) |i| {
        x[i] = @as(f32, @floatFromInt(i % 13)) * 0.25;
        y[i] = @floatFromInt(i % 7);
    }
    for (0..200) |k| saxpy(if (k % 2 == 0) 0.5 else -0.5, x, y);
    var sum: f64 = 0;
    for (y) |v| sum += v;
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{sum});
    try out.interface.flush();
}
