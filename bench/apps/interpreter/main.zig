// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in Zig, written as main.dovy is: a script cut into tokens,
// parsed into a tree and run.

const std = @import("std");
const gpa = std.heap.c_allocator;

const Op = enum { number, variable, assign, @"if", @"while", add, mul, div, rem, less, equal };

const Node = struct {
    op: Op,
    value: i64 = 0,
    left: ?*Node = null,
    right: ?*Node = null,
    yes: []*Node = &.{},
    otherwise: []*Node = &.{},
};

fn eval(e: *const Node, env: []const i64) i64 {
    switch (e.op) {
        .number => return e.value,
        .variable => return env[@intCast(e.value)],
        else => {},
    }
    const a = eval(e.left.?, env);
    const b = eval(e.right.?, env);
    return switch (e.op) {
        .add => a + b,
        .mul => a * b,
        .div => @divTrunc(a, b),
        .rem => @rem(a, b),
        .less => @intFromBool(a < b),
        else => @intFromBool(a == b),
    };
}

fn run(stmts: []const *Node, env: []i64) void {
    for (stmts) |s| {
        switch (s.op) {
            .assign => env[@intCast(s.value)] = eval(s.left.?, env),
            .@"if" => if (eval(s.left.?, env) != 0) run(s.yes, env) else run(s.otherwise, env),
            else => while (eval(s.left.?, env) != 0) run(s.yes, env),
        }
    }
}

const Kind = enum { number, name, symbol, end };
const Token = struct { kind: Kind, text: []const u8 = "", value: i64 = 0 };

var tokens: std.ArrayList(Token) = .empty;
var at: usize = 0;
var names: std.ArrayList([]const u8) = .empty;

fn readTokens(s: []const u8) !void {
    var i: usize = 0;
    while (true) {
        if (i >= s.len) {
            try tokens.append(gpa, .{ .kind = .end });
            return;
        }
        const c = s[i];
        if (c == ' ' or c == '\n') {
            i += 1;
            continue;
        }
        if (std.ascii.isDigit(c)) {
            var v: i64 = 0;
            while (i < s.len and std.ascii.isDigit(s[i])) : (i += 1) v = v * 10 + (s[i] - '0');
            try tokens.append(gpa, .{ .kind = .number, .value = v });
        } else if (c >= 'a' and c <= 'z') {
            const start = i;
            while (i < s.len and ((s[i] >= 'a' and s[i] <= 'z') or std.ascii.isDigit(s[i]))) i += 1;
            try tokens.append(gpa, .{ .kind = .name, .text = s[start..i] });
        } else if (c == '=' and i + 1 < s.len and s[i + 1] == '=') {
            try tokens.append(gpa, .{ .kind = .symbol, .text = "==" });
            i += 2;
        } else {
            try tokens.append(gpa, .{ .kind = .symbol, .text = s[i .. i + 1] });
            i += 1;
        }
    }
}

fn slot(name: []const u8) !i64 {
    for (names.items, 0..) |n, i| {
        if (std.mem.eql(u8, n, name)) return @intCast(i);
    }
    try names.append(gpa, name);
    return @intCast(names.items.len - 1);
}

fn symbol(text: []const u8) bool {
    const t = tokens.items[at];
    return t.kind == .symbol and std.mem.eql(u8, t.text, text);
}

fn skip(text: []const u8) !void {
    if (!symbol(text)) return error.Syntax;
    at += 1;
}

fn node(op: Op, value: i64, left: ?*Node, right: ?*Node) !*Node {
    const n = try gpa.create(Node);
    n.* = .{ .op = op, .value = value, .left = left, .right = right };
    return n;
}

fn primary() anyerror!*Node {
    const t = tokens.items[at];
    at += 1;
    if (t.kind == .number) return node(.number, t.value, null, null);
    if (t.kind == .name) return node(.variable, try slot(t.text), null, null);
    const inner = try comparison();
    try skip(")");
    return inner;
}

