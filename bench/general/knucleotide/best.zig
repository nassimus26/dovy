// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Zig at its best: a base in a byte, and the standard hash
// map with a cheap hash, made large enough from the start: there are no more
// k-mers than places in the sequence, nor than 4^k.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

// The keys are small whole numbers: one multiplication spreads them.
const Spread = struct {
    pub fn hash(_: Spread, key: i64) u64 {
        const h = @as(u64, @bitCast(key)) *% 0x9E3779B97F4A7C15;
        return h ^ (h >> 32);
    }
    pub fn eql(_: Spread, a: i64, b: i64) bool {
        return a == b;
    }
};
const Counts = std.HashMap(i64, i64, Spread, std.hash_map.default_max_load_percentage);

fn count(gpa: std.mem.Allocator, seq: []const u8, k: usize) !Counts {
    var counts = Counts.init(gpa);
    const most = @min(seq.len, @as(usize, 1) << @intCast(@min(2 * k, 62)));
    try counts.ensureTotalCapacity(@intCast(most));
    const mask = (@as(i64, 1) << @intCast(2 * k)) - 1;
    var key: i64 = 0;
    for (seq, 0..) |c, i| {
        key = ((key << 2) | c) & mask;
        if (i + 1 >= k) {
            const entry = counts.getOrPutAssumeCapacity(key);
            if (!entry.found_existing) entry.value_ptr.* = 0;
            entry.value_ptr.* += 1;
        }
    }
    return counts;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const seq = try gpa.alloc(u8, size);
    var x: i64 = 1;
    for (seq) |*s| {
        x = @rem(x * 48271, 2147483647);
        s.* = @intCast(@rem(@divTrunc(x, 8), 4));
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
