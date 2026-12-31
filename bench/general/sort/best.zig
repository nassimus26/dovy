// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Zig at its best: the standard library's unstable sort, with the id
// after the score so that the order stays the same.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const Record = struct { id: i64, score: i64 };

fn byScore(_: void, a: Record, b: Record) bool {
    return if (a.score != b.score) a.score < b.score else a.id < b.id;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const records = try gpa.alloc(Record, size);
    const numbers = try gpa.alloc(i64, size);
    var x: i64 = 1;
    for (0..size) |i| {
        x = @rem(x * 48271, 2147483647);
        records[i] = .{ .id = @intCast(i), .score = @rem(x, 1000) };
        numbers[i] = x;
    }
    std.mem.sortUnstable(Record, records, {}, byScore);
    var check: i64 = 0;
    for (records) |r| check = @rem(check * 31 + r.id, 1000000007);
    std.mem.sortUnstable(i64, numbers, {}, std.sort.asc(i64));
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d} {d}\n", .{ check, numbers[0], numbers[size / 2], numbers[size - 1] });
    try out.interface.flush();
}
