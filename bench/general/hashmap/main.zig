// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap, with the standard library's AutoHashMap, in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

pub fn main(init: std.process.Init) !void {
    const size: i64 = @intCast(try sizeArg(init, 1000));
    const range = @divTrunc(size, 2) + 1;
    var counts = std.AutoHashMap(i64, i64).init(std.heap.c_allocator);
    var x: i64 = 1;
    var i: i64 = 0;
    while (i < size) : (i += 1) {
        x = @mod(x * 48271, 2147483647);
        const entry = try counts.getOrPutValue(@mod(x, range), 0);
        entry.value_ptr.* += 1;
    }
    var hits: i64 = 0;
    var total: i64 = 0;
    var k: i64 = 0;
    while (k < range) : (k += 1) {
        if (counts.get(k)) |c| {
            hits += 1;
            total += @mod(c * k, 1000);
        }
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d}\n", .{ counts.count(), hits, total });
    try out.interface.flush();
}
