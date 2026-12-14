// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Zig, written as main.dovy is.

const std = @import("std");

fn distance(gpa: std.mem.Allocator, a: []const u8, b: []const u8) i64 {
    const s = if (a.len <= b.len) a else b;
    const t = if (a.len <= b.len) b else a;
    const m = s.len;
    const n = t.len;
    var prev = gpa.alloc(i64, m + 1) catch unreachable;
    var curr = gpa.alloc(i64, m + 1) catch unreachable;
    defer gpa.free(prev);
    defer gpa.free(curr);
    for (0..m + 1) |j| {
        prev[j] = @intCast(j);
        curr[j] = 0;
    }
    for (1..n + 1) |i| {
        curr[0] = @intCast(i);
        const c = t[i - 1];
        for (1..m + 1) |j| {
            const cost: i64 = if (s[j - 1] == c) 0 else 1;
            curr[j] = @min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
        }
        std.mem.swap([]i64, &prev, &curr);
    }
    return prev[m];
}

pub fn main(init: std.process.Init) !void {
    const gpa = std.heap.c_allocator;
    var size: usize = 60;
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| size = try std.fmt.parseInt(usize, arg, 10);
    const letters = "abcd";
    var words = try gpa.alloc([]u8, size);
    var x: i64 = 1;
    for (0..size) |k| {
        x = @mod(x * 48271, 2147483647);
        const len: usize = @intCast(8 + @mod(x, 57));
        const w = try gpa.alloc(u8, len);
        for (0..len) |q| {
            x = @mod(x * 48271, 2147483647);
            w[q] = letters[@intCast(@mod(x, 4))];
        }
        words[k] = w;
    }
    var sum: i64 = 0;
    var pairs: i64 = 0;
    for (0..size) |i| {
        for (i + 1..size) |j| {
            sum += distance(gpa, words[i], words[j]);
            pairs += 1;
        }
    }
    var buffer: [64]u8 = undefined;
    var stdout = std.Io.File.stdout().writer(init.io, &buffer);
    try stdout.interface.print("{d} {d}\n", .{ pairs, sum });
    try stdout.interface.flush();
}
