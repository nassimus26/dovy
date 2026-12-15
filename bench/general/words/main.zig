// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words, with the standard library's StringHashMap, in Zig, written as main.dovy is.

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
    const syllables = [_][]const u8{ "ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu" };
    var text: std.ArrayList(u8) = .empty;
    var x: i64 = 1;
    for (0..size) |_| {
        x = @mod(x * 48271, 2147483647);
        const parts = 1 + @mod(x, 3);
        var y = x;
        var p: i64 = 0;
        while (p < parts) : (p += 1) {
            try text.appendSlice(gpa, syllables[@intCast(@mod(y, 12))]);
            y = @divTrunc(y, 12);
        }
        try text.append(gpa, ' ');
    }
    var words: std.ArrayList([]u8) = .empty;
    var it = std.mem.splitScalar(u8, std.mem.trim(u8, text.items, " "), ' ');
    while (it.next()) |w| try words.append(gpa, try gpa.dupe(u8, w));
    var counts = std.StringHashMap(i64).init(gpa);
    for (words.items) |w| {
        const entry = try counts.getOrPut(w);
        if (!entry.found_existing) {
            entry.key_ptr.* = try gpa.dupe(u8, w);
            entry.value_ptr.* = 0;
        }
        entry.value_ptr.* += 1;
    }
    var best: i64 = 0;
    var once: usize = 0;
    var entries = counts.iterator();
    while (entries.next()) |e| {
        if (e.value_ptr.* > best) best = e.value_ptr.*;
        if (e.value_ptr.* == 1) once += e.key_ptr.len;
    }
    var upper: usize = 0;
    for (words.items) |w| {
        const u = try std.ascii.allocUpperString(gpa, w);
        defer gpa.free(u);
        if (std.mem.startsWith(u8, u, "KA")) upper += 1;
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d} {d} {d}\n", .{ words.items.len, counts.count(), best, once, upper });
    try out.interface.flush();
}
