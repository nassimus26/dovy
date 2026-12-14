// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in Zig, written as main.dovy is: SIZE numbers split into four
// equal ranges, one OS thread each (std.Thread). A worker tests each of
// its numbers for primality by trial division and counts the primes per
// bucket in an AutoHashMap of its own; the main thread merges them.

const std = @import("std");

const workers = 4;
const buckets = 5000;
const Map = std.AutoHashMap(i64, i64);

fn isPrime(v: i64) bool {
    if (v < 2) return false;
    if (@rem(v, 2) == 0) return v == 2;
    var d: i64 = 3;
    while (d * d <= v) : (d += 2) {
        if (@rem(v, d) == 0) return false;
    }
    return true;
}

fn work(counts: *Map, lo: i64, hi: i64) void {
    var i = lo;
    while (i < hi) : (i += 1) {
        const x = @rem((i + 1) * 2654435761, 4294967291);
        if (isPrime(@rem(x, 100000000))) {
            const entry = counts.getOrPut(@rem(x, buckets)) catch @panic("out of memory");
            if (!entry.found_existing) entry.value_ptr.* = 0;
            entry.value_ptr.* += 1;
        }
    }
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const gpa = std.heap.c_allocator;
    var parts: [workers]Map = undefined;
    var threads: [workers]std.Thread = undefined;
    for (0..workers) |w| {
        const wi: i64 = @intCast(w);
        parts[w] = Map.init(gpa);
        threads[w] = try std.Thread.spawn(.{}, work, .{ &parts[w], @divTrunc(wi * size, workers), @divTrunc((wi + 1) * size, workers) });
    }
    var merged = Map.init(gpa);
    defer merged.deinit();
    for (0..workers) |w| {
        threads[w].join();
        var it = parts[w].iterator();
        while (it.next()) |e| {
            const entry = try merged.getOrPut(e.key_ptr.*);
            if (!entry.found_existing) entry.value_ptr.* = 0;
            entry.value_ptr.* += e.value_ptr.*;
        }
        parts[w].deinit();
    }
    var primes: i64 = 0;
    var best: i64 = 0;
    var keys: std.ArrayList(i64) = .empty;
    defer keys.deinit(gpa);
    var it = merged.iterator();
    while (it.next()) |e| {
        primes += e.value_ptr.*;
        best = @max(best, e.value_ptr.*);
        try keys.append(gpa, e.key_ptr.*);
    }
    std.mem.sort(i64, keys.items, {}, std.sort.asc(i64));
    var check: i64 = 0;
    for (keys.items) |key| check = @rem(check * 31 + key * merged.get(key).?, 1000000007);
    var out_buffer: [128]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &out_buffer);
    try out.interface.print("{d} {d} {d} {d}\n", .{ merged.count(), primes, best, check });
    try out.interface.flush();
}
