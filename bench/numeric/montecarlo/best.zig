// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in Zig at its best: `@rem`, since the numbers are never negative.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    var x: i64 = 1;
    var inside: i64 = 0;
    var under: i64 = 0;
    var distance: f64 = 0;
    for (0..size) |_| {
        x = @rem(x * 48271, 2147483647);
        const u = @as(f64, @floatFromInt(x)) / 2147483647.0;
        x = @rem(x * 48271, 2147483647);
        const v = @as(f64, @floatFromInt(x)) / 2147483647.0;
        const d2 = u * u + v * v;
        if (d2 < 1.0) {
            inside += 1;
            distance += @sqrt(d2);
        }
        if (v < u * u) under += 1;
    }
    const pi = 4.0 * @as(f64, @floatFromInt(inside)) / @as(f64, @floatFromInt(size));
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d} {d}\n", .{ inside, pi, distance, under });
    try out.interface.flush();
}
