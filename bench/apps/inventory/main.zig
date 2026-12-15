// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Zig, written as main.dovy is: an order book over the
// standard collections. The shelf is a StringHashMap from product name to
// its price and stock; SIZE orders from a Lehmer generator look their
// product up by name, sell from its stock or reject the order and take
// the product off the shelf, which the next order for it puts back. Sales
// go to a StringHashMap of revenue per name, an AutoHashMap from customer
// to the ArrayList of their order totals, and an AutoHashMap(i64, void)
// set of (customer, product) pairs.

const std = @import("std");

const products = 1000;

const Product = struct { price: i64, stock: i64 };
const Ranked = struct { name: []const u8, r: i64 };

fn byRevenue(_: void, a: Ranked, b: Ranked) bool {
    if (a.r != b.r) return a.r > b.r;
    return std.mem.lessThan(u8, a.name, b.name);
}

pub fn main(init: std.process.Init) !void {
    var args = init.minimal.args.iterate();
    _ = args.next();
    const size: i64 = if (args.next()) |arg| try std.fmt.parseInt(i64, arg, 10) else 1000;
    const gpa = std.heap.c_allocator;
    const customers = @divTrunc(size, 10) + 1;
    var shelf = std.StringHashMap(Product).init(gpa);
    var k: i64 = 0;
    while (k < products) : (k += 1) {
        try shelf.put(try std.fmt.allocPrint(gpa, "sku-{d}", .{k}), .{ .price = 1 + @rem(k, 97), .stock = 50 + @rem(k, 50) });
    }
    var revenue = std.StringHashMap(i64).init(gpa);
    var orders = std.AutoHashMap(i64, std.ArrayList(i64)).init(gpa);
    var pairs = std.AutoHashMap(i64, void).init(gpa);
    var rejected: i64 = 0;
    var removed: i64 = 0;
    var restocks: i64 = 0;
    var x: i64 = 1;
    var n: i64 = 0;
    while (n < size) : (n += 1) {
        x = @rem(x * 48271, 2147483647);
        const c = @rem(x, customers);
        const pk = @rem(@divTrunc(x, 13), products);
        const qty = 1 + @rem(@divTrunc(x, 7), 5);
        const name = try std.fmt.allocPrint(gpa, "sku-{d}", .{pk});
        const p = shelf.getPtr(name) orelse {
            try shelf.put(name, .{ .price = 1 + @rem(pk, 97), .stock = 100 });
            restocks += 1;
            continue;
        };
        if (p.stock < qty) {
            rejected += 1;
            const kv = shelf.fetchRemove(name).?;
            gpa.free(kv.key);
            gpa.free(name);
            removed += 1;
            continue;
        }
        p.stock -= qty;
        const total = qty * p.price;
        const r = try revenue.getOrPut(name);
        if (r.found_existing) {
            gpa.free(name);
        } else {
            r.value_ptr.* = 0;
        }
        r.value_ptr.* += total;
        const o = try orders.getOrPut(c);
        if (!o.found_existing) o.value_ptr.* = .empty;
        try o.value_ptr.append(gpa, total);
        try pairs.put(c * products + pk, {});
    }
    var ranks: std.ArrayList(Ranked) = .empty;
    var rit = revenue.iterator();
    while (rit.next()) |e| try ranks.append(gpa, .{ .name = e.key_ptr.*, .r = e.value_ptr.* });
    std.mem.sort(Ranked, ranks.items, {}, byRevenue);
    var out_buffer: [256]u8 = undefined;
    var out = std.Io.File.stdout().writer(init.io, &out_buffer);
    for (ranks.items[0..@min(3, ranks.items.len)]) |e| try out.interface.print("{s} {d}\n", .{ e.name, e.r });
    var best: i64 = -1;
    var best_spent: i64 = -1;
    var oit = orders.iterator();
    while (oit.next()) |e| {
        var spent: i64 = 0;
        for (e.value_ptr.items) |t| spent += t;
        if (spent > best_spent or (spent == best_spent and e.key_ptr.* < best)) {
            best = e.key_ptr.*;
            best_spent = spent;
        }
    }
    const mine = orders.get(best).?.items;
    std.mem.sort(i64, mine, {}, std.sort.asc(i64));
    var stock_left: i64 = 0;
    var sit = shelf.valueIterator();
    while (sit.next()) |p| stock_left += p.stock;
    try out.interface.print("{d} {d} {d} {d}\n", .{ orders.count(), best, best_spent, mine[mine.len / 2] });
    try out.interface.print("{d} {d} {d} {d} {d}\n", .{ pairs.count(), rejected, removed, restocks, stock_left });
    try out.interface.flush();
}
