// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Zig at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.

const std = @import("std");

// No word is longer than 64 letters; a row has room for whole vectors.
const Row = [80]i32;
const V = @Vector(8, i32);

inline fn moved(x: V, comptime from: [8]i32) V {
    return @shuffle(i32, x, undefined, from);
}

fn distance(a: []const u8, b: []const u8) i64 {
    const s = if (a.len <= b.len) a else b;
    const t = if (a.len <= b.len) b else a;
    const m = s.len;
    var letters: Row = undefined;
    var rows: [2]Row = undefined;
    var prev = &rows[0];
    var curr = &rows[1];
    for (s, letters[0..m]) |c, *l| l.* = c;
    for (prev[0 .. m + 1], 0..) |*p, j| p.* = @intCast(j);
    const one: V = @splat(1);
    const two: V = @splat(2);
    const four: V = @splat(4);
    const steps: V = .{ 1, 2, 3, 4, 5, 6, 7, 8 };
    for (t, 0..) |letter, i| {
        const c: V = @splat(letter);
        var j: usize = 0;
        while (j < m) : (j += 8) {
            const up: V = prev[j + 1 ..][0..8].*;
            const diagonal: V = prev[j..][0..8].*;
            const here: V = letters[j..][0..8].*;
            curr[j + 1 ..][0..8].* = @min(up + one, @select(i32, here == c, diagonal, diagonal + one));
        }
        // What comes from the left: the smallest so far, plus one for each
        // step from it, by steps of one, two and four, then from the eight
        // cells before.
        curr[0] = @intCast(i + 1);
        var left: V = @splat(curr[0]);
        j = 1;
        while (j <= m) : (j += 8) {
            var x: V = curr[j..][0..8].*;
            x = @min(x, moved(x, .{ 0, 0, 1, 2, 3, 4, 5, 6 }) + one);
            x = @min(x, moved(x, .{ 0, 0, 0, 1, 2, 3, 4, 5 }) + two);
            x = @min(x, moved(x, .{ 0, 0, 0, 0, 0, 1, 2, 3 }) + four);
            x = @min(x, left + steps);
            curr[j..][0..8].* = x;
            left = moved(x, @splat(7));
        }
        std.mem.swap(*Row, &prev, &curr);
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
            sum += distance(words[i], words[j]);
            pairs += 1;
        }
    }
    var buffer: [64]u8 = undefined;
    var stdout = std.Io.File.stdout().writer(init.io, &buffer);
    try stdout.interface.print("{d} {d}\n", .{ pairs, sum });
    try stdout.interface.flush();
}
