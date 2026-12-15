// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch, through a function pointer in each shape (Zig has no interfaces), in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const Shape = struct {
    area: *const fn (*const Shape) f64,
    a: f64,
    b: f64,
};

fn circle(s: *const Shape) f64 {
    return 3.141592653589793 * s.a * s.a;
}
fn square(s: *const Shape) f64 {
    return s.a * s.a;
}
fn rect(s: *const Shape) f64 {
    return s.a * s.b;
}

fn total(shapes: []const *Shape) f64 {
    var sum: f64 = 0;
    for (shapes) |s| sum += s.area(s);
    return sum;
}

pub fn main(init: std.process.Init) !void {
    const size = try sizeArg(init, 1000);
    const gpa = std.heap.c_allocator;
    const shapes = try gpa.alloc(*Shape, size);
    var x: i64 = 1;
    for (0..size) |i| {
        x = @mod(x * 48271, 2147483647);
        const d = @as(f64, @floatFromInt(@mod(x, 100))) / 10.0;
        const s = try gpa.create(Shape);
        s.* = switch (@mod(x, 3)) {
            0 => .{ .area = circle, .a = d, .b = 0 },
            1 => .{ .area = square, .a = d, .b = 0 },
            else => .{ .area = rect, .a = d, .b = d / 2.0 },
        };
        shapes[i] = s;
    }
    var sum: f64 = 0;
    for (0..10) |_| sum += total(shapes);
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{sum});
    try out.interface.flush();
}
