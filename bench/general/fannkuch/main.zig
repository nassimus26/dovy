// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fannkuch in Zig, written as main.dovy is.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 7);
    const gpa = std.heap.c_allocator;
    const perm = try gpa.alloc(i64, n);
    const perm1 = try gpa.alloc(i64, n);
    const count = try gpa.alloc(i64, n);
    @memset(perm, 0);
    @memset(count, 0);
    for (perm1, 0..) |*p, i| p.* = @intCast(i);
    var maxFlips: i64 = 0;
    var checksum: i64 = 0;
    var permCount: i64 = 0;
    var r: usize = n;
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    while (true) {
        while (r != 1) {
            count[r - 1] = @intCast(r);
            r -= 1;
        }
        @memcpy(perm, perm1);
        var flips: i64 = 0;
        var k: usize = @intCast(perm[0]);
        while (k != 0) {
            var lo: usize = 0;
            var hi: usize = k;
            while (lo < hi) {
                const t = perm[lo];
                perm[lo] = perm[hi];
                perm[hi] = t;
                lo += 1;
                hi -= 1;
            }
            flips += 1;
            k = @intCast(perm[0]);
        }
        if (flips > maxFlips) maxFlips = flips;
        checksum += if (@mod(permCount, 2) == 0) flips else -flips;
        while (true) {
            if (r == n) {
                try out.interface.print("{d} {d}\n", .{ checksum, maxFlips });
                try out.interface.flush();
                return;
            }
            const first = perm1[0];
            for (0..r) |i| perm1[i] = perm1[i + 1];
            perm1[r] = first;
            count[r] -= 1;
            if (count[r] > 0) break;
            r += 1;
        }
        permCount += 1;
    }
}
