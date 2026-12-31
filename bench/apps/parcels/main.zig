// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in Zig: the nine steps of main.dovy. The orders point into the
// text, generic code is written with comptime, a rule is a pointer and a
// function as in the standard library's own interfaces, and the JSON trees
// live in an arena. Zig's standard library runs concurrent work on threads,
// so `track` gives the parcels to one concurrent task per core.

const std = @import("std");
const Io = std.Io;
const Allocator = std.mem.Allocator;
const gpa = std.heap.c_allocator;

const zone_count = 64;
const tariffs = 8;
const tour_size = 100;
const threads = 4;
const depot_count = 16;
const listed = 1000;
const mod = 1000000007;
const report_name = "parcels.json";

const words = [32][]const u8{
    "amber",  "birch",  "cedar",  "delta",  "ember",  "fjord",  "grove",  "haven",
    "inlet",  "jetty",  "knoll",  "larch",  "maple",  "north",  "ocean",  "prism",
    "quartz", "ridge",  "stone",  "thorn",  "umber",  "vista",  "water",  "xenon",
    "yield",  "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
};

const Service = enum(u8) { standard, express, night, bulk };
const services = [4][]const u8{ "standard", "express", "night", "bulk" };

/// Numbers from a Lehmer generator, the same in every language.
const Dice = struct {
    state: u64,

    fn next(d: *Dice, n: u64) i64 {
        d.state = d.state * 48271 % 2147483647;
        return @intCast(d.state % n);
    }

    fn pick(d: *Dice, from: []const []const u8) []const u8 {
        return from[@intCast(d.next(from.len))];
    }
};

fn mix(check: i64, n: i64) i64 {
    return @intCast(@as(u64, @intCast(check * 31 + n)) % mod);
}

var stdout: *Io.Writer = undefined;

// ---------------------------------------------------------------- write

const Text = std.ArrayList(u8);

fn putInt(out: *Text, v: i64) !void {
    var digits: [20]u8 = undefined;
    var left: u64 = @intCast(v);
    var k: usize = digits.len;
    while (true) {
        k -= 1;
        digits[k] = '0' + @as(u8, @intCast(left % 10));
        left /= 10;
        if (left == 0) break;
    }
    try out.appendSlice(gpa, digits[k..]);
}

fn digit(n: i64) u8 {
    return '0' + @as(u8, @intCast(@rem(n, 10)));
}

fn writeOrders(size: i64) ![]u8 {
    const customers = @as(u64, @intCast(size)) / 256 + 1;
    var out: Text = try .initCapacity(gpa, @intCast(size * 72 + 64));
    var dice: Dice = .{ .state = 1 };
    var id: i64 = 0;
    while (id < size) : (id += 1) {
        const family = dice.pick(&words);
        const number = dice.next(customers);
        const zone = dice.next(zone_count);
        const grams = 100 + dice.next(29900);
        const service = dice.pick(&services);
        const x = dice.next(10000);
        const y = dice.next(10000);
        const first = dice.pick(&words);
        const second = dice.pick(&words);
        const box = dice.next(1000);
        const quoted = dice.next(8) == 0;
        const damage = dice.next(40);
        try putInt(&out, id);
        try out.append(gpa, ';');
        try out.appendSlice(gpa, family);
        try out.append(gpa, '-');
        try putInt(&out, number);
        try out.append(gpa, ';');
        try putInt(&out, if (damage == 3) zone + zone_count else zone);
        try out.append(gpa, ';');
        try putInt(&out, @divTrunc(grams, 1000));
        const point: u8 = if (damage == 1) 'x' else '.';
        try out.appendSlice(gpa, &.{ point, digit(@divTrunc(grams, 100)), digit(@divTrunc(grams, 10)), digit(grams), ';' });
        try out.appendSlice(gpa, if (damage == 2) "rocket" else service);
        if (damage != 0) {
            try out.append(gpa, ';');
            try putInt(&out, x);
            try out.append(gpa, ';');
            try putInt(&out, y);
            try out.append(gpa, ';');
            if (quoted) try out.append(gpa, '"');
            try out.appendSlice(gpa, first);
            try out.appendSlice(gpa, if (quoted) " \"\"" else " ");
            try out.appendSlice(gpa, second);
            try out.appendSlice(gpa, if (quoted) "\"\"; box" else " box");
            try putInt(&out, box);
            if (quoted) try out.append(gpa, '"');
        }
        try out.append(gpa, '\n');
    }
    return out.items;
}

// ---------------------------------------------------------------- parse

const Order = struct {
    id: i64,
    customer: []const u8,
    note: []const u8,
    zone: i64,
    grams: i64,
    x: i64,
    y: i64,
    account: u32 = 0,
    service: Service,
};

