// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Zig at its best: the standard hash map with a cheap hash, made
// large enough for every key of the range, which is known.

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

pub fn main(init: std.process.Init) !void {
    const size: i64 = @intCast(try sizeArg(init, 1000));
    const range = @divTrunc(size, 2) + 1;
    var counts = Counts.init(std.heap.c_allocator);
    try counts.ensureTotalCapacity(@intCast(range));
    var x: i64 = 1;
    var i: i64 = 0;
    while (i < size) : (i += 1) {
        x = @rem(x * 48271, 2147483647);
        const entry = counts.getOrPutAssumeCapacity(@rem(x, range));
        if (!entry.found_existing) entry.value_ptr.* = 0;
        entry.value_ptr.* += 1;
    }
    var hits: i64 = 0;
    var total: i64 = 0;
    var k: i64 = 0;
    while (k < range) : (k += 1) {
        if (counts.get(k)) |c| {
            hits += 1;
            total += @rem(c * k, 1000);
        }
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d}\n", .{ counts.count(), hits, total });
    try out.interface.flush();
}
