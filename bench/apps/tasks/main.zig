// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in Zig, written as main.dovy is. Zig's standard library runs
// concurrent work on threads, so the SIZE jobs go to one concurrent task
// per core, which take the next job number from an atomic counter and
// put each Collatz length on a bounded Io.Queue of 1024, while the main
// task receives every result.

const std = @import("std");
const Io = std.Io;
const Q = Io.Queue(i64);

fn collatz(start: i64) i64 {
    var n = start;
    var steps: i64 = 0;
    while (n != 1) : (steps += 1) {
        n = if (@mod(n, 2) == 0) @divTrunc(n, 2) else 3 * n + 1;
    }
    return steps;
}

fn worker(io: Io, results: *Q, next: *std.atomic.Value(i64), size: i64) void {
    while (true) {
        const i = next.fetchAdd(1, .monotonic);
        if (i >= size) return;
        results.putOneUncancelable(io, collatz(i + 1)) catch return;
    }
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const io = init.io;
    var buffer: [1024]i64 = undefined;
    var results = Q.init(&buffer);
    var next = std.atomic.Value(i64).init(0);
    const cores = std.Thread.getCpuCount() catch 1;
    var group: Io.Group = .init;
    for (0..cores) |_| try group.concurrent(io, worker, .{ io, &results, &next, size });
    var total: i64 = 0;
    var longest: i64 = 0;
    var i: i64 = 0;
    while (i < size) : (i += 1) {
        const steps = try results.getOneUncancelable(io);
        total += steps;
        longest = @max(longest, steps);
    }
    try group.await(io);
    var out_buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writer(io, &out_buffer);
    try out.interface.print("{d} {d}\n", .{ total, longest });
    try out.interface.flush();
}
