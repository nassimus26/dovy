// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    var total: i64 = 0;
    var bytes: usize = 0;
    var line: [64]u8 = undefined;
    for (0..size) |i| {
        const text = try std.fmt.bufPrint(&line, "item-{d}:{d}", .{ i, i * 7 % 1000 });
        bytes += text.len;
        const colon = std.mem.indexOfScalar(u8, text, ':').?;
        total += try std.fmt.parseInt(i64, text[colon + 1 ..], 10);
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d}\n", .{ total, bytes });
    try out.interface.flush();
}
