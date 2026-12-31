// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in Zig: main.dovy says what it is. The nodes of a tree live in a list
// and know each other by their number.

const std = @import("std");
const gpa = std.heap.c_allocator;

const aircraft = 500;
const frames = 200;
const none = std.math.maxInt(u32);
const max_x = 1000.0;
const max_y = 1000.0;
const max_z = 10.0;
const radius = 1.0;
const voxel = 2.0;
const inf = std.math.inf(f64);

const Vec3 = struct {
    x: f64,
    y: f64,
    z: f64,

    fn plus(a: Vec3, b: Vec3) Vec3 {
        return .{ .x = a.x + b.x, .y = a.y + b.y, .z = a.z + b.z };
    }

    fn minus(a: Vec3, b: Vec3) Vec3 {
        return .{ .x = a.x - b.x, .y = a.y - b.y, .z = a.z - b.z };
    }

    fn times(a: Vec3, k: f64) Vec3 {
        return .{ .x = a.x * k, .y = a.y * k, .z = a.z * k };
    }

    fn dot(a: Vec3, b: Vec3) f64 {
        return a.x * b.x + a.y * b.y + a.z * b.z;
    }
};

const Point = struct {
    x: f64,
    y: f64,

    fn order(a: Point, b: Point) std.math.Order {
        const x = std.math.order(a.x, b.x);
        return if (x == .eq) std.math.order(a.y, b.y) else x;
    }
};

const Number = struct {
    n: u32,

    fn order(a: Number, b: Number) std.math.Order {
        return std.math.order(a.n, b.n);
    }
};

const Motion = struct { sign: u32, from: Vec3, to: Vec3 };

/// A red-black tree. Its nodes are known by the order in which they came.
fn Tree(comptime Key: type) type {
    return struct {
        const Self = @This();
        const Node = struct { key: Key, left: u32 = none, right: u32 = none, parent: u32, red: bool = true };

        nodes: std.ArrayList(Node) = .empty,
        root: u32 = none,

        fn clear(t: *Self) void {
            t.nodes.clearRetainingCapacity();
            t.root = none;
        }

        fn replace(t: *Self, x: u32, y: u32) void {
            const n = t.nodes.items;
            const p = n[x].parent;
            n[y].parent = p;
            if (p == none) {
                t.root = y;
            } else if (n[p].left == x) {
                n[p].left = y;
            } else {
                n[p].right = y;
            }
            n[x].parent = y;
        }

        fn rotateLeft(t: *Self, x: u32) void {
            const n = t.nodes.items;
            const y = n[x].right;
            const inner = n[y].left;
            n[x].right = inner;
            if (inner != none) n[inner].parent = x;
            t.replace(x, y);
            n[y].left = x;
        }

        fn rotateRight(t: *Self, x: u32) void {
            const n = t.nodes.items;
            const y = n[x].left;
            const inner = n[y].right;
            n[x].left = inner;
            if (inner != none) n[inner].parent = x;
            t.replace(x, y);
            n[y].right = x;
        }

        /// The node of a key, which is a new one if it is the last.
        fn insert(t: *Self, key: Key) !u32 {
            var parent: u32 = none;
            var at = t.root;
            var before = false;
            while (at != none) {
                const n = &t.nodes.items[at];
                parent = at;
                switch (key.order(n.key)) {
                    .eq => return at,
                    .lt => {
                        before = true;
                        at = n.left;
                    },
                    .gt => {
                        before = false;
                        at = n.right;
                    },
                }
            }
            const made: u32 = @intCast(t.nodes.items.len);
            try t.nodes.append(gpa, .{ .key = key, .parent = parent });
            const n = t.nodes.items;
            if (parent == none) {
                t.root = made;
            } else if (before) {
                n[parent].left = made;
            } else {
                n[parent].right = made;
            }
            var x = made;
            while (x != t.root and n[n[x].parent].red) {
                const p = n[x].parent;
                const g = n[p].parent;
                const on_left = p == n[g].left;
                const uncle = if (on_left) n[g].right else n[g].left;
                if (uncle != none and n[uncle].red) {
                    n[p].red = false;
                    n[uncle].red = false;
                    n[g].red = true;
                    x = g;
                    continue;
                }
                if (on_left) {
                    if (x == n[p].right) {
                        x = p;
                        t.rotateLeft(x);
                    }
                } else if (x == n[p].left) {
                    x = p;
                    t.rotateRight(x);
                }
                n[n[x].parent].red = false;
                n[g].red = true;
                if (on_left) t.rotateRight(g) else t.rotateLeft(g);
            }
            n[t.root].red = false;
            return made;
        }
    };
}

const Span = struct { low: f64, high: f64 };

/// When a motion on one axis is near [v, v + voxel], in frames.
fn spanOn(v: f64, from: f64, speed: f64) ?Span {
    const r = radius / 2.0;
    if (speed == 0) return if (v <= from + r and from - r <= v + voxel) .{ .low = -inf, .high = inf } else null;
    const a = (v - r - from) / speed;
    const b = (v + voxel + r - from) / speed;
    const s: Span = if (speed < 0) .{ .low = b, .high = a } else .{ .low = a, .high = b };
    return if (s.low <= 1 and s.high >= 0) s else null;
}

fn inVoxel(v: Point, m: *const Motion) bool {
    if (v.x > max_x or v.x < 0 or v.y > max_y or v.y < 0) return false;
    const x = spanOn(v.x, m.from.x, m.to.x - m.from.x) orelse return false;
    const y = spanOn(v.y, m.from.y, m.to.y - m.from.y) orelse return false;
    return x.low <= y.high and y.low <= x.high;
}

