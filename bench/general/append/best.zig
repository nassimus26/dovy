// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Zig at its best: every piece written straight into the free room
// at the end of the text.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    var text: std.ArrayList(u8) = .empty;
    for (0..size) |i| {
        try text.ensureUnusedCapacity(gpa, 32);
        text.items.len += (try std.fmt.bufPrint(text.unusedCapacitySlice(), "x{d},", .{i})).len;
    }
    var sevens: usize = 0;
    for (text.items) |c| {
        if (c == '7') sevens += 1;
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d}\n", .{ text.items.len, sevens });
    try out.interface.flush();
}
