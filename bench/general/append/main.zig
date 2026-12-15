// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Zig, written as main.dovy is.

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
    for (0..size) |i| try text.print(gpa, "x{d},", .{i});
    var sevens: usize = 0;
    for (text.items) |c| {
        if (c == '7') sevens += 1;
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d}\n", .{ text.items.len, sevens });
    try out.interface.flush();
}
