// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in Zig: http.zig, whose threads run the
// handlers, and libpq in pipeline mode, a connection for each thread. The
// statements of one request travel together. (pg.zig, written in Zig, sends
// one statement at a time: a quarter as many requests with 20 queries.)

const std = @import("std");
const httpz = @import("httpz");
const pq = @import("pq.zig");

const rows = 10000;
const threads = 32;
const World = struct { id: i32, randomNumber: i32 };

threadlocal var connection: ?pq.Connection = null;

threadlocal var random: ?std.Random.DefaultPrng = null;

fn randomId(io: std.Io) i32 {
    if (random == null) {
        var seed: u64 = undefined;
        io.random(std.mem.asBytes(&seed));
        random = .init(seed);
    }
    return random.?.random().intRangeAtMost(i32, 1, rows);
}

fn wanted(req: *httpz.Request) !usize {
    const query = try req.query();
    const n = std.fmt.parseInt(usize, query.get("n") orelse "1", 10) catch 1;
    return std.math.clamp(n, 1, 500);
}

const App = struct {
    io: std.Io,
    db_port: u16,

    fn database(app: *App) !*pq.Connection {
        if (connection == null) connection = try .open(app.db_port);
        return &connection.?;
    }

    fn json(_: *App, _: *httpz.Request, res: *httpz.Response) !void {
        try res.json(.{ .message = "Hello, World!" }, .{});
    }

    /// One row for each number, in the same order.
    fn read(app: *App, arena: std.mem.Allocator, ids: []const i32) ![]World {
        const found = try arena.alloc(World, ids.len);
        const conn = try app.database();
        for (ids) |id| try conn.sendRead(id);
        try conn.sync();
        for (found) |*w| {
            const row = try conn.row();
            w.* = .{ .id = row[0], .randomNumber = row[1] };
        }
        try conn.end();
        return found;
    }

    fn db(app: *App, req: *httpz.Request, res: *httpz.Response) !void {
        const found = try app.read(req.arena, &.{randomId(app.io)});
        try res.json(found[0], .{});
    }

    fn queries(app: *App, req: *httpz.Request, res: *httpz.Response) !void {
        const ids = try req.arena.alloc(i32, try wanted(req));
        for (ids) |*id| id.* = randomId(app.io);
        try res.json(try app.read(req.arena, ids), .{});
    }

    /// Reads the rows, gives each a new number, and writes them in one
    /// statement.
    fn updates(app: *App, req: *httpz.Request, res: *httpz.Response) !void {
        const n = try wanted(req);
        const ids = try req.arena.alloc(i32, n);
        for (ids, 0..) |*id, i| {
            id.* = randomId(app.io);
            while (std.mem.indexOfScalar(i32, ids[0..i], id.*) != null) id.* = randomId(app.io);
        }
        std.mem.sort(i32, ids, {}, std.sort.asc(i32));
        const found = try app.read(req.arena, ids);
        const numbers = try req.arena.alloc(i32, n);
        for (numbers, found) |*number, *w| {
            number.* = randomId(app.io);
            w.randomNumber = number.*;
        }
        const conn = try app.database();
        try conn.sendWrite(req.arena, ids, numbers);
        try conn.sync();
        try conn.done();
        try conn.end();
        try res.json(found, .{});
    }
};

fn port(init: std.process.Init, name: []const u8) !u16 {
    return std.fmt.parseInt(u16, init.environ_map.get(name) orelse return error.NoPort, 10);
}

pub fn main(init: std.process.Init) !void {
    const allocator = std.heap.c_allocator;
    var app: App = .{ .io = init.io, .db_port = try port(init, "DB_PORT") };
    var server = try httpz.Server(*App).init(init.io, allocator, .{
        .address = .localhost(try port(init, "PORT")),
        .workers = .{ .count = @intCast(try std.Thread.getCpuCount()) },
        .thread_pool = .{ .count = threads, .buffer_size = 65536 },
    }, &app);
    defer server.deinit();
    var router = try server.router(.{});
    router.get("/json", App.json, .{});
    router.get("/db", App.db, .{});
    router.get("/queries", App.queries, .{});
    router.get("/updates", App.updates, .{});
    try server.listen();
}