const Damage = error{ Missing, BadNumber, BadService, BadZone };

const Reader = struct {
    text: []u8,
    at: usize = 0,

    fn field(r: *Reader) Damage![]const u8 {
        const start = r.at;
        var i = start;
        while (r.text[i] != ';' and r.text[i] != '\n') i += 1;
        r.at = i;
        if (i == start) return error.Missing;
        if (r.text[i] == ';') r.at = i + 1;
        return r.text[start..i];
    }

    fn number(r: *Reader, end: u8) Damage!i64 {
        var i = r.at;
        var n: i64 = 0;
        while (r.text[i] >= '0' and r.text[i] <= '9') : (i += 1) n = n * 10 + (r.text[i] - '0');
        const c = r.text[i];
        if (i == r.at) return if (c == '\n') error.Missing else error.BadNumber;
        r.at = i;
        if (c != end) return error.BadNumber;
        r.at = i + 1;
        return n;
    }

    /// The last field: the rest of the line, or a quoted text, which is
    /// copied over itself without its doubled quotes.
    fn note(r: *Reader) []const u8 {
        var start = r.at;
        if (r.text[start] != '"') {
            while (r.text[r.at] != '\n') r.at += 1;
            return r.text[start..r.at];
        }
        start += 1;
        var to = start;
        var i = start;
        while (true) : (i += 1) {
            if (r.text[i] == '"') {
                i += 1;
                if (r.text[i] != '"') break;
            }
            r.text[to] = r.text[i];
            to += 1;
        }
        r.at = i;
        return r.text[start..to];
    }

    fn order(r: *Reader) Damage!Order {
        const id = try r.number(';');
        const customer = try r.field();
        const zone = try r.number(';');
        if (zone >= zone_count) return error.BadZone;
        const grams = try r.number('.') * 1000 + try r.number(';');
        const name = try r.field();
        const service: Service = for (services, 0..) |s, i| {
            if (std.mem.eql(u8, s, name)) break @enumFromInt(i);
        } else return error.BadService;
        const x = try r.number(';');
        const y = try r.number(';');
        return .{ .id = id, .customer = customer, .zone = zone, .grams = grams, .service = service, .x = x, .y = y, .note = r.note() };
    }
};

fn parseOrders(text: []u8, size: i64) ![]Order {
    var orders: std.ArrayList(Order) = try .initCapacity(gpa, @intCast(size));
    var missing: i64 = 0;
    var numbers: i64 = 0;
    var bad_services: i64 = 0;
    var bad_zones: i64 = 0;
    var grams: i64 = 0;
    var noted: usize = 0;
    var r: Reader = .{ .text = text };
    while (r.at < text.len) {
        if (r.order()) |o| {
            grams += o.grams;
            noted += o.note.len;
            orders.appendAssumeCapacity(o);
        } else |e| switch (e) {
            error.Missing => missing += 1,
            error.BadNumber => numbers += 1,
            error.BadService => bad_services += 1,
            error.BadZone => bad_zones += 1,
        }
        while (text[r.at] != '\n') r.at += 1;
        r.at += 1;
    }
    try stdout.print("parse {d} {d} {d} {d} {d} {d} {d}\n", .{ orders.items.len, missing, numbers, bad_services, bad_zones, grams, noted });
    return orders.items;
}

// ---------------------------------------------------------------- group

const Account = struct {
    name: []const u8,
    index: u32,
    orders: i64 = 0,
    grams: i64 = 0,
    zones: u64 = 0,
};

const Lane = struct { zone: i64, service: Service };

/// Sums what `amount` gives for every element under its `key`.
fn tally(comptime K: type, items: anytype, key: anytype, amount: anytype) !std.AutoHashMapUnmanaged(K, i64) {
    var sums: std.AutoHashMapUnmanaged(K, i64) = .empty;
    for (items) |*item| {
        const e = try sums.getOrPutValue(gpa, key(item), 0);
        e.value_ptr.* += amount(item);
    }
    return sums;
}

const by = struct {
    fn zone(o: *const Order) i64 {
        return o.zone;
    }
    fn grams(o: *const Order) i64 {
        return o.grams;
    }
    fn lane(o: *const Order) Lane {
        return .{ .zone = o.zone, .service = o.service };
    }
    fn one(_: *const Order) i64 {
        return 1;
    }
};

