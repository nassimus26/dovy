// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in Zig at its best: a string is written in whole runs, and one without
// escapes is a view of the text it was read from.

const std = @import("std");
const gpa = std.heap.c_allocator;

const Field = struct { key: []const u8, value: Value };

const Value = union(enum) {
    null_,
    bool_: bool,
    int: i64,
    str: []const u8,
    arr: []Value,
    obj: []Field,
};

fn record(i: i64, x: i64) !Value {
    var tags: std.ArrayList(Value) = .empty;
    try tags.append(gpa, .{ .str = try std.fmt.allocPrint(gpa, "t{d}", .{@rem(x, 7)}) });
    try tags.append(gpa, .{ .str = try std.fmt.allocPrint(gpa, "t{d}", .{@rem(@divTrunc(x, 7), 11)}) });
    if (@rem(x, 3) == 0) try tags.append(gpa, .{ .str = try std.fmt.allocPrint(gpa, "t{d}", .{@rem(@divTrunc(x, 77), 13)}) });
    var pos: std.ArrayList(Field) = .empty;
    try pos.append(gpa, .{ .key = "x", .value = .{ .int = @rem(x, 640) } });
    try pos.append(gpa, .{ .key = "y", .value = .{ .int = @rem(@divTrunc(x, 640), 480) } });
    var fields: std.ArrayList(Field) = .empty;
    try fields.append(gpa, .{ .key = "id", .value = .{ .int = i } });
    try fields.append(gpa, .{ .key = "name", .value = .{ .str = try std.fmt.allocPrint(gpa, "user-{d}", .{@rem(x, 10000)}) } });
    try fields.append(gpa, .{ .key = "active", .value = .{ .bool_ = @rem(x, 2) == 0 } });
    try fields.append(gpa, .{ .key = "score", .value = .{ .int = @rem(x, 1000) - 500 } });
    try fields.append(gpa, .{ .key = "tags", .value = .{ .arr = try tags.toOwnedSlice(gpa) } });
    try fields.append(gpa, .{ .key = "pos", .value = .{ .obj = try pos.toOwnedSlice(gpa) } });
    if (@rem(x, 5) == 0) try fields.append(gpa, .{ .key = "note", .value = .{ .str = "said \"hi\"\\\n\tbye" } });
    if (@rem(x, 11) == 0) try fields.append(gpa, .{ .key = "parent", .value = .null_ });
    return .{ .obj = try fields.toOwnedSlice(gpa) };
}

fn writeStr(s: []const u8, out: *std.ArrayList(u8)) !void {
    try out.append(gpa, '"');
    var start: usize = 0;
    for (s, 0..) |c, i| {
        const escaped = switch (c) {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\t' => "\\t",
            else => continue,
        };
        try out.appendSlice(gpa, s[start..i]);
        try out.appendSlice(gpa, escaped);
        start = i + 1;
    }
    try out.appendSlice(gpa, s[start..]);
    try out.append(gpa, '"');
}

fn write(v: Value, out: *std.ArrayList(u8)) !void {
    switch (v) {
        .null_ => try out.appendSlice(gpa, "null"),
        .bool_ => |b| try out.appendSlice(gpa, if (b) "true" else "false"),
        .int => |n| try out.print(gpa, "{d}", .{n}),
        .str => |s| try writeStr(s, out),
        .arr => |items| {
            try out.append(gpa, '[');
            for (items, 0..) |item, i| {
                if (i > 0) try out.append(gpa, ',');
                try write(item, out);
            }
            try out.append(gpa, ']');
        },
        .obj => |fields| {
            try out.append(gpa, '{');
            for (fields, 0..) |f, i| {
                if (i > 0) try out.append(gpa, ',');
                try writeStr(f.key, out);
                try out.append(gpa, ':');
                try write(f.value, out);
            }
            try out.append(gpa, '}');
        },
    }
}