fn product() anyerror!*Node {
    var left = try primary();
    while (symbol("*") or symbol("/") or symbol("%")) {
        const op: Op = switch (tokens.items[at].text[0]) {
            '*' => .mul,
            '/' => .div,
            else => .rem,
        };
        at += 1;
        left = try node(op, 0, left, try primary());
    }
    return left;
}

fn sum() anyerror!*Node {
    var left = try product();
    while (symbol("+")) {
        at += 1;
        left = try node(.add, 0, left, try product());
    }
    return left;
}

fn comparison() anyerror!*Node {
    const left = try sum();
    if (symbol("<")) {
        at += 1;
        return node(.less, 0, left, try sum());
    }
    if (symbol("==")) {
        at += 1;
        return node(.equal, 0, left, try sum());
    }
    return left;
}

fn block() anyerror![]*Node {
    try skip("{");
    var out: std.ArrayList(*Node) = .empty;
    while (!symbol("}")) try out.append(gpa, try statement());
    try skip("}");
    return out.items;
}

fn statement() anyerror!*Node {
    const t = tokens.items[at];
    at += 1;
    if (std.mem.eql(u8, t.text, "while")) {
        const s = try node(.@"while", 0, try comparison(), null);
        s.yes = try block();
        return s;
    }
    if (std.mem.eql(u8, t.text, "if")) {
        const s = try node(.@"if", 0, try comparison(), null);
        s.yes = try block();
        if (tokens.items[at].kind == .name and std.mem.eql(u8, tokens.items[at].text, "else")) {
            at += 1;
            s.otherwise = try block();
        }
        return s;
    }
    const target = try slot(t.text);
    try skip("=");
    const value = try comparison();
    try skip(";");
    return node(.assign, target, value, null);
}

fn source(size: i64) ![]u8 {
    var text: std.ArrayList(u8) = .empty;
    for (0..16) |v| try text.print(gpa, "v{d} = {d};\n", .{ v, v + 1 });
    try text.print(gpa, "n = 0;\nwhile n < {d} {{\n", .{size});
    var x: i64 = 1;
    for (0..120) |_| {
        x = @mod(x * 48271, 2147483647);
        const a = @mod(x, 16);
        const b = @mod(@divTrunc(x, 16), 16);
        const c = @mod(@divTrunc(x, 256), 16);
        const k = @mod(@divTrunc(x, 4096), 97) + 2;
        switch (@mod(@divTrunc(x, 1048576), 4)) {
            0 => try text.print(gpa, "v{d} = (v{d} * {d} + v{d}) % 9973;\n", .{ a, b, k, c }),
            1 => try text.print(gpa, "if v{d} {s} v{d} {{ v{d} = (v{d} + {d}) % 9973; }} else {{ v{d} = (v{d} * 3 + v{d}) % 9973; }}\n", .{ b, if (@mod(k, 2) == 0) "<" else "==", c, a, a, k, a, a, b }),
            2 => try text.print(gpa, "v{d} = (v{d} + v{d} * v{d} + {d}) % 9973;\n", .{ a, b, c, c, k }),
            else => try text.print(gpa, "t = 0; while t < {d} {{ t = t + 1; v{d} = (v{d} + v{d} / (t + 1) + t) % 9973; }}\n", .{ @mod(k, 5) + 1, a, a, b }),
        }
    }
    try text.appendSlice(gpa, "n = n + 1;\n}\n");
    return text.items;
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    try readTokens(try source(size));
    var program: std.ArrayList(*Node) = .empty;
    while (tokens.items[at].kind != .end) try program.append(gpa, try statement());
    const env = try gpa.alloc(i64, names.items.len);
    @memset(env, 0);
    run(program.items, env);
    var total: i64 = 0;
    var name: [8]u8 = undefined;
    for (0..16) |v| {
        const id = try slot(try std.fmt.bufPrint(&name, "v{d}", .{v}));
        total = @mod(total * 31 + env[@intCast(id)], 1000000007);
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d}\n", .{ tokens.items.len, total });
    try out.interface.flush();
}