fn groupOrders(orders: []Order) ![]Account {
    var accounts: std.ArrayList(Account) = .empty;
    var by_name: std.StringHashMapUnmanaged(u32) = .empty;
    defer by_name.deinit(gpa);
    for (orders) |*o| {
        const e = try by_name.getOrPut(gpa, o.customer);
        if (!e.found_existing) {
            e.value_ptr.* = @intCast(accounts.items.len);
            try accounts.append(gpa, .{ .name = o.customer, .index = e.value_ptr.* });
        }
        o.account = e.value_ptr.*;
        const a = &accounts.items[o.account];
        a.orders += 1;
        a.grams += o.grams;
        a.zones |= @as(u64, 1) << @intCast(o.zone);
    }
    var visited: i64 = 0;
    for (accounts.items) |a| visited += @popCount(a.zones);

    var zones = try tally(i64, orders, by.zone, by.grams);
    defer zones.deinit(gpa);
    var top: i64 = 0;
    var z: i64 = 0;
    while (z < zone_count) : (z += 1) {
        if ((zones.get(z) orelse 0) > (zones.get(top) orelse 0)) top = z;
    }
    var lanes = try tally(Lane, orders, by.lane, by.one);
    defer lanes.deinit(gpa);
    var busiest: i64 = 0;
    var counts = lanes.valueIterator();
    while (counts.next()) |n| busiest = @max(busiest, n.*);

    var uses_of: std.StringHashMapUnmanaged(i64) = .empty;
    defer uses_of.deinit(gpa);
    var cells: std.AutoHashMapUnmanaged(i64, void) = .empty;
    defer cells.deinit(gpa);
    for (orders) |*o| {
        var it = std.mem.splitScalar(u8, o.note, ' ');
        while (it.next()) |w| {
            const e = try uses_of.getOrPutValue(gpa, w, 0);
            e.value_ptr.* += 1;
        }
        try cells.put(gpa, @divTrunc(o.x, 50) * 200 + @divTrunc(o.y, 50), {});
    }
    var word: []const u8 = "";
    var uses: i64 = 0;
    var it = uses_of.iterator();
    while (it.next()) |e| {
        const n = e.value_ptr.*;
        if (n > uses or (n == uses and std.mem.lessThan(u8, e.key_ptr.*, word))) {
            word = e.key_ptr.*;
            uses = n;
        }
    }
    try stdout.print("group {d} {d} {d} {d} {d} {d} {d} {s} {d} {d}\n", .{ accounts.items.len, visited, top, zones.get(top) orelse 0, lanes.count(), busiest, uses_of.count(), word, uses, cells.count() });
    return accounts.items;
}

// ---------------------------------------------------------------- price

/// What makes one price in cents of another: something, and its function.
const Step = struct {
    self: *const anyopaque,
    call: *const fn (self: *const anyopaque, o: *const Order, cents: i64) i64,

    /// The step of any type that has `apply`.
    fn of(it: anytype) Step {
        const T = @typeInfo(@TypeOf(it)).pointer.child;
        return .{ .self = it, .call = struct {
            fn call(self: *const anyopaque, o: *const Order, cents: i64) i64 {
                return @as(*const T, @ptrCast(@alignCast(self))).apply(o, cents);
            }
        }.call };
    }

    fn apply(s: Step, o: *const Order, cents: i64) i64 {
        return s.call(s.self, o, cents);
    }
};

const Base = struct {
    prices: [4]i64,
    fn apply(r: *const Base, o: *const Order, cents: i64) i64 {
        return cents + r.prices[@intFromEnum(o.service)];
    }
};
const Weight = struct {
    free: i64,
    per_kilo: i64,
    fn apply(r: *const Weight, o: *const Order, cents: i64) i64 {
        return if (o.grams > r.free) cents + @divTrunc((o.grams - r.free) * r.per_kilo, 1000) else cents;
    }
};
const Distance = struct {
    x: i64,
    y: i64,
    per100: i64,
    fn apply(r: *const Distance, o: *const Order, cents: i64) i64 {
        const d: i64 = @intCast(@abs(o.x - r.x) + @abs(o.y - r.y));
        return cents + @divTrunc(d * r.per100, 100);
    }
};
const Surcharge = struct {
    zones: [zone_count]i64,
    fn apply(r: *const Surcharge, o: *const Order, cents: i64) i64 {
        return cents + r.zones[@intCast(o.zone)];
    }
};
const Loyalty = struct {
    accounts: []const Account,
    from: i64,
    percent: i64,
    fn apply(r: *const Loyalty, o: *const Order, cents: i64) i64 {
        return if (r.accounts[o.account].orders >= r.from) cents - @divTrunc(cents * r.percent, 100) else cents;
    }
};