const Parser = struct {
    s: []const u8,
    i: usize = 0,

    fn skip(p: *Parser) void {
        while (p.i < p.s.len and (p.s[p.i] == ' ' or p.s[p.i] == '\n' or p.s[p.i] == '\t' or p.s[p.i] == '\r')) p.i += 1;
    }

    fn string(p: *Parser) ![]const u8 {
        p.i += 1; // the opening quote
        var out: std.ArrayList(u8) = .empty;
        var start = p.i;
        while (true) {
            switch (p.s[p.i]) {
                '"' => {
                    if (out.items.len == 0) {
                        p.i += 1;
                        return p.s[start .. p.i - 1];
                    }
                    try out.appendSlice(gpa, p.s[start..p.i]);
                    p.i += 1;
                    return out.toOwnedSlice(gpa);
                },
                '\\' => {
                    try out.appendSlice(gpa, p.s[start..p.i]);
                    const e = p.s[p.i + 1];
                    try out.append(gpa, switch (e) {
                        'n' => '\n',
                        't' => '\t',
                        else => e,
                    });
                    p.i += 2;
                    start = p.i;
                },
                else => p.i += 1,
            }
        }
    }

    fn value(p: *Parser) !Value {
        p.skip();
        switch (p.s[p.i]) {
            '{' => {
                p.i += 1;
                var fields: std.ArrayList(Field) = .empty;
                p.skip();
                if (p.s[p.i] == '}') {
                    p.i += 1;
                    return .{ .obj = try fields.toOwnedSlice(gpa) };
                }
                while (true) {
                    p.skip();
                    const key = try p.string();
                    p.skip();
                    p.i += 1; // the colon
                    const item = try p.value();
                    try fields.append(gpa, .{ .key = key, .value = item });
                    p.skip();
                    const c = p.s[p.i];
                    p.i += 1;
                    if (c == '}') return .{ .obj = try fields.toOwnedSlice(gpa) };
                }
            },
            '[' => {
                p.i += 1;
                var items: std.ArrayList(Value) = .empty;
                p.skip();
                if (p.s[p.i] == ']') {
                    p.i += 1;
                    return .{ .arr = try items.toOwnedSlice(gpa) };
                }
                while (true) {
                    try items.append(gpa, try p.value());
                    p.skip();
                    const c = p.s[p.i];
                    p.i += 1;
                    if (c == ']') return .{ .arr = try items.toOwnedSlice(gpa) };
                }
            },
            '"' => return .{ .str = try p.string() },
            't' => {
                p.i += 4;
                return .{ .bool_ = true };
            },
            'f' => {
                p.i += 5;
                return .{ .bool_ = false };
            },
            'n' => {
                p.i += 4;
                return .null_;
            },
            else => |c| {
                const negative = c == '-';
                if (negative) p.i += 1;
                var n: i64 = 0;
                while (p.i < p.s.len and p.s[p.i] >= '0' and p.s[p.i] <= '9') : (p.i += 1) n = n * 10 + (p.s[p.i] - '0');
                return .{ .int = if (negative) -n else n };
            },
        }
    }
};

fn field(obj: Value, key: []const u8) ?Value {
    for (obj.obj) |f| {
        if (std.mem.eql(u8, f.key, key)) return f.value;
    }
    return null;
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    var records: std.ArrayList(Value) = .empty;
    var x: i64 = 1;
    var i: i64 = 0;
    while (i < size) : (i += 1) {
        x = @rem(x * 48271, 2147483647);
        try records.append(gpa, try record(i, x));
    }
    var text: std.ArrayList(u8) = .empty;
    try write(.{ .arr = records.items }, &text);
    var p = Parser{ .s = text.items };
    const doc = try p.value();
    var active: i64 = 0;
    var score: i64 = 0;
    var tags: i64 = 0;
    var names: i64 = 0;
    var notes: i64 = 0;
    for (doc.arr) |r| {
        if (field(r, "active").?.bool_) {
            active += 1;
            score += field(r, "score").?.int;
        }
        tags += @intCast(field(r, "tags").?.arr.len);
        names += @intCast(field(r, "name").?.str.len);
        const pos = field(r, "pos").?;
        score += @rem(field(pos, "x").?.int * field(pos, "y").?.int, 7);
        if (field(r, "note")) |note| notes += @intCast(note.str.len);
    }
    var again: std.ArrayList(u8) = .empty;
    try write(doc, &again);
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d} {d} {d} {d} {d} {d}\n", .{ text.items.len, again.items.len, doc.arr.len, active, score, tags, names, notes });
    try out.interface.flush();
}
