// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in Zig: main.dovy says what it is. A task holds a pointer to the
// function that runs it, and packets link to one another by pointers.

const std = @import("std");
const gpa = std.heap.c_allocator;

const idler = 0;
const worker = 1;
const handler_a = 2;
const handler_b = 3;
const device_a = 4;
const device_b = 5;
const task_count = 6;

const Packet = struct {
    link: ?*Packet,
    identity: u32,
    is_work: bool,
    datum: i32 = 0,
    data: [4]i32 = @splat(0),
};

const Task = struct {
    /// What it does when it runs, with the packet it was given if it was
    /// waiting for one. The result is the task to go on with.
    run: *const fn (k: *Kernel, t: *Task, packet: ?*Packet) ?*Task,
    input: ?*Packet = null,
    link: ?*Task = null,
    identity: u32 = 0,
    priority: u32 = 0,
    pending: bool = false,
    waiting: bool = false,
    holding: bool = false,
    // What each kind of task keeps.
    works: ?*Packet = null,
    devices: ?*Packet = null,
    count: i32 = 0,
    control: i32 = 0,
};

fn append(packet: *Packet, queue: ?*Packet) *Packet {
    packet.link = null;
    var last = queue orelse return packet;
    while (last.link) |next| last = next;
    last.link = packet;
    return queue.?;
}

const Kernel = struct {
    tasks: [task_count]Task,
    current: *Task = undefined,
    queued: i64 = 0,
    held: i64 = 0,

    fn wait(k: *Kernel) ?*Task {
        k.current.waiting = true;
        return k.current;
    }

    fn hold(k: *Kernel) ?*Task {
        k.held += 1;
        k.current.holding = true;
        return k.current.link;
    }

    fn release(k: *Kernel, identity: u32) ?*Task {
        const t = &k.tasks[identity];
        t.holding = false;
        return if (t.priority > k.current.priority) t else k.current;
    }

    fn queue(k: *Kernel, packet: *Packet) ?*Task {
        const t = &k.tasks[packet.identity];
        k.queued += 1;
        packet.link = null;
        packet.identity = k.current.identity;
        if (t.input != null) {
            t.input = append(packet, t.input);
            return k.current;
        }
        t.input = packet;
        t.pending = true;
        return if (t.priority > k.current.priority) t else k.current;
    }

    fn runAll(k: *Kernel) void {
        var next: ?*Task = &k.tasks[device_b];
        while (next) |t| {
            if (t.holding or (t.waiting and !t.pending)) {
                next = t.link;
                continue;
            }
            var packet: ?*Packet = null;
            if (t.waiting) {
                const first = t.input.?;
                t.input = first.link;
                first.link = null;
                t.pending = t.input != null;
                t.waiting = false;
                packet = first;
            }
            k.current = t;
            next = t.run(k, t, packet);
        }
    }
};

fn runIdler(k: *Kernel, t: *Task, _: ?*Packet) ?*Task {
    t.count -= 1;
    if (t.count == 0) return k.hold();
    if (t.control & 1 == 0) {
        t.control >>= 1;
        return k.release(device_a);
    }
    t.control = (t.control >> 1) ^ 53256;
    return k.release(device_b);
}

fn runWorker(k: *Kernel, t: *Task, given: ?*Packet) ?*Task {
    const packet = given orelse return k.wait();
    t.control = if (t.control == handler_a) handler_b else handler_a;
    packet.identity = @intCast(t.control);
    packet.datum = 0;
    for (&packet.data) |*d| {
        t.count = if (t.count == 26) 1 else t.count + 1;
        d.* = 64 + t.count;
    }
    return k.queue(packet);
}

fn runHandler(k: *Kernel, t: *Task, given: ?*Packet) ?*Task {
    if (given) |packet| {
        const queue = if (packet.is_work) &t.works else &t.devices;
        queue.* = append(packet, queue.*);
    }
    const first = t.works orelse return k.wait();
    if (first.datum >= first.data.len) {
        t.works = first.link;
        return k.queue(first);
    }
    const device = t.devices orelse return k.wait();
    t.devices = device.link;
    device.datum = first.data[@intCast(first.datum)];
    first.datum += 1;
    return k.queue(device);
}

fn runDevice(k: *Kernel, t: *Task, given: ?*Packet) ?*Task {
    if (given) |packet| {
        t.control = @rem(t.control * 31 + packet.datum, 1000003);
        t.works = packet;
        return k.hold();
    }
    const packet = t.works orelse return k.wait();
    t.works = null;
    return k.queue(packet);
}

fn packets(n: usize, identity: u32, is_work: bool) !?*Packet {
    var link: ?*Packet = null;
    for (0..n) |_| {
        const p = try gpa.create(Packet);
        p.* = .{ .link = link, .identity = identity, .is_work = is_work };
        link = p;
    }
    return link;
}

fn drop(first: ?*Packet) void {
    var next = first;
    while (next) |p| {
        next = p.link;
        gpa.destroy(p);
    }
}

pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const size = if (args.len > 1) try std.fmt.parseInt(usize, args[1], 10) else 100;
    var queued: i64 = 0;
    var held: i64 = 0;
    var check: i64 = 0;
    for (0..size) |_| {
        var k: Kernel = .{ .tasks = .{
            .{ .run = runIdler, .control = 1, .count = 10000 },
            .{ .run = runWorker, .control = handler_a, .input = try packets(2, worker, true) },
            .{ .run = runHandler, .input = try packets(3, device_a, false) },
            .{ .run = runHandler, .input = try packets(3, device_b, false) },
            .{ .run = runDevice },
            .{ .run = runDevice },
        } };
        for (&k.tasks, 0..) |*t, i| {
            t.link = if (i > 0) &k.tasks[i - 1] else null;
            t.identity = @intCast(i);
            t.priority = @intCast(i * 1000);
            t.pending = t.input != null;
            t.waiting = i != idler;
        }
        k.runAll();
        queued += k.queued;
        held += k.held;
        check = @rem(check * 31 + @as(i64, k.tasks[device_a].control) * 1000 + k.tasks[device_b].control + k.tasks[worker].count, 1000000007);
        for (&k.tasks) |*t| {
            drop(t.input);
            drop(t.works);
            drop(t.devices);
        }
    }
    var buffer: [128]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &buffer);
    try out.interface.print("{d} {d} {d}\n", .{ queued, held, check });
    try out.interface.flush();
}
