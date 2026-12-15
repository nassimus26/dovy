// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// knucleotide, with the standard library's AutoHashMap, in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

fn count(gpa: std.mem.Allocator, seq: []const i64, k: usize) !std.AutoHashMap(i64, i64) {
    var counts = std.AutoHashMap(i64, i64).init(gpa);
    const mask = (@as(i64, 1) << @intCast(2 * k)) - 1;
    var key: i64 = 0;
    for (seq, 0..) |c, i| {
        key = ((key << 2) | c) & mask;
        if (i + 1 >= k) {
            const entry = try counts.getOrPutValue(key, 0);
            entry.value_ptr.* += 1;
        }
    }
    return counts;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const seq = try gpa.alloc(i64, size);
    var x: i64 = 1;
    for (seq) |*s| {
        x = @mod(x * 48271, 2147483647);
        s.* = @mod(@divTrunc(x, 8), 4);
    }
    const target = [_]i64{ 2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3 };
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    for ([_]usize{ 1, 2, 3, 4, 6, 12, 18 }) |k| {
        var counts = try count(gpa, seq, k);
        defer counts.deinit();
        var best: i64 = 0;
        var values = counts.valueIterator();
        while (values.next()) |v| best = @max(best, v.*);
        var key: i64 = 0;
        for (target[0..k]) |c| key = (key << 2) | c;
        try out.interface.print("{d} {d} {d} {d}\n", .{ k, counts.count(), best, counts.get(key) orelse 0 });
    }
    try out.interface.flush();
}