// The promotions: closures, which in Zig are structs of what they captured.
const EveryNth = struct {
    n: i64,
    percent: i64,
    fn apply(p: *const EveryNth, o: *const Order, cents: i64) i64 {
        return if (@rem(o.id, p.n) == 0) cents - @divTrunc(cents * p.percent, 100) else cents;
    }
};
const Heavy = struct {
    from: i64,
    percent: i64,
    fn apply(p: *const Heavy, o: *const Order, cents: i64) i64 {
        return if (o.grams > p.from) cents - @divTrunc(cents * p.percent, 100) else cents;
    }
};
const RoundUp = struct {
    step: i64,
    fn apply(p: *const RoundUp, _: *const Order, cents: i64) i64 {
        return @divTrunc(cents + p.step - 1, p.step) * p.step;
    }
};
/// One promotion that does what `first` does, then `second`.
const Chain = struct {
    first: Step,
    second: Step,
    fn apply(p: *const Chain, o: *const Order, cents: i64) i64 {
        return p.second.apply(o, p.first.apply(o, cents));
    }
};

fn priceOrders(orders: []const Order, accounts: []const Account) ![]i64 {
    const best = try gpa.alloc(i64, orders.len);
    @memset(best, 1 << 40);
    var check: i64 = 0;
    var t: i64 = 0;
    while (t < tariffs) : (t += 1) {
        const base: Base = .{ .prices = .{ 400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t } };
        const weight: Weight = .{ .free = 1000 + 500 * t, .per_kilo = 80 + 5 * t };
        const distance: Distance = .{ .x = 1400 * t, .y = 10000 - 1400 * t, .per100 = 12 + t };
        var surcharge: Surcharge = undefined;
        for (&surcharge.zones, 0..) |*s, z| s.* = @rem(@as(i64, @intCast(z)) * 37 + t * 11, 90);
        const loyalty: Loyalty = .{ .accounts = accounts, .from = 4 + t, .percent = 3 + t };
        const all = [_]Step{ .of(&base), .of(&weight), .of(&distance), .of(&surcharge), .of(&loyalty) };
        const rules = all[0..if (@rem(t, 2) == 1) 5 else 4];
        const nth: EveryNth = .{ .n = 7 + t, .percent = 10 };
        const heavy: Heavy = .{ .from = 20000 - 500 * t, .percent = 5 };
        const up: RoundUp = .{ .step = 5 };
        const two: Chain = .{ .first = .of(&nth), .second = .of(&heavy) };
        const three: Chain = .{ .first = .of(&two), .second = .of(&up) };
        const promotion: Step = .of(&three);
        var sum: i64 = 0;
        for (orders, best) |*o, *b| {
            var cents: i64 = 0;
            for (rules) |rule| cents = rule.apply(o, cents);
            cents = promotion.apply(o, cents);
            sum += cents;
            b.* = @min(b.*, cents);
        }
        check = mix(check, sum);
    }
    var total: i64 = 0;
    for (best) |b| total += b;
    try stdout.print("price {d} {d}\n", .{ total, check });
    return best;
}

// ---------------------------------------------------------------- sort

const Ranked = struct {
    zone: i64,
    cents: i64,
    id: i64,
    at: usize,

    fn before(_: void, a: Ranked, b: Ranked) bool {
        return if (a.zone != b.zone) a.zone < b.zone else if (a.cents != b.cents) a.cents > b.cents else a.id < b.id;
    }
};

const Load = struct {
    grams: i64,
    id: i64,

    fn before(a: Load, b: Load) bool {
        return a.grams < b.grams or (a.grams == b.grams and a.id < b.id);
    }
};

fn nameBefore(_: void, a: *const Account, b: *const Account) bool {
    return std.mem.lessThan(u8, a.name, b.name);
}

fn accountBefore(a: *const Account, b: *const Account) bool {
    return a.grams < b.grams or (a.grams == b.grams and a.index < b.index);
}

/// A binary heap of up to `k` elements, whose first is the one `before`
/// puts first: offered every element, it keeps the `k` largest.
fn Heap(comptime T: type, comptime k: usize, comptime before: fn (T, T) bool) type {
    return struct {
        items: [k]T = undefined,
        len: usize = 0,

        const Self = @This();

        fn push(h: *Self, item: T) void {
            var i = h.len;
            h.len += 1;
            while (i > 0 and before(item, h.items[(i - 1) / 2])) : (i = (i - 1) / 2) h.items[i] = h.items[(i - 1) / 2];
            h.items[i] = item;
        }

        fn pop(h: *Self) ?T {
            if (h.len == 0) return null;
            h.len -= 1;
            const first = h.items[0];
            const last = h.items[h.len];
            var i: usize = 0;
            while (true) {
                var child = 2 * i + 1;
                if (child >= h.len) break;
                if (child + 1 < h.len and before(h.items[child + 1], h.items[child])) child += 1;
                if (!before(h.items[child], last)) break;
                h.items[i] = h.items[child];
                i = child;
            }
            h.items[i] = last;
            return first;
        }

        fn offer(h: *Self, item: T) void {
            if (h.len < k) {
                h.push(item);
            } else if (before(h.items[0], item)) {
                _ = h.pop();
                h.push(item);
            }
        }
    };
}

