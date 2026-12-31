// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in Zig: main.dovy says what it is. Variables and constraints
// know each other by pointers, and all of one problem's memory is given back
// at once.

const std = @import("std");
const rounds = 20;
const mod = 1000000007;
const List = std.ArrayList(*Constraint);

/// From the strongest to the weakest.
const Strength = enum(u8) { required, strong_preferred, preferred, strong_default, normal, weak_default, weakest };

fn weaker(a: Strength, b: Strength) bool {
    return @intFromEnum(a) > @intFromEnum(b);
}

const Variable = struct {
    value: i64 = 0,
    by: ?*Constraint = null,
    constraints: List = .empty,
    mark: u32 = 0,
    walk: Strength = .weakest,
    stay: bool = true,

    fn known(v: *const Variable, mark: u32) bool {
        return v.mark == mark or v.stay or v.by == null;
    }
};

const Kind = union(enum) {
    stay,
    edit,
    equal: *Variable,
    scale: struct { a: *Variable, scale: *Variable, offset: *Variable },
};

/// `b` is what the constraint sets when it points forward: the one variable
/// of a stay or an edit, the second of the others.
const Constraint = struct {
    b: *Variable,
    kind: Kind,
    strength: Strength,
    direction: enum { none, forward, backward } = .none,

    fn a(c: *const Constraint) ?*Variable {
        return switch (c.kind) {
            .equal => |v| v,
            .scale => |s| s.a,
            else => null,
        };
    }

    fn output(c: *const Constraint) *Variable {
        return if (c.direction == .backward) c.a().? else c.b;
    }

    fn input(c: *const Constraint) ?*Variable {
        return if (c.direction == .backward) c.b else c.a();
    }

    fn execute(c: *const Constraint) void {
        switch (c.kind) {
            .equal => |v| if (c.direction == .forward) {
                c.b.value = v.value;
            } else {
                v.value = c.b.value;
            },
            .scale => |s| if (c.direction == .forward) {
                c.b.value = s.a.value * s.scale.value + s.offset.value;
            } else {
                s.a.value = @divTrunc(c.b.value - s.offset.value, s.scale.value);
            },
            else => {},
        }
    }

    /// Chooses which variable to set, if the constraint can be satisfied:
    /// one not yet marked, and held by something weaker.
    fn choose(c: *Constraint, mark: u32) void {
        const b = c.b;
        if (c.a()) |v| {
            if (v.mark != mark and (b.mark == mark or weaker(v.walk, b.walk))) {
                c.direction = if (weaker(v.walk, c.strength)) .backward else .none;
                return;
            }
        }
        c.direction = if (b.mark != mark and weaker(b.walk, c.strength)) .forward else .none;
    }

    fn inputsKnown(c: *const Constraint, mark: u32) bool {
        const in = c.input() orelse return true;
        return in.known(mark) and switch (c.kind) {
            .scale => |s| s.scale.known(mark) and s.offset.known(mark),
            else => true,
        };
    }

    fn recalculate(c: *Constraint) void {
        const out = c.output();
        if (c.input()) |in| {
            out.walk = if (weaker(c.strength, in.walk)) c.strength else in.walk;
            out.stay = in.stay and switch (c.kind) {
                .scale => |s| s.scale.stay and s.offset.stay,
                else => true,
            };
        } else {
            out.walk = c.strength;
            out.stay = c.kind != .edit;
        }
        if (out.stay) c.execute();
    }
};

