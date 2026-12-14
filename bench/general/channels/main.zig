// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in Zig, written as main.dovy is: a producer and four stages
// joined by `std.Io.Queue`s of 64 values, each run with `Io.Group.concurrent`
// on the default `Io` (threads).

const std = @import("std");
const Io = std.Io;
const Q = Io.Queue(i64);

fn stage(io: Io, from: *Q, to: *Q) void {
    while (true) {
        const v = from.getOneUncancelable(io) catch break;
        to.putOneUncancelable(io, v + 1) catch break;
    }
    to.close(io);
}

fn produce(io: Io, to: *Q, size: i64) void {
    var i: i64 = 0;
    while (i < size) : (i += 1) to.putOneUncancelable(io, i) catch break;
    to.close(io);
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const io = init.io;
    var buffers: [5][64]i64 = undefined;
    var chans: [5]Q = undefined;
    for (&chans, &buffers) |*c, *b| c.* = Q.init(b);
    var group: Io.Group = .init;
    for (0..4) |i| try group.concurrent(io, stage, .{ io, &chans[i], &chans[i + 1] });
    try group.concurrent(io, produce, .{ io, &chans[0], size });
    var sum: i64 = 0;
    while (true) {
        const v = chans[4].getOneUncancelable(io) catch break;
        sum += v;
    }
    try group.await(io);
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writer(io, &buffer);
    try out.interface.print("{d}\n", .{sum});
    try out.interface.flush();
}