fn sortOrders(orders: []const Order, prices: []const i64, accounts: []const Account) ![]Ranked {
    const ranked = try gpa.alloc(Ranked, orders.len);
    for (ranked, orders, prices, 0..) |*r, *o, cents, at| r.* = .{ .zone = o.zone, .cents = cents, .id = o.id, .at = at };
    std.mem.sortUnstable(Ranked, ranked, {}, Ranked.before);
    var check: i64 = 0;
    for (ranked) |r| check = mix(check, r.id);
    const by_name = try gpa.alloc(*const Account, accounts.len);
    defer gpa.free(by_name);
    for (by_name, accounts) |*p, *a| p.* = a;
    std.mem.sortUnstable(*const Account, by_name, {}, nameBefore);
    var names: i64 = 0;
    for (by_name) |a| names = mix(names, a.index);
    var loads: Heap(Load, 1000, Load.before) = .{};
    for (orders) |*o| loads.offer(.{ .grams = o.grams, .id = o.id });
    var heaviest: i64 = 0;
    while (loads.pop()) |l| heaviest = mix(heaviest, l.id);
    var best: Heap(*const Account, 1000, accountBefore) = .{};
    for (accounts) |*a| best.offer(a);
    var loyal: i64 = 0;
    while (best.pop()) |a| loyal = mix(loyal, a.index);
    try stdout.print("sort {d} {d} {d} {d}\n", .{ check, names, heaviest, loyal });
    return ranked;
}

// ---------------------------------------------------------------- index

const Node = struct { key: i64, at: i64, left: ?*Node = null, right: ?*Node = null };

const Tree = struct {
    root: ?*Node = null,

    fn insert(t: *Tree, key: i64, at: i64) !i64 {
        var link = &t.root;
        var depth: i64 = 1;
        while (link.*) |n| : (depth += 1) link = if (key < n.key) &n.left else &n.right;
        const n = try gpa.create(Node);
        n.* = .{ .key = key, .at = at };
        link.* = n;
        return depth;
    }

    fn find(t: *const Tree, key: i64) ?*Node {
        var next = t.root;
        while (next) |n| {
            if (n.key == key) return n;
            next = if (key < n.key) n.left else n.right;
        }
        return null;
    }

    fn remove(t: *Tree, key: i64) bool {
        var link = &t.root;
        const n = while (link.*) |n| {
            if (n.key == key) break n;
            link = if (key < n.key) &n.left else &n.right;
        } else return false;
        if (n.left != null and n.right != null) {
            // The smallest of the right side takes this node's place.
            link = &n.right;
            while (link.*.?.left != null) link = &link.*.?.left;
            const least = link.*.?;
            n.key = least.key;
            n.at = least.at;
            link.* = least.right;
            gpa.destroy(least);
        } else {
            link.* = n.left orelse n.right;
            gpa.destroy(n);
        }
        return true;
    }
};

fn walk(node: ?*Node, check: i64) i64 {
    const n = node orelse return check;
    return walk(n.right, mix(walk(n.left, check), n.at));
}

fn drop(node: ?*Node) void {
    const n = node orelse return;
    drop(n.left);
    drop(n.right);
    gpa.destroy(n);
}

fn keyOf(id: i64) i64 {
    return @intCast(@as(u64, @intCast(id * 2654435761)) % 4294967296);
}

fn indexOrders(orders: []const Order, size: i64) !void {
    var tree: Tree = .{};
    var depth: i64 = 0;
    for (orders, 0..) |*o, i| depth = @max(depth, try tree.insert(keyOf(o.id), @intCast(i)));
    var found: i64 = 0;
    var sum: i64 = 0;
    var q: i64 = 0;
    while (q < 2 * size) : (q += 1) {
        if (tree.find(keyOf(q))) |n| {
            found += 1;
            sum += n.at;
        }
    }
    var removed: i64 = 0;
    q = 0;
    while (q < size) : (q += 2) {
        if (tree.remove(keyOf(q))) removed += 1;
    }
    try stdout.print("index {d} {d} {d} {d} {d}\n", .{ depth, found, sum, removed, walk(tree.root, 0) });
    drop(tree.root);
}

// ---------------------------------------------------------------- route

const Stop = struct { x: i64, y: i64, id: i64 };
const Tour = struct { millis: i64 = 0, check: i64 = 0 };
const hub: Stop = .{ .x = 5000, .y = 5000, .id = 0 };

fn between(a: Stop, b: Stop) f64 {
    const dx = a.x - b.x;
    const dy = a.y - b.y;
    return @sqrt(@as(f64, @floatFromInt(dx * dx + dy * dy)));
}

