// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Mk at its best: a route is looked up once, and its key made in one
// arena that starts again with each line.

import std.math

// A log report in Mk, written as main.go is: a web server's log split
// into lines and fields, summed per route in a map, sorted for its
// percentiles and its busiest routes.

const Methods: [6]str = ["GET", "GET", "GET", "POST", "PUT", "DELETE"]
const Paths: [6]str = ["/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"]

struct Route {
    name: str
    count: int
    errors: int
    total: int
    worst: int
}

MakeLog(a: &Arena, size: int): OutOfMemory|WriteError!str from a {
    var t := Text.New(a)
    var w := t.Writer()
    var x := 1
    for i in 0..size {
        x = x * 48271 % 2147483647
        second := i * 86400 / size
        path := Paths[x / 120 % 6]
        roll := x / 7 % 100
        status := if roll < 90 { 200 } else if roll < 94 { 404 } else if roll < 97 { 500 } else { 503 }
        micros := 100 + x / 3 % 5000 + (if status >= 500 { 20000 } else { 0 })
        try Print(mut w, "2026-12-11T{h:02}:{m:02}:{s:02}Z host-{host} {method} {path}",
            (h: second / 3600, m: second / 60 % 60, s: second % 60, host: x % 20, method: Methods[x / 20 % 6], path))
        if path.StartsWith("/api/") {
            try Print(mut w, "/{id}", (id: x / 720 % 100000))
        }
        try Print(mut w, " {status} {micros}\n", (status, micros))
    }
    return t.Done()
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    text := try MakeLog(a, size)
    var routes := Map[str, Route].New(a)
    var hosts := Map[str, int].New(a)
    var hours: [24]int = [0; 24]
    var latencies := List[int].New(a)
    var errors := 0
    var scratch := try Arena.New(sys.heap)
    defer scratch.Free()
    for line in text.Lines() {
        scratch.Reset()
        var cut: [6]str = [""; 6]
        var k := 0
        for f in line.Split(" ") {
            cut[k] = f
            k += 1
        }
        var parts: [4]str = [""; 4]
        var np := 0
        for p in cut[3].Split("/") {
            if np < 4 {
                parts[np] = p
            }
            np += 1
        }
        path := if np == 4 { try scratch.Fmt("/{p1}/{p2}/:id", (p1: parts[1], p2: parts[2])) } else { cut[3] }
        key := try scratch.Fmt("{m} {path}", (m: cut[2], path))
        status := try cut[4].ParseInt()
        micros := Cast[int](try cut[5].ParseInt())
        route := routes.GetMut(&key) else {
            name := try a.Dup(key)
            try routes.Ensure(name, Route(name: name, count: 0, errors: 0, total: 0, worst: 0))
        }
        route.count += 1
        route.total += micros
        if micros > route.worst {
            route.worst = micros
        }
        if status >= 500 {
            route.errors += 1
            errors += 1
            h := try hosts.Ensure(cut[1], 0)
            *h += 1
        }
        hour := Cast[int](try cut[0][11..13].ParseInt())
        hours[hour] += 1
        try latencies.Push(micros)
    }
    latencies.Sort(fn(x: &int, y: &int): bool { return *x < *y })
    n := latencies.Len()
    try sys.Print("{n} {r} {errors} {p50} {p99}\n", (n, r: routes.Len(), errors, p50: latencies[n / 2], p99: latencies[n * 99 / 100]))
    var busiest := List[Route].New(a)
    for (key: _, value) in routes.Iter() {
        try busiest.Push(*value)
    }
    busiest.Sort(fn(x: &Route, y: &Route): bool {
        if x.count != y.count {
            return x.count > y.count
        }
        return x.name < y.name
    })
    for i in 0..math.Min(5, busiest.Len()) {
        r := &busiest[i]
        try sys.Print("{name} {count} {errors} {mean} {worst}\n", (name: r.name, count: r.count, errors: r.errors, mean: r.total / r.count, worst: r.worst))
    }
    var worst_host := ""
    var worst_count := 0
    for (key, value) in hosts.Iter() {
        if *value > worst_count || (*value == worst_count && *key < worst_host) {
            worst_host = *key
            worst_count = *value
        }
    }
    var hour := 0
    for h in 0..24 {
        if hours[h] > hours[hour] {
            hour = h
        }
    }
    try sys.Print("{worst_host} {worst_count} {hour} {c}\n", (worst_host, worst_count, hour, c: hours[hour]))
}
