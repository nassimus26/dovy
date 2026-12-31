// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in Zig at its best: four columns of a row at a time.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const V = @Vector(4, f64);

fn multiply(noalias v: []const f64, noalias out: []f64, comptime transposed: bool) void {
    const one: V = @splat(1);
    const half: V = @splat(0.5);
    const four: V = @splat(4);
    const n = v.len;
    for (out, 0..) |*o, i| {
        const row: V = @splat(@as(f64, @floatFromInt(i)));
        var column: V = .{ 0, 1, 2, 3 };
        var sum: V = @splat(0);
        var j: usize = 0;
        while (j + 4 <= n) : (j += 4) {
            const d = row + column;
            const a = d * (d + one) * half + (if (transposed) column else row) + one;
            const x: V = v[j..][0..4].*;
            sum += x / a;
            column += four;
        }
        var total = sum[0] + sum[1] + sum[2] + sum[3];
        while (j < n) : (j += 1) {
            total += v[j] / @as(f64, @floatFromInt((i + j) * (i + j + 1) / 2 + (if (transposed) j else i) + 1));
        }
        o.* = total;
    }
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 100);
    const gpa = std.heap.c_allocator;
    const u = try gpa.alloc(f64, n);
    const v = try gpa.alloc(f64, n);
    const tmp = try gpa.alloc(f64, n);
    @memset(u, 1);
    @memset(v, 0);
    @memset(tmp, 0);
    for (0..10) |_| {
        multiply(u, tmp, false);
        multiply(tmp, v, true);
        multiply(v, tmp, false);
        multiply(tmp, u, true);
    }
    var vbv: f64 = 0;
    var vv: f64 = 0;
    for (0..n) |i| {
        vbv += u[i] * v[i];
        vv += v[i] * v[i];
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{@sqrt(vbv / vv)});
    try out.interface.flush();
}