/// The stops from the hub and back: each time the nearest one next, then
/// pairs of legs crossed over while that makes the tour shorter.
fn plan(stops: []Stop) Tour {
    const n = stops.len;
    var from = hub;
    for (0..n) |i| {
        var best = i;
        var least: i64 = std.math.maxInt(i64);
        for (stops[i..], i..) |s, j| {
            const dx = s.x - from.x;
            const dy = s.y - from.y;
            const d = dx * dx + dy * dy;
            if (d < least) {
                least = d;
                best = j;
            }
        }
        std.mem.swap(Stop, &stops[i], &stops[best]);
        from = stops[i];
    }
    var better = true;
    var pass: usize = 0;
    while (better and pass < 4) : (pass += 1) {
        better = false;
        for (0..n - 1) |i| {
            const a = if (i == 0) hub else stops[i - 1];
            var b = stops[i];
            var ab = between(a, b);
            for (i + 1..n) |j| {
                const c = stops[j];
                const d = if (j + 1 == n) hub else stops[j + 1];
                if (between(a, c) + between(b, d) < ab + between(c, d) - 0.0000001) {
                    std.mem.reverse(Stop, stops[i .. j + 1]);
                    b = c;
                    ab = between(a, b);
                    better = true;
                }
            }
        }
    }
    var length: f64 = 0;
    var check: i64 = 0;
    from = hub;
    for (stops) |s| {
        length += between(from, s);
        check = mix(check, s.id);
        from = s;
    }
    length += between(from, hub);
    return .{ .millis = @intFromFloat(@floor(length * 1000)), .check = check };
}

fn routeWorker(tours: []const []Stop, plans: []Tour, next: *std.atomic.Value(usize)) void {
    while (true) {
        const i = next.fetchAdd(1, .monotonic);
        if (i >= tours.len) return;
        plans[i] = plan(tours[i]);
    }
}

fn routeOrders(orders: []const Order, ranked: []const Ranked) !void {
    const stops = try gpa.alloc(Stop, ranked.len);
    defer gpa.free(stops);
    var tours: std.ArrayList([]Stop) = .empty;
    defer tours.deinit(gpa);
    var start: usize = 0;
    for (ranked, 0..) |r, i| {
        if (i > start and (r.zone != ranked[start].zone or i - start == tour_size)) {
            try tours.append(gpa, stops[start..i]);
            start = i;
        }
        const o = &orders[r.at];
        stops[i] = .{ .x = o.x, .y = o.y, .id = o.id };
    }
    if (start < stops.len) try tours.append(gpa, stops[start..]);
    const plans = try gpa.alloc(Tour, tours.items.len);
    defer gpa.free(plans);
    var next: std.atomic.Value(usize) = .init(0);
    var workers: [threads]std.Thread = undefined;
    for (&workers) |*w| w.* = try std.Thread.spawn(.{}, routeWorker, .{ tours.items, plans, &next });
    for (workers) |w| w.join();
    var millis: i64 = 0;
    var check: i64 = 0;
    for (plans) |p| {
        millis += p.millis;
        check = mix(check, p.check);
    }
    try stdout.print("route {d} {d} {d}\n", .{ plans.len, millis, check });
}

// ---------------------------------------------------------------- track

const State = enum { booked, loaded, moving, held, delivered };
const Arrival = struct { minutes: i64, delivered: bool };
const Depot = struct { lock: Io.Mutex = .init, parcels: i64 = 0, minutes: i64 = 0 };

/// What happens to a parcel in at most 24 scans.
fn journey(id: i64) Arrival {
    var dice: Dice = .{ .state = @intCast(id + 1) };
    var state: State = .booked;
    var minutes: i64 = 0;
    for (0..24) |_| {
        const roll = dice.next(240);
        const event = @rem(roll, 4);
        minutes += @divTrunc(roll, 4);
        state = switch (state) {
            .booked => if (event == 0) .booked else .loaded,
            .loaded => if (event == 1) .held else .moving,
            .moving => switch (event) {
                3 => .held,
                2 => .delivered,
                else => .moving,
            },
            .held => held: {
                minutes += 30;
                break :held .moving;
            },
            .delivered => .delivered,
        };
        if (state == .delivered) break;
    }
    return .{ .minutes = minutes, .delivered = state == .delivered };
}

const Arrivals = Io.Queue(Arrival);

fn trackWorker(io: Io, orders: []const Order, next: *std.atomic.Value(usize), depots: *[depot_count]Depot, arrivals: *Arrivals) void {
    while (true) {
        const i = next.fetchAdd(1, .monotonic);
        if (i >= orders.len) return;
        const a = journey(orders[i].id);
        const depot = &depots[@intCast(@rem(orders[i].zone, depot_count))];
        {
            depot.lock.lockUncancelable(io);
            defer depot.lock.unlock(io);
            depot.parcels += 1;
            depot.minutes += a.minutes;
        }
        arrivals.putOneUncancelable(io, a) catch return;
    }
}

