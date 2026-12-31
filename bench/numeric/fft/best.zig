// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Zig at its best: the same radix-2 passes, the factors of each pass
// side by side, so that they are read in vectors.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const ROUNDS = 5;

fn butterflies(noalias ra: []f64, noalias ia: []f64, noalias rb: []f64, noalias ib: []f64, noalias wr: []const f64, noalias wi: []const f64, sign: f64) void {
    for (ra, ia, rb, ib, wr, wi) |*pr, *pi, *qr, *qi, c, w| {
        const s = sign * w;
        const tr = @mulAdd(f64, qr.*, c, -(qi.* * s));
        const ti = @mulAdd(f64, qr.*, s, qi.* * c);
        qr.* = pr.* - tr;
        qi.* = pi.* - ti;
        pr.* += tr;
        pi.* += ti;
    }
}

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
    var half: usize = 1;
    while (half < n) : (half *= 2) {
        var a: usize = 0;
        while (a < n) : (a += 2 * half) {
            const b = a + half;
            butterflies(re[a..][0..half], im[a..][0..half], re[b..][0..half], im[b..][0..half], wr[half..][0..half], wi[half..][0..half], sign);
        }
    }
}

// The factors of the pass over `half` places, at `half` and after it.
fn passes(gpa: std.mem.Allocator, w: []const f64, n: usize) ![]f64 {
    const out = try gpa.alloc(f64, n);
    var half = n / 2;
    while (half >= 1) : (half /= 2) {
        for (0..half) |k| out[half + k] = w[k * (n / 2 / half)];
    }
    return out;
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
    const pr = try passes(gpa, wr, n);
    const pi = try passes(gpa, wi, n);
    const scale = 1.0 / @as(f64, @floatFromInt(n));
    for (0..ROUNDS) |_| {
        fft(re, im, pr, pi, false);
        fft(re, im, pr, pi, true);
        for (0..n) |k| {
            re[k] *= scale;
            im[k] *= scale;
        }
    }
    fft(re, im, pr, pi, false);
    var energy: f64 = 0.0;
    for (0..n) |k| energy += re[k] * re[k] + im[k] * im[k];
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d}\n", .{ energy, re[1], im[1] });
    try out.interface.flush();
}
