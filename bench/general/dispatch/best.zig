// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Zig at its best: a tagged union, the shapes themselves in one
// slice, and a switch.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const Shape = union(enum) {
    circle: f64,
    square: f64,
    rect: struct { w: f64, h: f64 },

    fn area(s: *const Shape) f64 {
        return switch (s.*) {
            .circle => |r| 3.141592653589793 * r * r,
            .square => |side| side * side,
            .rect => |q| q.w * q.h,
        };
    }
};

fn total(shapes: []const Shape) f64 {
    var sum: f64 = 0;
    for (shapes) |*s| sum += s.area();
    return sum;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const shapes = try gpa.alloc(Shape, size);
    var x: i64 = 1;
    for (0..size) |i| {
        x = @rem(x * 48271, 2147483647);
        const d = @as(f64, @floatFromInt(@rem(x, 100))) / 10.0;
        shapes[i] = switch (@rem(x, 3)) {
            0 => .{ .circle = d },
            1 => .{ .square = d },
            else => .{ .rect = .{ .w = d, .h = d / 2.0 } },
        };
    }
    var sum: f64 = 0;
    for (0..10) |_| sum += total(shapes);
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{sum});
    try out.interface.flush();
}
