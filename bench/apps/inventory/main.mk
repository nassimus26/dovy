// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Mk, written as main.dovy is: an order book over the
// standard collections. The shelf is a Map from product name to its price
// and stock; SIZE orders from a Lehmer generator format their product's
// name in a scratch arena, look it up, sell from its stock or reject the
// order and take the product off the shelf, which the next order for it
// puts back. Sales go to a Map of revenue per name, a Map from customer to
// the List of their order totals, and a Set of (customer, product) pairs.

import std.math

const PRODUCTS = 1000

struct Product {
    price: int
    stock: int
}

struct Ranked {
    name: str
    r: int
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    customers := size / 10 + 1
    var shelf := Map[str, Product].New(a)
    for k in 0..PRODUCTS {
        try shelf.Set(try a.Fmt("sku-{k}", (k,)), Product(price: 1 + k % 97, stock: 50 + k % 50))
    }
    var revenue := Map[str, int].New(a)
    var orders := Map[int, List[int]].New(a)
    var pairs := Set[int].New(a)
    var rejected := 0
    var removed := 0
    var restocks := 0
    var distinct := 0 // Set has no Len: count the Adds that were new
    var scratch := try Arena.New(sys.heap)
    defer scratch.Free()
    var x := 1
    for _ in 0..size {
        scratch.Reset()
        x = x * 48271 % 2147483647
        c := x % customers
        k := x / 13 % PRODUCTS
        qty := 1 + x / 7 % 5
        name := try scratch.Fmt("sku-{k}", (k,))
        p := shelf.GetMut(&name) else {
            try shelf.Set(try a.Dup(name), Product(price: 1 + k % 97, stock: 100))
            restocks += 1
            continue
        }
        if p.stock < qty {
            rejected += 1
            _ = shelf.Remove(&name)
            removed += 1
            continue
        }
        p.stock -= qty
        total := qty * p.price
        if r := revenue.GetMut(&name) {
            *r += total
        } else {
            try revenue.Set(try a.Dup(name), total)
        }
        mine := try orders.Ensure(c, List[int].New(a))
        try mine.Push(total)
        if try pairs.Add(c * PRODUCTS + k) {
            distinct += 1
        }
    }
    var ranked := List[Ranked].New(a)
    for (key, value) in revenue.Iter() {
        try ranked.Push(Ranked(name: *key, r: *value))
    }
    ranked.Sort(fn(u: &Ranked, v: &Ranked): bool {
        if u.r != v.r {
            return u.r > v.r
        }
        return u.name < v.name
    })
    for i in 0..math.Min(3, ranked.Len()) {
        try sys.Print("{name} {r}\n", (name: ranked[i].name, r: ranked[i].r))
    }
    var best := -1
    var best_spent := -1
    for (key, value) in orders.Iter() {
        var spent := 0
        for t in value.Items() {
            spent += t
        }
        if spent > best_spent || (spent == best_spent && *key < best) {
            best = *key
            best_spent = spent
        }
    }
    buyers := orders.Len()
    mine := orders.GetMut(&best).Must()
    mine.Sort(fn(u: &int, v: &int): bool { return *u < *v })
    var stock_left := 0
    for (key: _, value) in shelf.Iter() {
        stock_left += value.stock
    }
    try sys.Print("{n} {best} {best_spent} {median}\n", (n: buyers, best, best_spent, median: mine[mine.Len() / 2]))
    try sys.Print("{pairs} {rejected} {removed} {restocks} {stock_left}\n", (pairs: distinct, rejected, removed, restocks, stock_left))
}
