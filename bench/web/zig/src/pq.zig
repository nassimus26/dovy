// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A connection to PostgreSQL through libpq, whose statements leave together
//! at each `sync`. Numbers travel in binary.

const std = @import("std");

const PGconn = opaque {};
const PGresult = opaque {};

extern fn PQconnectdb(info: [*:0]const u8) ?*PGconn;
extern fn PQstatus(*const PGconn) c_int;
extern fn PQprepare(*PGconn, name: [*:0]const u8, query: [*:0]const u8, count: c_int, types: ?[*]const c_uint) ?*PGresult;
extern fn PQenterPipelineMode(*PGconn) c_int;
extern fn PQsendQueryPrepared(*PGconn, name: [*:0]const u8, count: c_int, values: [*]const [*]const u8, lengths: [*]const c_int, formats: [*]const c_int, result: c_int) c_int;
extern fn PQpipelineSync(*PGconn) c_int;
extern fn PQgetResult(*PGconn) ?*PGresult;
extern fn PQresultStatus(*const PGresult) c_int;
extern fn PQntuples(*const PGresult) c_int;
extern fn PQgetvalue(*const PGresult, row: c_int, column: c_int) *const [4]u8;
extern fn PQclear(?*PGresult) void;

const connection_ok = 0;
const command_ok = 1;
const tuples_ok = 2;
const pipeline_sync = 10;

const read = "select id, random_number from world where id = $1";
const write = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id";

pub const Error = error{Database};

pub const Connection = struct {
    pg: *PGconn,

    pub fn open(port: u16) !Connection {
        var text: [100]u8 = undefined;
        const pg = PQconnectdb(try std.fmt.bufPrintSentinel(&text, "host=127.0.0.1 port={d} user=bench dbname=bench sslmode=disable", .{port}, 0)) orelse return error.Database;
        try check(PQstatus(pg) == connection_ok);
        PQclear(PQprepare(pg, "read", read, 0, null));
        PQclear(PQprepare(pg, "write", write, 0, null));
        try check(PQenterPipelineMode(pg) == 1);
        return .{ .pg = pg };
    }

    pub fn sendRead(c: *Connection, id: i32) Error!void {
        const value: [4]u8 = std.mem.toBytes(std.mem.nativeToBig(i32, id));
        try check(PQsendQueryPrepared(c.pg, "read", 1, &.{&value}, &.{4}, &.{1}, 1) == 1);
    }

    pub fn sendWrite(c: *Connection, arena: std.mem.Allocator, ids: []const i32, numbers: []const i32) !void {
        const a = try array(arena, ids);
        const b = try array(arena, numbers);
        const size: c_int = @intCast(a.len);
        try check(PQsendQueryPrepared(c.pg, "write", 2, &.{ a.ptr, b.ptr }, &.{ size, size }, &.{ 1, 1 }, 1) == 1);
    }

    /// Sends what waits.
    pub fn sync(c: *Connection) Error!void {
        try check(PQpipelineSync(c.pg) == 1);
    }

    /// The row of the next statement.
    pub fn row(c: *Connection) Error![2]i32 {
        const result = try c.next(tuples_ok);
        defer PQclear(result);
        try check(PQntuples(result) == 1);
        return .{ std.mem.readInt(i32, PQgetvalue(result, 0, 0), .big), std.mem.readInt(i32, PQgetvalue(result, 0, 1), .big) };
    }

    /// The end of the next statement, which has no rows.
    pub fn done(c: *Connection) Error!void {
        PQclear(try c.next(command_ok));
    }

    /// The answer to `sync`.
    pub fn end(c: *Connection) Error!void {
        const result = PQgetResult(c.pg) orelse return error.Database;
        defer PQclear(result);
        try check(PQresultStatus(result) == pipeline_sync);
    }

    fn next(c: *Connection, status: c_int) Error!*PGresult {
        const result = PQgetResult(c.pg) orelse return error.Database;
        errdefer PQclear(result);
        try check(PQresultStatus(result) == status);
        // A null follows the results of each statement.
        try check(PQgetResult(c.pg) == null);
        return result;
    }
};

fn check(fine: bool) Error!void {
    if (!fine) return error.Database;
}

/// An `int[]` in the binary form of PostgreSQL.
fn array(arena: std.mem.Allocator, numbers: []const i32) ![]const u8 {
    const words = try arena.alloc(i32, 5 + 2 * numbers.len);
    // One dimension, no nulls, elements of type int4, their count, from 1.
    @memcpy(words[0..5], &[_]i32{ 1, 0, 23, @intCast(numbers.len), 1 });
    for (numbers, 0..) |n, i| {
        words[5 + 2 * i] = 4;
        words[6 + 2 * i] = n;
    }
    for (words) |*w| w.* = std.mem.nativeToBig(i32, w.*);
    return std.mem.sliceAsBytes(words);
}
