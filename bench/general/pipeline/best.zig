// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in Zig at its best: one loop, and `@rem`, since the numbers are never
// negative.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const xs = try std.heap.c_allocator.alloc(i64, size);
    var x: i64 = 1;
    for (xs) |*v| {
        x = @rem(x * 48271, 2147483647);
        v.* = @rem(x, 100000);
    }
    var result: i64 = 0;
    var round: i64 = 1;
    while (round <= 10) : (round += 1) {
        var r: i64 = 0;
        for (xs) |e| {
            const v = e * round + 1;
            if (@rem(v, 2) == 0) r = @rem(r + @divTrunc(v, 2), 1000000007);
        }
        result = @rem(result + r, 1000000007);
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{result});
    try out.interface.flush();
}