const Planner = struct {
    gpa: std.mem.Allocator,
    mark: u32 = 0,
    todo: List = .empty,
    /// Has room for all that the problem needs, so they never move.
    made: std.ArrayList(Constraint),

    /// Adds the satisfied constraints that read a variable to those to visit.
    fn addReaders(p: *Planner, v: *const Variable) !void {
        for (v.constraints.items) |c| {
            if (c != v.by and c.direction != .none) try p.todo.append(p.gpa, c);
        }
    }

    fn propagate(p: *Planner, c: *Constraint, mark: u32) !void {
        p.todo.clearRetainingCapacity();
        try p.todo.append(p.gpa, c);
        while (p.todo.pop()) |d| {
            const out = d.output();
            if (out.mark == mark) return error.CycleOfConstraints;
            d.recalculate();
            try p.addReaders(out);
        }
    }

    /// Satisfies a constraint if it can, and gives the one it took the place
    /// of.
    fn satisfy(p: *Planner, c: *Constraint, mark: u32) !?*Constraint {
        c.choose(mark);
        if (c.direction == .none) return if (c.strength == .required) error.RequiredConstraintFails else null;
        if (c.input()) |in| in.mark = mark;
        switch (c.kind) {
            .scale => |s| {
                s.scale.mark = mark;
                s.offset.mark = mark;
            },
            else => {},
        }
        const out = c.output();
        const overridden = out.by;
        if (overridden) |o| o.direction = .none;
        out.by = c;
        try p.propagate(c, mark);
        out.mark = mark;
        return overridden;
    }

    fn incrementalAdd(p: *Planner, first: *Constraint) !void {
        p.mark += 1;
        var next: ?*Constraint = first;
        while (next) |c| next = try p.satisfy(c, p.mark);
    }

    fn constrain(p: *Planner, b: *Variable, kind: Kind, strength: Strength) !*Constraint {
        p.made.appendAssumeCapacity(undefined);
        const c = &p.made.items[p.made.items.len - 1];
        c.* = .{ .b = b, .kind = kind, .strength = strength };
        try b.constraints.append(p.gpa, c);
        switch (kind) {
            .equal => |a| try a.constraints.append(p.gpa, c),
            .scale => |s| {
                try s.a.constraints.append(p.gpa, c);
                try s.scale.constraints.append(p.gpa, c);
                try s.offset.constraints.append(p.gpa, c);
            },
            else => {},
        }
        try p.incrementalAdd(c);
        return c;
    }

    /// Takes a stay or an edit away, and satisfies what it held back, the
    /// strongest first.
    fn remove(p: *Planner, c: *Constraint) !void {
        const out = c.b;
        var at = out.constraints.items.len - 1;
        while (out.constraints.items[at] != c) at -= 1;
        _ = out.constraints.orderedRemove(at);
        if (c.direction == .none) return;
        var unsatisfied: List = .empty;
        out.by = null;
        out.walk = .weakest;
        out.stay = true;
        p.todo.clearRetainingCapacity();
        var v = out;
        while (true) {
            for (v.constraints.items) |d| {
                if (d.direction == .none) {
                    try unsatisfied.append(p.gpa, d);
                } else if (d != v.by) {
                    d.recalculate();
                    try p.todo.append(p.gpa, d);
                }
            }
            v = (p.todo.pop() orelse break).output();
        }
        for (std.enums.values(Strength)) |s| {
            for (unsatisfied.items) |d| if (d.strength == s) try p.incrementalAdd(d);
        }
    }

    /// The constraints to run, in order, when an edited variable changes.
    fn plan(p: *Planner, edit: *Constraint) ![]const *Constraint {
        var list: List = .empty;
        p.mark += 1;
        p.todo.clearRetainingCapacity();
        if (edit.direction != .none) try p.todo.append(p.gpa, edit);
        while (p.todo.pop()) |c| {
            const out = c.output();
            if (out.mark != p.mark and c.inputsKnown(p.mark)) {
                try list.append(p.gpa, c);
                out.mark = p.mark;
                try p.addReaders(out);
            }
        }
        return list.items;
    }

    fn change(p: *Planner, v: *Variable, value: i64) !i64 {
        const edit = try p.constrain(v, .edit, .preferred);
        const steps = try p.plan(edit);
        for (0..10) |_| {
            v.value = value;
            run(steps);
        }
        try p.remove(edit);
        return @intCast(steps.len);
    }
};

fn run(plan: []const *Constraint) void {
    for (plan) |c| c.execute();
}

fn mix(check: i64, n: i64) i64 {
    return @rem(check * 31 + n, mod);
}

/// A chain of equal variables: the last one follows the first.
fn chain(gpa: std.mem.Allocator, n: usize) !i64 {
    var p: Planner = .{ .gpa = gpa, .made = try .initCapacity(gpa, 2 * n + 4) };
    var check: i64 = 0;
    const v = try gpa.alloc(Variable, n + 1);
    @memset(v, .{});
    for (0..n) |i| _ = try p.constrain(&v[i + 1], .{ .equal = &v[i] }, .required);
    _ = try p.constrain(&v[n], .stay, .strong_default);
    const edit = try p.constrain(&v[0], .edit, .preferred);
    const plan = try p.plan(edit);
    for (0..100) |i| {
        v[0].value = @intCast(i);
        run(plan);
        check = mix(check, v[n].value);
    }
    try p.remove(edit);
    return mix(check, @intCast(plan.len));
}

/// Pairs of variables tied by one scale and one offset, changed from every
/// side.
fn projection(gpa: std.mem.Allocator, n: usize) !i64 {
    var p: Planner = .{ .gpa = gpa, .made = try .initCapacity(gpa, 2 * n + 4) };
    var check: i64 = 0;
    const v = try gpa.alloc(Variable, 2 * n + 2);
    @memset(v, .{});
    const scale = &v[2 * n];
    const offset = &v[2 * n + 1];
    scale.value = 10;
    offset.value = 1000;
    for (0..n) |i| {
        const from = &v[2 * i];
        const to = &v[2 * i + 1];
        from.value = @intCast(i);
        to.value = @intCast(i);
        _ = try p.constrain(from, .stay, .normal);
        _ = try p.constrain(to, .{ .scale = .{ .a = from, .scale = scale, .offset = offset } }, .required);
    }
    const Change = struct { *Variable, i64 };
    for ([_]Change{ .{ &v[2 * n - 2], 17 }, .{ &v[2 * n - 1], 1050 }, .{ scale, 5 }, .{ offset, 2000 } }) |c| {
        check = mix(check, try p.change(c[0], c[1]));
        for (v[0 .. 2 * n]) |*x| check = mix(check, x.value);
    }
    return check;
}

pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const size = if (args.len > 1) try std.fmt.parseInt(usize, args[1], 10) else 100;
    var arena: std.heap.ArenaAllocator = .init(std.heap.c_allocator);
    defer arena.deinit();
    var buffer: [256]u8 = undefined;
    var stdout = std.Io.File.stdout().writer(init.io, &buffer);
    var check: i64 = 0;
    for (0..rounds) |r| {
        const one = try chain(arena.allocator(), size);
        _ = arena.reset(.retain_capacity);
        const two = try projection(arena.allocator(), size);
        _ = arena.reset(.retain_capacity);
        if (r == 0) try stdout.interface.print("{d} {d}\n", .{ one, two });
        check = mix(mix(check, one), two);
    }
    try stdout.interface.print("{d}\n", .{check});
    try stdout.interface.flush();
}