fn trackOrders(io: Io, orders: []const Order) !void {
    var depots: [depot_count]Depot = @splat(.{});
    var buffer: [1024]Arrival = undefined;
    var arrivals: Arrivals = .init(&buffer);
    var next: std.atomic.Value(usize) = .init(0);
    var group: Io.Group = .init;
    for (0..std.Thread.getCpuCount() catch 1) |_| try group.concurrent(io, trackWorker, .{ io, orders, &next, &depots, &arrivals });
    var minutes: i64 = 0;
    var longest: i64 = 0;
    var delivered: i64 = 0;
    var hours: [64]i64 = @splat(0);
    for (0..orders.len) |_| {
        const a = try arrivals.getOneUncancelable(io);
        minutes += a.minutes;
        longest = @max(longest, a.minutes);
        delivered += @intFromBool(a.delivered);
        hours[@intCast(@divTrunc(a.minutes, 60))] += 1;
    }
    try group.await(io);
    var spread: i64 = 0;
    for (hours) |n| spread = mix(spread, n);
    var check: i64 = 0;
    for (depots) |d| check = mix(check, d.parcels * 1000003 + d.minutes);
    try stdout.print("track {d} {d} {d} {d} {d}\n", .{ minutes, longest, delivered, spread, check });
}

// ---------------------------------------------------------------- report

const Json = union(enum) {
    flag: bool,
    number: i64,
    text: []const u8,
    array: []const Json,
    object: []const Field,
};
const Field = struct { key: []const u8, item: Json };

fn writeText(s: []const u8, out: *Text) !void {
    try out.append(gpa, '"');
    var start: usize = 0;
    for (s, 0..) |c, i| {
        if (c == '"' or c == '\\') {
            try out.appendSlice(gpa, s[start..i]);
            try out.append(gpa, '\\');
            start = i;
        }
    }
    try out.appendSlice(gpa, s[start..]);
    try out.append(gpa, '"');
}

fn writeJson(v: *const Json, out: *Text) !void {
    switch (v.*) {
        .flag => |on| try out.appendSlice(gpa, if (on) "true" else "false"),
        .number => |n| try putInt(out, n),
        .text => |s| try writeText(s, out),
        .array => |items| {
            try out.append(gpa, '[');
            for (items, 0..) |*item, i| {
                if (i > 0) try out.append(gpa, ',');
                try writeJson(item, out);
            }
            try out.append(gpa, ']');
        },
        .object => |fields| {
            try out.append(gpa, '{');
            for (fields, 0..) |*f, i| {
                if (i > 0) try out.append(gpa, ',');
                try writeText(f.key, out);
                try out.append(gpa, ':');
                try writeJson(&f.item, out);
            }
            try out.append(gpa, '}');
        },
    }
}

const JsonReader = struct {
    text: []const u8,
    at: usize = 0,
    arena: Allocator,

    const Error = error{ BadJson, OutOfMemory };

    fn peek(r: *const JsonReader) u8 {
        return if (r.at < r.text.len) r.text[r.at] else 0;
    }

    fn expect(r: *JsonReader, c: u8) Error!void {
        if (r.peek() != c) return error.BadJson;
        r.at += 1;
    }

    /// A string without escapes points into the text.
    fn string(r: *JsonReader) Error![]const u8 {
        try r.expect('"');
        var start = r.at;
        var out: Text = .empty;
        while (r.at < r.text.len) {
            const c = r.text[r.at];
            if (c == '"') {
                const part = r.text[start..r.at];
                r.at += 1;
                if (out.items.len == 0) return part;
                try out.appendSlice(r.arena, part);
                return out.items;
            }
            if (c == '\\') {
                try out.appendSlice(r.arena, r.text[start..r.at]);
                r.at += 1;
                start = r.at;
            }
            r.at += 1;
        }
        return error.BadJson;
    }

    fn word(r: *JsonReader, w: []const u8, v: bool) Error!Json {
        if (!std.mem.startsWith(u8, r.text[r.at..], w)) return error.BadJson;
        r.at += w.len;
        return .{ .flag = v };
    }

    fn value(r: *JsonReader) Error!Json {
        switch (r.peek()) {
            '{' => {
                r.at += 1;
                var fields: std.ArrayList(Field) = .empty;
                while (true) {
                    const key = try r.string();
                    try r.expect(':');
                    try fields.append(r.arena, .{ .key = key, .item = try r.value() });
                    if (r.peek() != ',') break;
                    r.at += 1;
                }
                try r.expect('}');
                return .{ .object = fields.items };
            },
            '[' => {
                r.at += 1;
                var items: std.ArrayList(Json) = .empty;
                if (r.peek() != ']') {
                    try items.append(r.arena, try r.value());
                    while (r.peek() == ',') {
                        r.at += 1;
                        try items.append(r.arena, try r.value());
                    }
                }
                try r.expect(']');
                return .{ .array = items.items };
            },
            '"' => return .{ .text = try r.string() },
            't' => return r.word("true", true),
            'f' => return r.word("false", false),
            else => {
                const start = r.at;
                var n: i64 = 0;
                while (r.peek() >= '0' and r.peek() <= '9') : (r.at += 1) n = n * 10 + (r.peek() - '0');
                return if (r.at > start) .{ .number = n } else error.BadJson;
            },
        }
    }
};

