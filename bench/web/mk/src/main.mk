// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Why: the web service of bench/web in Mk.
//
// What: World and Message with their JSON, and a handler for each address.
//
// How: the server of std.http, a task for each connection, and the kit pg
// on 32 connections. Statements of one request travel together, in one round
// trip.
// The two ports come as arguments.

import std.http
import std.json
import std.math
import pg

const Rows: int = 10000
const Conns: int = 32
const Read: str = "select id, random_number from world where id = $1"
const Write: str = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id"

export struct Message {
    export message: str
}

export struct World {
    export id: i32
    /// json: "randomNumber"
    export random_number: i32
}

gen json.Codec(Message)
gen json.Codec(World)

// The connections, and the numbers of those that no request uses. The kit's
// own pool cannot be used from a handler of std.http: taking a connection from
// it writes to the pool, which the type of a handler does not allow.
struct App {
    conns: []Mutex[pg.Conn]
    free: &Chan[int]
}

Integer(rng: mut math.Rng): i32 {
    return Cast[i32](rng.Below(u64(Rows)) + 1)
}

One(a: &Arena, io: Io, conn: mut pg.Conn, id: i32): pg.Error!World {
    var params: [1]pg.Param = [pg.Param.I32(v: id)]
    row := try conn.QueryOne(a, io, Read, &params)
    return World(id: try row.I32(0), random_number: try row.I32(1))
}

FindAll(a: &Arena, io: Io, conn: mut pg.Conn, ids: []i32): pg.Error!mut []World from a {
    var pipe := conn.Pipeline()
    onerr pipe.Discard()
    for id in ids {
        var params: [1]pg.Param = [pg.Param.I32(v: id)]
        try pipe.PushQuery(a, Read, &params)
    }
    results := try pipe.Sync(a, io)
    out := try a.Slice[World](ids.Len())
    for i, r in results {
        match r {
            .Query(rows) {
                row := rows.Row(0)
                out[i] = World(id: try row.I32(0), random_number: try row.I32(1))
            }
            .Exec(..) {}
        }
    }
    return out
}

// Reads the rows, gives each a new number, and writes them in one statement.
Change(a: &Arena, io: Io, conn: mut pg.Conn, ids: []i32, rng: mut math.Rng): pg.Error!mut []World from a {
    found := try FindAll(a, io, conn, ids)
    numbers := try a.Slice[i32](ids.Len())
    for i in 0..found.Len() {
        numbers[i] = Integer(rng)
        found[i].random_number = numbers[i]
    }
    var params: [2]pg.Param = [pg.Param.I32Array(v: ids), pg.Param.I32Array(v: numbers[..])]
    _ = try conn.Exec(a, io, Write, &params)
    return found
}

Contains(ids: []i32, id: i32): bool {
    for x in ids {
        if x == id { return true }
    }
    return false
}

Any(a: &Arena, n: int, rng: mut math.Rng): OutOfMemory![]i32 from a {
    ids := try a.Slice[i32](n)
    for i in 0..n { ids[i] = Integer(rng) }
    return ids[..]
}

// Different rows, in order, so that two requests never wait for each other.
Distinct(a: &Arena, n: int, rng: mut math.Rng): OutOfMemory![]i32 from a {
    ids := try a.Slice[i32](n)
    var i := 0
    for i < n {
        id := Integer(rng)
        if Contains(ids[..i], id) { continue }
        ids[i] = id
        i += 1
    }
    ids.Sort(fn(x: &i32, y: &i32): bool { return *x < *y })
    return ids[..]
}

Wanted(query: str): int {
    b := query.AsBytes()
    if b.Len() < 3 { return 1 }
    var n := 0
    for c in b[2..] {
        if c < b'0' || c > b'9' { return 1 }
        n = math.Min(n * 10 + int(c - b'0'), 500)
    }
    return math.Max(n, 1)
}

Reply[T: json.Json](res: mut http.Response, x: &T): http.Error!void {
    try res.Header("Content-Type", "application/json")
    var w := res.Writer()
    try x.FormatJson(mut w)
}

ReplyAll(res: mut http.Response, worlds: []World): http.Error!void {
    try res.Header("Content-Type", "application/json")
    var w := res.Writer()
    try w.Str("[")
    for i, x in worlds {
        if i > 0 { try w.Str(",") }
        try x.FormatJson(mut w)
    }
    try w.Str("]")
}

Handle(app: &App, a: &Arena, io: Io, req: &http.Request, res: mut http.Response, link: &http.Link): http.Error!void {
    if req.path == "/json" {
        m := Message(message: "Hello, World!")
        try Reply(res, &m)
        return
    }
    Stored(app, a, io, req, res) else e {
        res.Status(500)
        try res.Body((try a.Fmt("{e}")).AsBytes())
    }
}

// The answers that come from the database.
Stored(app: &App, a: &Arena, io: Io, req: &http.Request, res: mut http.Response): pg.Error|http.Error!void {
    var rng := try math.Rng.FromIo(io)
    n := Wanted(req.query)
    slot := try app.free.Recv(io)
    defer app.free.Send(io.NoCancel(), slot) else {}
    var held := try app.conns[slot].Lock(io)
    defer held.Unlock()
    conn := held.Mut()
    if req.path == "/db" {
        w := try One(a, io, conn, Integer(mut rng))
        try Reply(res, &w)
    } else if req.path == "/queries" {
        worlds := try FindAll(a, io, conn, try Any(a, n, mut rng))
        try ReplyAll(res, worlds[..])
    } else if req.path == "/updates" {
        worlds := try Change(a, io, conn, try Distinct(a, n, mut rng), mut rng)
        try ReplyAll(res, worlds[..])
    } else {
        res.Status(404)
    }
}

CloseAll(conns: HeapList[Mutex[pg.Conn]], keep: &Alloc, io: Io) {
    var left := conns
    for left.Len() > 0 {
        if conn := left.Pop() { conn.Into().Close(io) }
    }
    left.FreeEmpty(keep)
}

export Main(sys: &System): pg.Error|http.Error|ParseError!void {
    var arena := try Arena.New(sys.heap)
    defer arena.Free()
    config := pg.Config(
        host: "127.0.0.1",
        port: Cast[u16](try sys.args[2].ParseInt()),
        user: "bench",
        password: "",
        database: "bench",
        ssl_mode: pg.SslMode.Disable,
        ..zero
    )
    keep := sys.heap.Alloc()
    free := try Chan[int].New(keep, Conns)
    var conns := HeapList[Mutex[pg.Conn]].New(keep)
    defer CloseAll(conns, keep, sys.io)
    try conns.Reserve(keep, Conns)
    for i in 0..Conns {
        conn := Mutex[pg.Conn].New(try pg.Connect(sys.heap, &arena, sys.io, &config))
        conns.Push(keep, conn) else {
            conn.Into().Close(sys.io)
            fail OutOfMemory
        }
        try free.Send(sys.io, i)
    }
    app := App(conns: conns.Items(), free: &free)
    port := sys.args[1]
    try http.ServeWith(sys, try arena.Fmt("127.0.0.1:{port}"), &http.DefaultServerOptions, &app, Handle)
}