fn voxelOf(x: f64) f64 {
    const v = voxel * @trunc(x / voxel);
    return if (x < 0) v - voxel else v;
}

/// The voxels that the motions of a frame go through, and the motions in
/// each.
const VoxelMap = struct {
    voxels: Tree(Point) = .{},
    motions: std.ArrayList(std.ArrayList(u32)) = .empty,
    seen: Tree(Point) = .{},

    fn deinit(map: *VoxelMap) void {
        for (map.motions.items) |*list| list.deinit(gpa);
        map.motions.deinit(gpa);
        map.voxels.nodes.deinit(gpa);
        map.seen.nodes.deinit(gpa);
    }

    const around = [_]Point{
        .{ .x = -voxel, .y = 0 },      .{ .x = voxel, .y = 0 },      .{ .x = 0, .y = -voxel },     .{ .x = 0, .y = voxel },
        .{ .x = -voxel, .y = -voxel }, .{ .x = -voxel, .y = voxel }, .{ .x = voxel, .y = -voxel }, .{ .x = voxel, .y = voxel },
    };

    /// Goes from a voxel to those around it, as long as the motion is in
    /// them.
    fn draw(map: *VoxelMap, v: Point, m: *const Motion) !void {
        if (!inVoxel(v, m)) return;
        const known = map.seen.nodes.items.len;
        if (try map.seen.insert(v) != known) return;
        const at = try map.voxels.insert(v);
        if (at == map.motions.items.len) try map.motions.append(gpa, .empty);
        try map.motions.items[at].append(gpa, m.sign);
        for (around) |d| try map.draw(.{ .x = v.x + d.x, .y = v.y + d.y }, m);
    }
};

/// Where two aircraft come within radius of each other in a frame, if they
/// do.
fn meeting(a: *const Motion, b: *const Motion) ?Vec3 {
    const va = a.to.minus(a.from);
    const vb = b.to.minus(b.from);
    const apart = a.from.minus(b.from);
    const speed = va.minus(vb);
    const qa = speed.dot(speed);
    if (qa == 0) return if (@sqrt(apart.dot(apart)) <= radius) a.from.plus(b.from).times(0.5) else null;
    const qb = 2 * apart.dot(speed);
    const qc = apart.dot(apart) - radius * radius;
    const d = qb * qb - 4 * qa * qc;
    if (d < 0) return null;
    const v1 = (-qb - @sqrt(d)) / (2 * qa);
    const v2 = (-qb + @sqrt(d)) / (2 * qa);
    if (v1 > 1 or v2 < 0) return null;
    const v = if (v1 <= 0) 0 else v1;
    const w = a.from.plus(va.times(v)).plus(b.from.plus(vb.times(v))).times(0.5);
    const inside = w.x >= 0 and w.x <= max_x and w.y >= 0 and w.y <= max_y and w.z >= 0 and w.z <= max_z;
    return if (inside) w else null;
}

fn mix(check: i64, n: u32) i64 {
    return @rem(check * 31 + n, 1000000007);
}

const Found = struct {
    count: i64 = 0,
    check: i64 = 0,
    sum: f64 = 0,

    /// The meetings of a voxel, after those of the voxels before it.
    fn collide(f: *Found, map: *const VoxelMap, motions: []const Motion, at: u32) void {
        if (at == none) return;
        const n = &map.voxels.nodes.items[at];
        f.collide(map, motions, n.left);
        const here = map.motions.items[at].items;
        for (here, 1..) |i, next| {
            for (here[next..]) |j| {
                const a = &motions[i];
                const b = &motions[j];
                const w = meeting(a, b) orelse continue;
                f.count += 1;
                f.check = mix(mix(f.check, a.sign), b.sign);
                f.sum += w.x + w.y + w.z;
            }
        }
        f.collide(map, motions, n.right);
    }

    fn simulate(f: *Found) !void {
        var state: Tree(Number) = .{};
        defer state.nodes.deinit(gpa);
        var positions: [aircraft]Vec3 = undefined;
        var motions: [aircraft]Motion = undefined;
        var map: VoxelMap = .{};
        defer map.deinit();
        for (0..frames) |frame| {
            const time = @as(f64, @floatFromInt(frame)) / 10;
            const across = [2]f64{ @cos(time) * 2, @sin(time) * 2 };
            for (&motions, 0..) |*m, i| {
                const now: Vec3 = .{ .x = time, .y = across[i % 2] + @as(f64, @floatFromInt((i - i % 2) * 3)), .z = 10 };
                const known = state.nodes.items.len;
                const at = try state.insert(.{ .n = @intCast(i) });
                m.* = .{ .sign = @intCast(i), .from = if (at == known) now else positions[at], .to = now };
                positions[at] = now;
            }
            map.voxels.clear();
            for (map.motions.items) |*list| list.clearRetainingCapacity();
            for (&motions) |*m| {
                map.seen.clear();
                try map.draw(.{ .x = voxelOf(m.from.x), .y = voxelOf(m.from.y) }, m);
            }
            f.collide(&map, &motions, map.voxels.root);
        }
    }
};

pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const size = if (args.len > 1) try std.fmt.parseInt(usize, args[1], 10) else 1;
    var found: Found = .{};
    for (0..size) |_| try found.simulate();
    var buffer: [256]u8 = undefined;
    var stdout = std.Io.File.stdout().writer(init.io, &buffer);
    try stdout.interface.print("{d} {d} {d}\n", .{ found.count, found.check, @as(i64, @intFromFloat(found.sum * 1000)) });
    try stdout.interface.flush();
}
