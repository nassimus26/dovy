// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in Zig, written as main.dovy is.

const std = @import("std");

const Vec = struct {
    x: f64,
    y: f64,
    z: f64,

    fn add(a: Vec, b: Vec) Vec {
        return .{ .x = a.x + b.x, .y = a.y + b.y, .z = a.z + b.z };
    }
    fn sub(a: Vec, b: Vec) Vec {
        return .{ .x = a.x - b.x, .y = a.y - b.y, .z = a.z - b.z };
    }
    fn mul(a: Vec, k: f64) Vec {
        return .{ .x = a.x * k, .y = a.y * k, .z = a.z * k };
    }
    fn dot(a: Vec, b: Vec) f64 {
        return a.x * b.x + a.y * b.y + a.z * b.z;
    }
    fn unit(a: Vec) Vec {
        return a.mul(1.0 / @sqrt(a.dot(a)));
    }
};

fn vec(x: f64, y: f64, z: f64) Vec {
    return .{ .x = x, .y = y, .z = z };
}

const Sphere = struct { center: Vec, radius: f64, color: Vec, mirror: f64 };

var spheres: [11]Sphere = undefined;
var sphereCount: usize = 0;
var light: Vec = undefined;

fn hit(s: *const Sphere, origin: Vec, dir: Vec) f64 {
    const oc = origin.sub(s.center);
    const b = oc.dot(dir);
    const c = oc.dot(oc) - s.radius * s.radius;
    const disc = b * b - c;
    if (disc < 0.0) return -1.0;
    const root = @sqrt(disc);
    const near = -b - root;
    if (near > 0.000001) return near;
    const far = -b + root;
    return if (far > 0.000001) far else -1.0;
}

fn shadowed(point: Vec) bool {
    for (spheres[0..sphereCount]) |*s| {
        if (hit(s, point, light) > 0.0) return true;
    }
    return false;
}

fn sky(dir: Vec) Vec {
    const t = 0.5 * (dir.y + 1.0);
    return vec(1.0, 1.0, 1.0).mul(1.0 - t).add(vec(0.5, 0.7, 1.0).mul(t));
}

fn trace(origin: Vec, dir: Vec, depth: usize) Vec {
    var best: f64 = -1.0;
    var found: ?*const Sphere = null;
    for (spheres[0..sphereCount]) |*s| {
        const t = hit(s, origin, dir);
        if (t > 0.0 and (best < 0.0 or t < best)) {
            best = t;
            found = s;
        }
    }
    const s = found orelse return sky(dir);
    const point = origin.add(dir.mul(best));
    const normal = point.sub(s.center).unit();
    var diffuse = normal.dot(light);
    if (diffuse < 0.0 or shadowed(point)) diffuse = 0.0;
    const own = s.color.mul(0.15 + 0.85 * diffuse);
    if (s.mirror == 0.0 or depth >= 4) return own;
    const bounce = dir.sub(normal.mul(2.0 * dir.dot(normal)));
    return own.mul(1.0 - s.mirror).add(trace(point, bounce, depth + 1).mul(s.mirror));
}

fn scene() void {
    spheres[sphereCount] = .{ .center = vec(0.0, -1000.0, 0.0), .radius = 1000.0, .color = vec(0.8, 0.8, 0.8), .mirror = 0.25 };
    sphereCount += 1;
    var x: i64 = 1;
    for (0..10) |i| {
        x = @mod(x * 48271, 2147483647);
        const red = @as(f64, @floatFromInt(@mod(x, 100))) / 100.0;
        const green = @as(f64, @floatFromInt(@mod(@divTrunc(x, 100), 100))) / 100.0;
        const blue = @as(f64, @floatFromInt(@mod(@divTrunc(x, 10000), 100))) / 100.0;
        const radius = 0.3 + @as(f64, @floatFromInt(@mod(@divTrunc(x, 1000000), 30))) / 100.0;
        const center = vec(@as(f64, @floatFromInt(i % 5)) * 1.5 - 3.0, radius, @as(f64, @floatFromInt(i / 5)) * 2.0 + 1.0);
        const mirror: f64 = if (i % 3 == 0) 0.6 else 0.0;
        spheres[sphereCount] = .{ .center = center, .radius = radius, .color = vec(red, green, blue), .mirror = mirror };
        sphereCount += 1;
    }
    light = vec(-0.5, 1.0, -0.6).unit();
}

fn clamp(v: f64) f64 {
    return if (v < 0.0) 0.0 else if (v > 1.0) 1.0 else v;
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const n: usize = if (args.next()) |arg| try std.fmt.parseInt(usize, arg, 10) else 100;
    scene();
    const eye = vec(0.0, 1.5, -5.0);
    const size: f64 = @floatFromInt(n);
    var red: f64 = 0.0;
    var green: f64 = 0.0;
    var blue: f64 = 0.0;
    for (0..n) |py| {
        for (0..n) |px| {
            var color = vec(0.0, 0.0, 0.0);
            for (0..4) |k| {
                const dx = (@as(f64, @floatFromInt(px)) + 0.25 + 0.5 * @as(f64, @floatFromInt(k % 2))) / size - 0.5;
                const dy = 0.5 - (@as(f64, @floatFromInt(py)) + 0.25 + 0.5 * @as(f64, @floatFromInt(k / 2))) / size;
                color = color.add(trace(eye, vec(dx, dy - 0.1, 1.0).unit(), 0));
            }
            red += clamp(color.x * 0.25);
            green += clamp(color.y * 0.25);
            blue += clamp(color.z * 0.25);
        }
    }
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d}\n", .{ red, green, blue });
    try out.interface.flush();
}
