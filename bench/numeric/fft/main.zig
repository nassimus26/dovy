// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const ROUNDS = 5;

fn fft(re: []f64, im: []f64, wr: []const f64, wi: []const f64, inverse: bool) void {
    const n = re.len;
    var j: usize = 0;
    for (1..n) |i| {
        var bit = n / 2;
        while (j & bit != 0) {
            j ^= bit;
            bit /= 2;
        }
        j |= bit;
        if (i < j) {
            std.mem.swap(f64, &re[i], &re[j]);
            std.mem.swap(f64, &im[i], &im[j]);
        }
    }
    const sign: f64 = if (inverse) -1.0 else 1.0;
    var size: usize = 2;
    while (size <= n) : (size *= 2) {
        const half = size / 2;
        const step = n / size;
        var start: usize = 0;
        while (start < n) : (start += size) {
            for (0..half) |k| {
                const a = start + k;
                const b = a + half;
                const c = wr[k * step];
                const s = sign * wi[k * step];
                const tr = re[b] * c - im[b] * s;
                const ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] = re[a] + tr;
                im[a] = im[a] + ti;
            }
        }
    }
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1024);
    const gpa = std.heap.c_allocator;
    const re = try gpa.alloc(f64, n);
    const im = try gpa.alloc(f64, n);
    var x: i64 = 1;
    for (0..n) |k| {
        x = @mod(x * 48271, 2147483647);
        re[k] = @as(f64, @floatFromInt(@mod(x, 2001) - 1000)) / 1000.0;
        im[k] = 0.0;
    }
    var c: f64 = -1.0;
    var s: f64 = 0.0;
    var m: usize = 2;
    while (m < n) : (m *= 2) {
        const half = @sqrt((1.0 + c) / 2.0);
        s = if (m == 2) 1.0 else s / (2.0 * half);
        c = half;
    }
    const wr = try gpa.alloc(f64, n / 2);
    const wi = try gpa.alloc(f64, n / 2);
    var r: f64 = 1.0;
    var i: f64 = 0.0;
    for (0..n / 2) |k| {
        wr[k] = r;
        wi[k] = i;
        const next = r * c + i * s;
        i = i * c - r * s;
        r = next;
    }
    const scale = 1.0 / @as(f64, @floatFromInt(n));
    for (0..ROUNDS) |_| {
        fft(re, im, wr, wi, false);
        fft(re, im, wr, wi, true);
        for (0..n) |k| {
            re[k] *= scale;
            im[k] *= scale;
        }
    }
    fft(re, im, wr, wi, false);
    var energy: f64 = 0.0;
    for (0..n) |k| energy += re[k] * re[k] + im[k] * im[k];
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d}\n", .{ energy, re[1], im[1] });
    try out.interface.flush();
}