const Totals = struct {
    values: i64 = 0,
    numbers: i64 = 0,
    texts: usize = 0,
    flags: i64 = 0,

    fn count(t: *Totals, v: *const Json) void {
        t.values += 1;
        switch (v.*) {
            .flag => |on| t.flags += @intFromBool(on),
            .number => |n| t.numbers += n,
            .text => |s| t.texts += s.len,
            .array => |items| for (items) |*item| t.count(item),
            .object => |fields| for (fields) |*f| t.count(&f.item),
        }
    }
};

fn reportOrders(io: Io, orders: []const Order, ranked: []const Ranked) !void {
    var arena_state: std.heap.ArenaAllocator = .init(gpa);
    defer arena_state.deinit();
    const arena = arena_state.allocator();
    var zones: std.ArrayList(Json) = .empty;
    var parcels: std.ArrayList(Json) = .empty;
    var cents: i64 = 0;
    for (ranked, 0..) |*r, i| {
        const o = &orders[r.at];
        cents += r.cents;
        if (parcels.items.len < listed) {
            try parcels.append(arena, .{ .object = try arena.dupe(Field, &.{
                .{ .key = "id", .item = .{ .number = o.id } },
                .{ .key = "customer", .item = .{ .text = o.customer } },
                .{ .key = "cents", .item = .{ .number = r.cents } },
                .{ .key = "heavy", .item = .{ .flag = o.grams > 20000 } },
                .{ .key = "note", .item = .{ .text = o.note } },
            }) });
        }
        if (i + 1 == ranked.len or ranked[i + 1].zone != r.zone) {
            try zones.append(arena, .{ .object = try arena.dupe(Field, &.{
                .{ .key = "zone", .item = .{ .number = r.zone } },
                .{ .key = "cents", .item = .{ .number = cents } },
                .{ .key = "parcels", .item = .{ .array = parcels.items } },
            }) });
            parcels = .empty;
            cents = 0;
        }
    }
    var out: Text = .empty;
    defer out.deinit(gpa);
    try writeJson(&.{ .array = zones.items }, &out);
    const cwd = Io.Dir.cwd();
    try cwd.writeFile(io, .{ .sub_path = report_name, .data = out.items });
    const text = try cwd.readFileAlloc(io, report_name, gpa, .unlimited);
    defer gpa.free(text);
    try cwd.deleteFile(io, report_name);
    var r: JsonReader = .{ .text = text, .arena = arena };
    const tree = try r.value();
    var t: Totals = .{};
    t.count(&tree);
    try stdout.print("report {d} {d} {d} {d} {d}\n", .{ text.len, t.values, t.numbers, t.texts, t.flags });
}

// ----------------------------------------------------------------

const Clock = struct {
    io: Io,
    last: i96,

    fn lap(c: *Clock, step: []const u8) void {
        const now = Io.Clock.awake.now(c.io).nanoseconds;
        std.debug.print("{s} {d}\n", .{ step, @divTrunc(now - c.last, 1000) });
        c.last = now;
    }
};

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const io = init.io;
    var out_buffer: [4096]u8 = undefined;
    var out = Io.File.stdout().writer(io, &out_buffer);
    stdout = &out.interface;
    var clock: Clock = .{ .io = io, .last = Io.Clock.awake.now(io).nanoseconds };
    const text = try writeOrders(size);
    defer gpa.free(text);
    try stdout.print("write {d}\n", .{text.len});
    clock.lap("write");
    const orders = try parseOrders(text, size);
    clock.lap("parse");
    const accounts = try groupOrders(orders);
    clock.lap("group");
    const prices = try priceOrders(orders, accounts);
    clock.lap("price");
    const ranked = try sortOrders(orders, prices, accounts);
    clock.lap("sort");
    try indexOrders(orders, size);
    clock.lap("index");
    try routeOrders(orders, ranked);
    clock.lap("route");
    try trackOrders(io, orders);
    clock.lap("track");
    try reportOrders(io, orders, ranked);
    clock.lap("report");
    try stdout.flush();
}
