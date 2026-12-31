// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// nbody in Zig at its best: the sun apart, the four planets in the lanes of
// a vector, so that ten pairs take three vector steps.

const std = @import("std");

fn sizeArg(init: std.process.Init, default: usize) !usize {
    var args = init.minimal.args.iterate();
    _ = args.next();
    if (args.next()) |arg| return try std.fmt.parseInt(usize, arg, 10);
    return default;
}

const PI = 3.141592653589793;
const SOLAR_MASS = 4 * PI * PI;
const DAYS = 365.24;
const DT = 0.01;

const V = @Vector(4, f64);

inline fn next(v: V) V {
    return @shuffle(f64, v, undefined, [4]i32{ 1, 2, 3, 0 });
}
inline fn back(v: V) V {
    return @shuffle(f64, v, undefined, [4]i32{ 3, 0, 1, 2 });
}
inline fn across(v: V) V {
    return @shuffle(f64, v, undefined, [4]i32{ 2, 3, 0, 1 });
}
inline fn all(x: f64) V {
    return @splat(x);
}

const Bodies = struct { sx: f64, sy: f64, sz: f64, svx: f64, svy: f64, svz: f64, x: V, y: V, z: V, vx: V, vy: V, vz: V, mass: V };

fn sum(v: V) f64 {
    return v[0] + v[1] + v[2] + v[3];
}

inline fn magnitude(dx: V, dy: V, dz: V) V {
    const d2 = dx * dx + dy * dy + dz * dz;
    return all(DT) / (d2 * @sqrt(d2));
}

fn energy(s: *const Bodies) f64 {
    const x: [4]f64 = s.x;
    const y: [4]f64 = s.y;
    const z: [4]f64 = s.z;
    const mass: [4]f64 = s.mass;
    const v2: [4]f64 = s.vx * s.vx + s.vy * s.vy + s.vz * s.vz;
    var e = 0.5 * SOLAR_MASS * (s.svx * s.svx + s.svy * s.svy + s.svz * s.svz);
    for (0..4) |i| {
        e += 0.5 * mass[i] * v2[i];
        const dx = s.sx - x[i];
        const dy = s.sy - y[i];
        const dz = s.sz - z[i];
        e -= SOLAR_MASS * mass[i] / @sqrt(dx * dx + dy * dy + dz * dz);
        for (i + 1..4) |j| {
            const ex = x[i] - x[j];
            const ey = y[i] - y[j];
            const ez = z[i] - z[j];
            e -= mass[i] * mass[j] / @sqrt(ex * ex + ey * ey + ez * ez);
        }
    }
    return e;
}

fn run(start: Bodies, steps: usize) Bodies {
    var s = start;
    const mass = s.mass;
    const next_mass = next(mass);
    const across_mass = across(mass);
    for (0..steps) |_| {
        // The sun and each planet.
        const ax = all(s.sx) - s.x;
        const ay = all(s.sy) - s.y;
        const az = all(s.sz) - s.z;
        const a = magnitude(ax, ay, az);
        const pull = mass * a;
        const push = all(SOLAR_MASS) * a;
        s.svx -= sum(ax * pull);
        s.svy -= sum(ay * pull);
        s.svz -= sum(az * pull);
        // Each planet and the next one: one side now, the other turned back.
        const bx = s.x - next(s.x);
        const by = s.y - next(s.y);
        const bz = s.z - next(s.z);
        const b = magnitude(bx, by, bz);
        const mine = next_mass * b;
        const theirs = mass * b;
        // Each planet and the one across.
        const cx = s.x - across(s.x);
        const cy = s.y - across(s.y);
        const cz = s.z - across(s.z);
        const far = across_mass * magnitude(cx, cy, cz);
        s.vx = s.vx + ax * push - bx * mine + back(bx * theirs) - cx * far;
        s.vy = s.vy + ay * push - by * mine + back(by * theirs) - cy * far;
        s.vz = s.vz + az * push - bz * mine + back(bz * theirs) - cz * far;
        s.sx += DT * s.svx;
        s.sy += DT * s.svy;
        s.sz += DT * s.svz;
        s.x += all(DT) * s.vx;
        s.y += all(DT) * s.vy;
        s.z += all(DT) * s.vz;
    }
    return s;
}

pub fn main(init: std.process.Init) !void {
    const n = try sizeArg(init, 1000);
    const days = all(DAYS);
    var s: Bodies = .{
        .sx = 0,
        .sy = 0,
        .sz = 0,
        .svx = 0,
        .svy = 0,
        .svz = 0,
        .x = .{ 4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01 },
        .y = .{ -1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01 },
        .z = .{ -1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01 },
        .vx = days * V{ 1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03 },
        .vy = days * V{ 7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03 },
        .vz = days * V{ -6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05 },
        .mass = all(SOLAR_MASS) * V{ 9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05 },
    };
    s.svx = -sum(s.vx * s.mass) / SOLAR_MASS;
    s.svy = -sum(s.vy * s.mass) / SOLAR_MASS;
    s.svz = -sum(s.vz * s.mass) / SOLAR_MASS;
    var buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d}\n", .{energy(&s)});
    s = run(s, n);
    try out.interface.print("{d}\n", .{energy(&s)});
    try out.interface.flush();
}
