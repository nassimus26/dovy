// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Zig at its best: the key made in one buffer and copied only for a new
// route, and the standard library's unstable sort.

const std = @import("std");
const gpa = std.heap.c_allocator;

const Route = struct { name: []const u8, count: i64 = 0, errors: i64 = 0, total: i64 = 0, worst: i64 = 0 };

fn log(size: i64) ![]u8 {
    const methods = [_][]const u8{ "GET", "GET", "GET", "POST", "PUT", "DELETE" };
    const paths = [_][]const u8{ "/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health" };
    var text: std.ArrayList(u8) = .empty;
    var x: i64 = 1;
    var i: i64 = 0;
    while (i < size) : (i += 1) {
        x = @rem(x * 48271, 2147483647);
        const second = @divTrunc(i * 86400, size);
        const path = paths[@intCast(@rem(@divTrunc(x, 120), 6))];
        const roll = @rem(@divTrunc(x, 7), 100);
        const status: i64 = if (roll < 90) 200 else if (roll < 94) 404 else if (roll < 97) 500 else 503;
        const micros = 100 + @rem(@divTrunc(x, 3), 5000) + @as(i64, if (status >= 500) 20000 else 0);
        try text.print(gpa, "2026-12-11T{d:0>2}:{d:0>2}:{d:0>2}Z host-{d} ", .{ @as(u64, @intCast(@divTrunc(second, 3600))), @as(u64, @intCast(@rem(@divTrunc(second, 60), 60))), @as(u64, @intCast(@rem(second, 60))), @rem(x, 20) });
        try text.appendSlice(gpa, methods[@intCast(@rem(@divTrunc(x, 20), 6))]);
        try text.append(gpa, ' ');
        try text.appendSlice(gpa, path);
        if (std.mem.startsWith(u8, path, "/api/")) try text.print(gpa, "/{d}", .{@rem(@divTrunc(x, 720), 100000)});
        try text.print(gpa, " {d} {d}\n", .{ status, micros });
    }
    return text.items;
}

fn busier(_: void, a: *Route, b: *Route) bool {
    if (a.count != b.count) return a.count > b.count;
    return std.mem.lessThan(u8, a.name, b.name);
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const text = try log(size);
    var routes = std.StringHashMap(*Route).init(gpa);
    var hosts = std.StringHashMap(i64).init(gpa);
    var hours: [24]i64 = @splat(0);
    var latencies: std.ArrayList(i64) = .empty;
    var errors: i64 = 0;
    var path_room: [64]u8 = undefined;
    var key_room: [96]u8 = undefined;
    var lines = std.mem.splitScalar(u8, text, '\n');
    while (lines.next()) |line| {
        if (line.len == 0) continue;
        var fields: [6][]const u8 = undefined;
        var it = std.mem.splitScalar(u8, line, ' ');
        for (&fields) |*f| f.* = it.next().?;
        var parts: [4][]const u8 = undefined;
        var count: usize = 0;
        var pit = std.mem.splitScalar(u8, fields[3], '/');
        while (pit.next()) |p| : (count += 1) {
            if (count < 4) parts[count] = p;
        }
        const path = if (count == 4) try std.fmt.bufPrint(&path_room, "/{s}/{s}/:id", .{ parts[1], parts[2] }) else fields[3];
        const key = try std.fmt.bufPrint(&key_room, "{s} {s}", .{ fields[2], path });
        const status = try std.fmt.parseInt(i32, fields[4], 10);
        const micros = try std.fmt.parseInt(i64, fields[5], 10);
        const entry = try routes.getOrPut(key);
        if (!entry.found_existing) {
            const r = try gpa.create(Route);
            r.* = .{ .name = try gpa.dupe(u8, key) };
            entry.key_ptr.* = r.name;
            entry.value_ptr.* = r;
        }
        const route = entry.value_ptr.*;
        route.count += 1;
        route.total += micros;
        if (micros > route.worst) route.worst = micros;
        if (status >= 500) {
            route.errors += 1;
            errors += 1;
            const h = try hosts.getOrPutValue(fields[1], 0);
            h.value_ptr.* += 1;
        }
        const hour = try std.fmt.parseInt(usize, fields[0][11..13], 10);
        hours[hour] += 1;
        try latencies.append(gpa, micros);
    }
    std.mem.sortUnstable(i64, latencies.items, {}, std.sort.asc(i64));
    const n = latencies.items.len;
    var buffer: [1024]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d} {d} {d}\n", .{ n, routes.count(), errors, latencies.items[n / 2], latencies.items[n * 99 / 100] });
    var busiest: std.ArrayList(*Route) = .empty;
    var values = routes.valueIterator();
    while (values.next()) |r| try busiest.append(gpa, r.*);
    std.mem.sortUnstable(*Route, busiest.items, {}, busier);
    for (busiest.items[0..@min(5, busiest.items.len)]) |r| {
        try out.interface.print("{s} {d} {d} {d} {d}\n", .{ r.name, r.count, r.errors, @divTrunc(r.total, r.count), r.worst });
    }
    var worstHost: []const u8 = "";
    var worstCount: i64 = 0;
    var hit = hosts.iterator();
    while (hit.next()) |e| {
        const c = e.value_ptr.*;
        if (c > worstCount or (c == worstCount and std.mem.lessThan(u8, e.key_ptr.*, worstHost))) {
            worstHost = e.key_ptr.*;
            worstCount = c;
        }
    }
    var hour: usize = 0;
    for (0..24) |h| {
        if (hours[h] > hours[hour]) hour = h;
    }
    try out.interface.print("{s} {d} {d} {d}\n", .{ worstHost, worstCount, hour, hours[hour] });
    try out.interface.flush();
}
