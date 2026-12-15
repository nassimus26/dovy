# Distributed systems

A Dovy program can run as a cluster: the same executable on several machines, which find each other and share work through the same ideas as fibers on one machine. A remote task is an `async` block that runs elsewhere, a remote object is a `shared class` called over the network, and a cluster channel is a `Channel` with ends on several nodes. What is different is that the network can fail, so every remote operation returns a `Result`, and every distributed feature can be tested inside one process, with a simulated network that loses messages, cuts the cluster in two and crashes nodes, deterministically.

This guide explains the concepts, the API of each part, when to choose which, and the pitfalls, with complete programs. Each program on this page is one of the compiler's conformance tests and prints what is shown under it. They run their cluster in one process with `cluster.simulate`; the same code runs on real machines with `cluster.join`. The [concurrency guide](09-concurrency.md) covers the single-machine model this builds on.

## The concepts

| Concept | What it is | Single-machine equivalent |
|---|---|---|
| Node | One running copy of the program, with its own memory and disk | A process |
| Cluster | The nodes that know each other, kept by gossip with failure detection | |
| Entry point | A named handler a node serves: `node.handle(name) { }`, or a typed `Endpoint<In, Out>` | A function |
| Remote task | A block that runs on another node: `on.run(node) { }`, `on.spawn(node) { }` | `async { }`, `scope.spawn { }` |
| Placement | A rule that picks the node: any, least loaded, owner of a key, one node | The scheduler |
| Remote object | A `shared class` published by name and called through `Remote<T>` | A `shared class` |
| Sharded object | One object per key, made on the node that owns the key | A `ConcurrentMap` of objects |
| Cluster channel | A channel owned by one node with ends on others | `Channel<T>` |
| Replicated object | State kept on several nodes by Raft consensus | A `shared class` that survives a crash |
| Distributed collection | A list split into partitions processed where they are | `parMap` |

### What may cross machines

A value sent to another node must mean the same thing there. The compiler checks that everything a remote block captures, every argument of a remote method and every item of a cluster channel is **transferable**: numbers, strings, values, enums, tuples and collections of transferable types. A `shared class` instance is not transferable (it has an identity and a lock on one machine): publish it as a remote object and pass its name instead. Functions are not sent either: a remote block is compiled into the build as an entry point, so every node already has its code, and only its captured values travel.

### Failure is a value

Every remote call returns `Result<T, RemoteError>`, and the error says what happened:

| `RemoteErrorKind` | Meaning | Retry? |
|---|---|---|
| `NodeLost` | The node was declared lost by failure detection | Elsewhere, if the work is idempotent |
| `Unreachable` | No route to the node now | Yes (`isTransient`) |
| `TimedOut` | No answer within `callTimeout` | Only if idempotent: it may have run |
| `Gone` | No such entry point or object (unpublished, or never there) | No |
| `Incompatible` | The two builds disagree on the shape of a value | No: see rolling upgrades |
| `Rejected` | The node refused the work (shutting down, over its limits) | Later |
| `Cancelled` | The caller or a deadline cancelled the work | No |
| `Failed` | The remote code failed; `detail` and `trace` say how | Only if the failure is transient |

`e.isTransient` tells whether the same call may succeed if tried again, and `retry` from the `resilience` package does that with back-off.

## Joining a cluster

`cluster.join(ClusterConfig(...))` starts a node and joins the others through seed addresses. Membership is kept by gossip: each node probes a few others every `probeInterval`, a node that does not answer is suspected, then declared lost after `suspectTimeout` on every side, and a node that comes back is a new node. Labels let a node say what it is for (`"worker"`, `"gpu"`), and `nodes(label = ...)` finds them.

```kotlin dovy
import cluster
import cluster.{Cluster, ClusterConfig, Endpoint, RemoteErrorKind, MemberState, Node}

// Waits up to ten seconds for `ready`, polling.
fun waitFor(ready: () -> Bool): Bool {
    var tries = 0
    while tries < 200 {
        if ready() {
            return true
        }
        sleep(Duration(50000000))
        tries += 1
    }
    return false
}

fun lost(on: Cluster, node: Node): Bool = (on.stateOf(node) ?? MemberState.Alive) == MemberState.Lost

fun ids(nodes: List<Node>): String = nodes.map { it.id.split("-")[0] }.join(",")

value Order(item: String, count: Int, rush: Bool)

value Quote(total: Int, notes: List<String>)

fun pricing(): Endpoint<Order, Quote> = Endpoint<Order, Quote>("pricing.quote")

fun main() {
    let a = cluster.join(ClusterConfig(name = "a", labels = ["seed"])).ok() ?? fail("a")
    let seed = "127.0.0.1:${a.node.port}"
    let b = cluster.join(ClusterConfig(name = "b", seeds = [seed], labels = ["worker"])).ok() ?? fail("b")
    let c = cluster.join(ClusterConfig(name = "c", seeds = [seed], labels = ["worker"])).ok() ?? fail("c")
    print(waitFor { a.nodes().count == 3 and b.nodes().count == 3 and c.nodes().count == 3 })
    print("${ids(b.nodes(label = "worker"))} ${ids(a.nodes(label = "seed"))} ${ids(c.nodes(label = "none"))}")

    b.handle("double") { r -> Ok("${((r.payload.decodeUtf8() ?? "0").toInt() ?? 0) * 2}".bytes()) }
    b.handle("who") { r -> Ok(r.from.id.split("-")[0].bytes()) }
    b.handle("refuse") { r -> Err("not today") }
    b.handle("crash") { r -> fail("boom") }
    print(a.call(b.node, "double", "21".bytes()).ok()?.decodeUtf8())
    print(c.call(b.node, "who", Bytes.empty()).ok()?.decodeUtf8())
    print(b.call(b.node, "double", "5".bytes()).ok()?.decodeUtf8())
    for name in ["nothing", "refuse", "crash"] {
        match a.call(b.node, name, Bytes.empty()) {
            Ok(_) -> print("$name ok?")
            Err(e) -> print("$name ${e.kind == RemoteErrorKind.Gone} ${e.kind == RemoteErrorKind.Failed} ${e.isTransient}")
        }
    }

    cluster.serve(b, pricing()) { o -> Quote(o.count * (if o.rush { 15 } else { 10 }), [o.item]) }
    let q = cluster.request(a, b.node, pricing(), Order("pen", 3, true)).ok()
    print("${q?.total} ${q?.notes}")
    let wrong = Endpoint<String, Int>("pricing.quote")
    match cluster.request(a, b.node, wrong, "pen") {
        Ok(_) -> print("decoded?")
        Err(e) -> print("${e.kind == RemoteErrorKind.Incompatible} ${e.detail.isEmpty}")
    }

    c.close()
    print(waitFor { lost(a, c.node) and lost(b, c.node) })
    print("${a.nodes().count} ${b.nodes().count}")
    match a.call(c.node, "who", Bytes.empty()) {
        Ok(_) -> print("lost ok?")
        Err(e) -> print("${e.kind == RemoteErrorKind.NodeLost} ${e.isTransient}")
    }
    b.close()
    a.close()
}
```

```text
true
b,c a 
42
c
10
nothing true false false
refuse false true false
crash false true false
45 [pen]
true false
true
2 2
true true
```

| `ClusterConfig` field | Default | Meaning |
|---|---|---|
| `name`, `host`, `port` | `"dovy"`, `127.0.0.1`, any free port | The node's name and address |
| `seeds` | none | Addresses of nodes to join through |
| `labels` | none | What this node offers, for placements |
| `probeInterval`, `probeTimeout`, `suspectTimeout` | 200 ms, 150 ms, 1 s | Failure detection: how fast a lost node is noticed, against how many false alarms |
| `callTimeout` | 10 s | The longest a remote call waits |
| `taskTimeout` | 1 h | The longest a caller waits for a remote task; it is then cancelled where it runs |
| `leaseTtl` | 10 s | A remote task whose starting node stops renewing its lease stops |

Typed endpoints (`Endpoint<Order, Quote>`, served with `cluster.serve` and called with `cluster.request`) encode their values in Dovy's binary format and check both sides agree, which is how the mismatched endpoint above fails with `Incompatible` instead of decoding garbage.

## Remote tasks

`on.run(node) { }` runs a block on another node and gives its value back as a `Result`. What the block captures is copied there, and the block reads that node's own state, such as its disk. A failure in the block comes back as `Failed`; a lost node as `NodeLost`. The task stops when its caller stops waiting, and once the node that started it is lost.

```kotlin dovy
import cluster
import cluster.{MemberState, RemoteErrorKind, Simulation}
import fs

value Shard(pub name: String, pub values: List<Int>)

fun analyse(shard: Shard): Int = shard.values.fold(0) { sum, v -> sum + v * v }

fun converged(sim: Simulation, count: Int): Bool = sim.running().all { it.nodes().count == count }

fun main() {
    let sim = cluster.simulate(nodes = 3).ok() ?? fail("start")
    var tries = 0
    while not converged(sim, 3) and tries < 400 {
        sleep(Duration(50000000))
        tries += 1
    }
    let a = sim.at(0) ?? fail("a")
    let b = sim.at(1) ?? fail("b")
    let c = sim.at(2) ?? fail("c")

    let shard = Shard("s1", [1, 2, 3])
    print(a.run(b.node) { analyse(shard) })
    let factor = 10
    print(a.run(c.node) { shard.values.map { it * factor } })
    // A task that returns nothing, and one that reads what it wrote: it
    // runs with the disk of the node it runs on.
    print(a.run(b.node) { fs.writeText("seen.txt", shard.name).ok() ?? fail("write") })
    print(a.run(b.node) { fs.readText("seen.txt").ok() ?? "" })
    print(a.run(c.node) { fs.exists("seen.txt") })
    // On the caller's own node too.
    print(a.run(a.node) { "${shard.name} at home" })
    // Many at once, from tasks of the caller.
    let parts = [Shard("x", [1]), Shard("y", [2, 2]), Shard("z", [3, 3, 3])]
    let tasks = parts.map { p -> async { a.run(c.node) { analyse(p) } } }
    print(tasks.map { (await it).ok() ?? -1 })

    let failed = a.run(b.node) { if shard.values.count > 2 { fail("too big: ${shard.name}") } else { 0 } }
    match failed {
        Ok(_) -> print("ran?")
        Err(e) -> print("${e.kind == RemoteErrorKind.Failed} ${e.detail}")
    }
    // A caller that stops waiting cancels the task where it runs.
    let stopped = timeout(Duration(300000000)) {
        a.run(b.node) {
            var i = 0
            while i < 400 {
                fs.writeText("count", "$i").ok() ?? fail("count")
                sleep(Duration(50000000))
                i += 1
            }
            i
        }
    }
    print(stopped == null)
    sleep(Duration(800000000))
    let before = sim.run(1) { fs.readText("count").ok() ?? "" }
    sleep(Duration(500000000))
    let after = sim.run(1) { fs.readText("count").ok() ?? "" }
    print("${before != ""} ${before == after}")

    // A task holds a lease from the node that started it: once that node
    // is lost, the task is cancelled on the node it runs on.
    let long = async {
        c.run(b.node) {
            var i = 0
            while i < 400 {
                fs.writeText("tick", "$i").ok() ?? fail("tick")
                sleep(Duration(50000000))
                i += 1
            }
            i
        }
    }
    sleep(Duration(300000000))
    sim.crash(2)
    tries = 0
    while (b.stateOf(c.node) ?? MemberState.Alive) != MemberState.Lost and tries < 400 {
        sleep(Duration(50000000))
        tries += 1
    }
    sleep(Duration(500000000))
    let first = sim.run(1) { fs.readText("tick").ok() ?? "" }
    sleep(Duration(500000000))
    let second = sim.run(1) { fs.readText("tick").ok() ?? "" }
    print("${first != ""} ${first == second}")
    print((await long).ok() == null)
    let lost = a.run(c.node) { 1 }
    match lost {
        Ok(_) -> print("ran on a crashed node?")
        Err(e) -> print(e.isTransient)
    }
    sim.close()
}
```

```text
Ok(14)
Ok([10, 20, 30])
Ok(())
Ok(s1)
Ok(false)
Ok(s1 at home)
[1, 8, 27]
true too big: s1
true
true true
true true
true
true
```

`on.spawn(node) { }` starts long-lived remote work owned by the current `TaskScope`: closing the scope cancels it where it runs. `on.parMap(items, placement) { }` runs a block per item on the nodes a placement picks and gives the values in order, and `on.race(nodes) { }` runs the block on every node and keeps the first answer, cancelling the others:

```kotlin dovy
import cluster
import cluster.{Cluster, Node, RemoteErrorKind, Simulation}

fun converged(sim: Simulation, count: Int): Bool = sim.running().all { it.nodes().count == count }

fun square(n: Int): Int = n * n

fun hereId(): String = cluster.here()?.node?.id ?? "?"

fun main() {
    let sim = cluster.simulate(nodes = 3).ok() ?? fail("start")
    var tries = 0
    while not converged(sim, 3) and tries < 400 {
        sleep(Duration(50000000))
        tries += 1
    }
    let a = sim.at(0) ?? fail("a")
    let b = sim.at(1) ?? fail("b")
    let c = sim.at(2) ?? fail("c")
    mapping(a)
    racing(a, b, c)
    sim.close()
}

fun mapping(a: Cluster) {
    // Each item on a node of its own, round the members; values in order.
    let offset = 100
    let squares = a.parMap([1, 2, 3, 4, 5, 6], cluster.any()) { n -> square(n) + offset }
    print(squares.ok() ?? List<Int>())
    let placed = a.parMap(["x", "y", "z"], cluster.any()) { s -> hereId() }
    let places = placed.ok() ?? List<String>()
    print(Set.of(places).count)
    // The first error in the items' order is the call's.
    let failed = a.parMap([1, 2, 3], cluster.any()) { n -> if n >= 2 { fail("bad $n") } else { n } }
    match failed {
        Ok(_) -> print("no error?")
        Err(e) -> print("${e.kind == RemoteErrorKind.Failed} ${e.detail}")
    }
    let none = a.parMap(List<Int>(), cluster.any()) { n -> n }
    print(none.ok() ?? [-1])
}

fun racing(a: Cluster, b: Cluster, c: Cluster) {
    // The fastest node wins; the others are cancelled where they run.
    let nodes = [b.node, c.node]
    let winner = a.race(nodes) {
        let me = hereId()
        if me == nodes[0].id {
            sleep(Duration(20000000))
        } else {
            sleep(Duration(2000000000))
        }
        me
    }
    print((winner.ok() ?? "") == b.node.id)
    sleep(Duration(100000000))
    print(c.remoteTasks())
    // An error wins only when every node gives one.
    let survivor = a.race(nodes) {
        if hereId() == nodes[0].id { fail("down") } else { "up" }
    }
    print(survivor.ok() ?? "none")
    let lost = a.race<String>(nodes) { fail("all down") }
    match lost {
        Ok(_) -> print("won?")
        Err(e) -> print("${e.kind == RemoteErrorKind.Failed} ${e.detail}")
    }
}
```

```text
[101, 104, 109, 116, 125, 136]
3
true bad 2
[]
true
0
up
true all down
```

### Placements

| Placement | Picks | Use for |
|---|---|---|
| `cluster.any()` | The live members in turn | Spreading stateless work |
| `cluster.least(Load.Tasks)`, `Load.Memory` | The least loaded by what each node reports | Uneven work |
| `cluster.owner(key)` | The node that owns the key, by rendezvous hashing; the same answer from every node | Work on data kept by key |
| `cluster.on(node)` | That node, while it is live | Data that lives on one node |
| `cluster.here()` | Inside a remote task: the node it runs on | |

`on.pick(placement)` tells which node a placement would choose, and `on.leastLoaded()` is a shortcut.

### Context and deadlines travel

A `ContextKey` made with `cluster.travelling`, or any key whose type is transferable, goes with a remote task to its node, so a request id set at the edge of the system is visible in every remote task the request starts. The deadline of the innermost `timeout` around a call travels too, and stops the remote task when it passes: a timeout on the caller really stops the work, everywhere.

## Remote objects

A `shared class` in a file that imports `cluster` can be published on one node and found from the others by name. Its methods are called through a `Remote<T>` as if it were local, each call returning a `Result` of what the method returns. The object stays where it was published, and its lock works as on one machine: every node sees the same orders.

```kotlin dovy
import cluster
import cluster.{Remote, RemoteErrorKind}

value Order(pub item: String, pub quantity: Int)

shared class OrderBook {
    var orders: List<Order> = []

    pub fun place(order: Order): Int {
        orders.add(order)
        return orders.count
    }

    pub fun total(item: String): Int = orders.filter { it.item == item }.fold(0) { sum, o -> sum + o.quantity }

    pub fun items(): List<String> = orders.map { it.item }

    pub fun clear() {
        orders = []
    }

    pub fun check(quantity: Int): Int {
        if quantity < 0 {
            fail("negative quantity $quantity")
        }
        return quantity
    }
}

fun converged(sim: cluster.Simulation): Bool = sim.running().all { it.nodes().count == 3 }

fun main() {
    let sim = cluster.simulate(nodes = 3).ok() ?? fail("start")
    let a = sim.at(0) ?? fail("a")
    let b = sim.at(1) ?? fail("b")
    let c = sim.at(2) ?? fail("c")
    var tries = 0
    while not converged(sim) and tries < 400 {
        sleep(Duration(50000000))
        tries += 1
    }
    let book = OrderBook()
    cluster.publish(b, "orders", book)

    // Found from another node, and from the node that serves it.
    let fromA: Remote<OrderBook> = cluster.lookup<OrderBook>(a, "orders").ok() ?? fail("lookup")
    print(fromA.node.id == b.node.id)
    let fromB = cluster.lookup<OrderBook>(b, "orders").ok() ?? fail("lookup on b")
    print(fromB.node.id == b.node.id)

    print(fromA.place(Order("apple", 3)))
    print(fromA.place(Order("pear", 2)).ok())
    let fromC = cluster.lookup<OrderBook>(c, "orders").ok() ?? fail("lookup from c")
    print(fromC.place(Order("apple", 4)))
    print(fromC.total("apple"))
    print(fromA.items().ok())
    // The object itself sees every call.
    print(book.total("apple"))

    // A failure in the method fails the call, not the node.
    match fromA.check(-1) {
        Ok(_) -> print("checked?")
        Err(e) -> print("${e.kind == RemoteErrorKind.Failed} ${e.detail}")
    }
    print(fromA.check(5))
    print(fromA.clear().ok() != null)
    print(book.items())

    // No such object.
    match cluster.lookup<OrderBook>(a, "missing") {
        Ok(_) -> print("found?")
        Err(e) -> print(e.kind == RemoteErrorKind.Gone)
    }
    // Unpublished: the remote still names it, and its calls are gone.
    cluster.unpublish(b, "orders")
    match fromA.total("apple") {
        Ok(_) -> print("still there?")
        Err(e) -> print(e.kind == RemoteErrorKind.Gone)
    }
    sim.close()
}
```

```text
true
true
Ok(1)
2
Ok(3)
Ok(7)
[apple, pear, apple]
7
true negative quantity -1
Ok(5)
true
[]
true
true
```

Remote calls follow the same lock rules as local ones: a `shared class` method holding its lock may not make a remote call (it may park), so no remote round trip ever happens under an object lock unless the method is marked `@ParksLocked`.

## Sharded objects

When there are many objects, one per account, per user or per order book, put each on the node that owns its key. `cluster.sharded<K, T>(on, name) { key -> make }` gives a `Sharded<K, T>` whose `at(key)` returns the `Remote<T>` for that key, creating the object on its owner node on first use. Every node agrees on the owner, and many fibers asking at once still make one object.

```kotlin dovy
import cluster
import cluster.{Cluster, Sharded, Simulation}

shared class Account(pub id: String) {
    var balance = 0

    pub fun deposit(amount: Int): Int {
        balance += amount
        return balance
    }

    pub fun owner(): String = id
}

fun converged(sim: Simulation, count: Int): Bool = sim.running().all { it.nodes().count == count }

fun accounts(on: Cluster): Sharded<String, Account> = cluster.sharded<String, Account>(on, "accounts") { key -> Account(key) }

fun main() {
    let sim = cluster.simulate(nodes = 3).ok() ?? fail("start")
    var tries = 0
    while not converged(sim, 3) and tries < 400 {
        sleep(Duration(50000000))
        tries += 1
    }
    let a = sim.at(0) ?? fail("a")
    let b = sim.at(1) ?? fail("b")
    let c = sim.at(2) ?? fail("c")
    let fromA = accounts(a)
    let fromB = accounts(b)
    let fromC = accounts(c)

    let keys = ["alice", "bob", "carol", "dave", "erin", "frank", "grace", "heidi"]
    // Every node agrees on each key's owner, and the keys spread out.
    print(keys.all { fromA.owner(it)?.id == fromB.owner(it)?.id and fromB.owner(it)?.id == fromC.owner(it)?.id })
    print(Set.of(keys.map { fromA.owner(it)?.id ?? "" }).count > 1)

    // Deposits from three nodes reach one object per key.
    for k in keys {
        _ = (fromA.at(k).ok() ?? fail("at")).deposit(10)
        _ = (fromB.at(k).ok() ?? fail("at")).deposit(5)
    }
    let alice = fromC.at("alice").ok() ?? fail("alice")
    print(alice.deposit(1))
    print(alice.owner())
    print(alice.node.id == (fromA.owner("alice")?.id ?? ""))
    // Made at once from many tasks: still one object.
    let tasks = [0, 1, 2, 3].map { i -> async { (fromA.at("new").ok() ?? fail("new")).deposit(1).ok() ?? -1 } }
    print(tasks.map { await it }.sorted())
    sim.close()
}
```

```text
true
true
Ok(16)
Ok(alice)
true
[1, 2, 3, 4]
```

When membership changes, `consensus.sharded` moves objects whose owner changed: the old owner takes a `snapshot()`, the new one `restore`s it, and an owner table with epochs makes sure no two nodes serve the same key at once.

## Channels across machines

`cluster.channel<T>(owner, name, capacity)` makes a channel owned by one node; `cluster.openChannel<T>(other, name)` opens an end on another. Sending works like a local channel with credit-based backpressure: a producer on another node waits while the owner's buffer is full, items from one producer arrive in order, closing works the same, and `select` mixes remote ends and local channels.

```kotlin dovy
import cluster
import cluster.{ChannelClose, RemoteErrorKind, Simulation}

value Order(pub id: Int, pub item: String)

fun converged(sim: Simulation, count: Int): Bool = sim.running().all { it.nodes().count == count }

fun main() {
    let sim = cluster.simulate(nodes = 3).ok() ?? fail("start")
    var tries = 0
    while not converged(sim, 3) and tries < 400 {
        sleep(Duration(50000000))
        tries += 1
    }
    let a = sim.at(0) ?? fail("a")
    let b = sim.at(1) ?? fail("b")
    let c = sim.at(2) ?? fail("c")

    // Owned by `a`, with room for 4 orders; `b` produces, `a` consumes.
    let orders = cluster.channel<Order>(a, "orders", capacity = 4)
    let producer = async {
        let out = cluster.openChannel<Order>(b, "orders").ok() ?? fail("open on b")
        for i in 1..20 {
            out.send(Order(i, "item$i"))
        }
        out.close()
        print(out.owner.id == a.node.id)
    }
    sleep(Duration(200000000))
    // The buffer is full and the producer waits: nothing was lost.
    var ids: List<Int> = []
    while ids.count < 20 {
        let o = orders.receive() ?? break
        ids.add(o.id)
    }
    await producer
    var expected: List<Int> = []
    for i in 1..20 {
        expected.add(i)
    }
    print(ids == expected)

    // A consumer on another node; the owner closes after sending.
    let done = cluster.channel<String>(c, "done", capacity = 2)
    let reader = async {
        let input = cluster.openChannel<String>(a, "done").ok() ?? fail("open on a")
        var got: List<String> = []
        for s in input {
            got.add(s)
        }
        "${got} ${input.closedBy() == ChannelClose.Normal}"
    }
    for s in ["x", "y", "z"] {
        done.send(s)
    }
    done.close()
    print(await reader)
    print(done.trySend("late"))

    // `select` over ends on other nodes and a local channel together.
    let left = cluster.channel<Int>(b, "left", capacity = 4)
    let right = cluster.channel<Int>(c, "right", capacity = 4)
    let lefts = cluster.openChannel<Int>(a, "left").ok() ?? fail("left")
    let rights = cluster.openChannel<Int>(a, "right").ok() ?? fail("right")
    let local = Channel<Int>(4)
    let feeder = async {
        for i in 1..3 {
            left.send(i)
            right.send(10 * i)
        }
        local.send(100)
        left.close()
        right.close()
        local.close()
    }
    var total = 0
    var arms = 0
    while true {
        let got = select {
            x from lefts -> x
            y from rights -> y
            z from local -> z
        } ?? break
        total += got
        arms += 1
    }
    await feeder
    print("$arms $total")
    let idle = cluster.channel<Int>(b, "idle")
    let idles = cluster.openChannel<Int>(a, "idle").ok() ?? fail("idle")
    let waited = select {
        x from idles -> "got $x"
        after Duration(100000000) -> "idle"
    }
    print(waited)
    idle.close()

    // A lost owner is not the end of the data.
    let feed = cluster.channel<Int>(c, "feed", capacity = 8)
    feed.send(1)
    let end = cluster.openChannel<Int>(b, "feed").ok() ?? fail("open feed")
    print(end.receive())
    sim.crash(2)
    match end.receiveResult() {
        Ok(x) -> print("received $x?")
        Err(e) -> print("${e.kind == RemoteErrorKind.NodeLost or e.kind == RemoteErrorKind.Unreachable} ${end.closedBy() == ChannelClose.NodeLost}")
    }
    match end.sendResult(2) {
        Ok(_) -> print("sent?")
        Err(e) -> print(e.isTransient)
    }
    match cluster.openChannel<Int>(a, "missing") {
        Ok(_) -> print("found?")
        Err(e) -> print(e.kind == RemoteErrorKind.Gone)
    }
    sim.close()
}
```

```text
true
true
[x, y, z] true
false
7 166
idle
1
true true
true
true
```

This is the producer-consumer pattern of [Producers and consumers](21-producer-consumer.md) across machines: the same rules about closing and capacities apply, plus one more: a channel whose owner is lost closes, and `closedBy()` says whether it closed normally or because its owner was lost.

## Replicated state

State that must survive the loss of a node is kept by a replicated object. `consensus.replicated<S, C>(on, name, initial, replicas = 3) { state, command -> newState }` keeps a value of type `S` on several nodes and changes it only through commands of type `C`, which Raft puts in the same order on every replica. `apply(command)` returns once a majority has it; `read { }` sees every command applied before it, from any node. Logs are compacted every `compactEvery` commands. When the leader's node leaves, the others elect a new leader and go on with the same state.

```kotlin dovy
import cluster
import cluster.{ClusterConfig, Cluster}
import cluster.consensus
import cluster.consensus.{Replicated}

enum Command { Credit(account: String, amount: Int), Close(account: String) }

value Ledger(balances: Map<String, Int>, closed: List<String>) {
    internal fun credit(account: String, amount: Int): Ledger {
        if closed.contains(account) {
            return self
        }
        var b = balances
        b[account] = (b[account] ?? 0) + amount
        return Ledger(b, closed)
    }

    internal fun close(account: String): Ledger {
        var c = closed
        c.add(account)
        return Ledger(balances, c)
    }
}

fun waitFor(ready: () -> Bool): Bool {
    var tries = 0
    while tries < 400 {
        if ready() {
            return true
        }
        sleep(Duration(25000000))
        tries += 1
    }
    return false
}

fun declare(on: Cluster): Replicated<Ledger, Command> =
    consensus.replicated<Ledger, Command>(on, "ledger", Ledger(Map(), []), replicas = 3, compactEvery = 5) { state, command ->
        match command {
            Command.Credit(account, amount) -> state.credit(account, amount)
            Command.Close(account) -> state.close(account)
        }
    }.ok() ?? fail("replicated")

fun balance(l: Replicated<Ledger, Command>, account: String): Int =
    l.read({ it.balances[account] ?? 0 }).ok() ?? -1

fun main() {
    let a = cluster.join(ClusterConfig(name = "a")).ok() ?? fail("a")
    let seed = "127.0.0.1:${a.node.port}"
    let b = cluster.join(ClusterConfig(name = "b", seeds = [seed])).ok() ?? fail("b")
    let c = cluster.join(ClusterConfig(name = "c", seeds = [seed])).ok() ?? fail("c")
    print(waitFor { a.nodes().count == 3 and b.nodes().count == 3 and c.nodes().count == 3 })
    let nodes = [a, b, c]
    let ledgers = nodes.map { declare(it) }
    print(ledgers.all({ it.isReplica }))
    print(ledgers.map({ it.replicas.map({ n -> n.id }) }).all({ it == ledgers[0].replicas.map({ n -> n.id }) }))

    // Commands from every node, in turn.
    for i in 0..<9 {
        let r = ledgers[i % 3].apply(Command.Credit("ann", 10))
        print("credit $i ${r.ok() != null}")
    }
    _ = ledgers[1].apply(Command.Close("bob")).ok() ?? fail("close")
    _ = ledgers[2].apply(Command.Credit("bob", 5)).ok() ?? fail("credit bob")
    print(ledgers.map({ balance(it, "ann") }))
    print(ledgers.map({ balance(it, "bob") }))
    print(ledgers[0].read({ it.closed }).ok() ?? [])

    // The leader's node leaves; the other two go on with the same state.
    let leaderId = ledgers[0].leader()?.id ?? ""
    var lost = 0
    for i in 0..2 {
        if nodes[i].node.id == leaderId {
            lost = i
        }
    }
    ledgers[lost].close()
    nodes[lost].close()
    let left = [0, 1, 2].filter { it != lost }
    let first = ledgers[left[0]]
    let second = ledgers[left[1]]
    print(first.apply(Command.Credit("ann", 1)).ok() != null)
    print(second.apply(Command.Credit("ann", 1)).ok() != null)
    print("${balance(first, "ann")} ${balance(second, "ann")}")
    print((first.leader()?.id ?? "") != leaderId)
    first.close()
    second.close()
    nodes[left[0]].close()
    nodes[left[1]].close()
}
```

```text
true
true
true
credit 0 true
credit 1 true
credit 2 true
credit 3 true
credit 4 true
credit 5 true
credit 6 true
credit 7 true
credit 8 true
[90, 90, 90]
[0, 0, 0]
[bob]
true
true
92 92
true
```

The transition function must be deterministic (the same state and command give the same new state on every replica): no clock, no random numbers, no I/O. Leases and fencing tokens protect what replicated state guards outside itself: a node holding a lease runs its tasks under the lease's fence token, and a store guarded by a `FenceGate` refuses the late write of a node whose lease was taken over.

## Distributed collections

`on.distributed(items)` splits a list into partitions processed on the cluster's nodes. `map`, `filter`, `flatMap`, `groupBy` and `reduce` are written as on a list, narrow stages run together where each partition is, `groupBy` moves data between nodes once, and `collect` runs the job:

```kotlin dovy preview
let d = a.distributed(sales)
let amounts = d.filter { it.country == "FR" }.map { it.amount * 2 }.collect()      // Ok([6, 14, 22, 34])
let total = d.map { it.amount }.reduce { x, y -> x + y }                          // Ok(56)
```

A stage function that may park must be `@Idempotent`, since a partition whose node is lost runs again elsewhere.

## Tensors across machines

A `Mesh` is a set of devices on several nodes. A tensor is split over it along an axis with `t.shard(mesh, axis)`, or copied to every device with `mesh.replicate(t)`; operations then run where the shards are, and `gather()` brings the whole tensor back. `f32` and `f64` tensors both work.

```kotlin dovy preview
import cluster.{shard}

let mesh = a.mesh(nodes, perNode = 2)                 // two devices on each node
let x = mesh.replicate(input)?                        // the same input on every device
let w1 = layer1.shard(mesh, axis = 1)?                // split by columns
let w2 = layer2.shard(mesh, axis = 0)?                // split by rows
// A tensor-parallel layer: each device works on its slice, and the
// only communication is one allReduce at the end.
let product = x.matmulSharded(w1)?                    // split by columns, no communication
let hidden = product.relu()?
let partial = hidden.matmulLocal(w2)?                 // a partial sum on each device
let out = partial.allReduce()?
```

Layers that do not fit one device can run as a pipeline instead: `mesh.pipeline([w1, w2, w3])` keeps one layer on each of the first devices, and `forward(x, micro = 4)` cuts the batch into micro-batches that flow from device to device, so every device works at once on a different micro-batch. `train(x, target, micro = 4, rate = 0.01)` runs one training step the same way: each micro-batch's gradient flows back from the last device to the first while the next ones still go forward, and each device updates only its own layer. Training interleaves one forward and one backward pass, so a device keeps at most as many micro-batches as there are devices from it to the last one (`pipe.peaks()` shows it), however finely the batch is cut. `train(x, target, optimizer = Optimizer.adam())` (or `Optimizer.sgd(momentum = 0.9)`) keeps each layer's optimizer state on its own device. Half-precision tensors shard the same way: `t.shard(mesh)` on a `Tensor<f16>` or `Tensor<bf16>` keeps each shard in that type, and `gather16()` or `gatherBf16()` brings it back; `Tensor<Int>` shards stay exact, with `gatherInt()` and `sumInt()`. For a chain of products, `let plan = mesh.plan()` records the operations first (`plan.matmul(plan.input(x), plan.input(w))`, `plan.relu(...)`), then `plan.run(y)` picks how every intermediate result is sharded and how every product runs so the fewest elements cross machines; `plan.explain(y)` shows the choice and `plan.cost(y)` the elements it moves. The planned values take the usual operators, so `let y = (plan.input(x) @ plan.input(w1)).relu() @ plan.input(w2)` then `y.run()` reads like ordinary tensor code. No plan needs to be made at all: `x @ w` between two sharded tensors starts one, so `((x @ w1).relu() @ w2).run()` plans the whole expression wherever it is written, and results of two such expressions combine into one plan (`((x @ w1) + (x @ w2)).run()`). `x + y` between two sharded tensors still runs at once. Or let the compiler do it: mark a function `@AutoShard`, give it `ShardedTensor` parameters and a `Result<ShardedTensor, MeshError>` result, and write its body as plain tensor code, such as `= (x @ w1).relu() @ w2` (other parameters, such as a rate, can be used beside the tensors, and so can tensors made in the body, sharded or plain); the compiler turns the body into a plan and runs it with the best shardings. `pipe.checkpoint()` gathers the layers and that state, and `otherMesh.resume(checkpoint)` carries on training from it, on other machines if need be. With `mesh.layered(layers, replicas = 2)` the pipeline is copied twice over the devices: each copy trains on half the rows, and the copies of each layer add up their gradients directly between machines before they update. Stages can also be convolutions (`Layer.conv(weight, bias, stride = 1, padding = 1)`) or self-attention (`Layer.attention(query, key, value, output, heads = 2)`); each device keeps only the inputs of its micro-batches and recomputes the rest during the backward pass. `mesh.layered([Layer(w1, b1, Activation.Tanh), Layer(w2, b2, Activation.Identity)])` gives each layer a bias and an activation, and `train(x, classes, loss = Loss.CrossEntropy)` trains a classifier on the softmax of the last layer; `Loss.MeanAbsolute`, `Loss.Huber` and `Loss.BinaryCrossEntropy` are there too.

When two operands are split differently, the operation moves data between the nodes itself: `a.add(b)` reshards `b` to match `a`, `resharded(axis)` moves a tensor to another axis, and `matmulSharded` on two sharded tensors gathers the right side where it is needed. The collectives `allGather`, `reduceScatter`, `allReduce` and `broadcast` go node to node, and `@Differentiable` functions get gradients through all of them ([AI and numbers](13-ai-and-numbers.md)).

## Testing a cluster

`cluster.simulate(nodes = 5, faults = Faults(...))` runs a whole cluster inside one process over a simulated network. It loses (`drop`), delays (`delay`, `jitter`) and reorders messages, cuts the network (`isolate(i)`, `heal()`), crashes and restarts nodes (each with a disk of its own that keeps only what was synced), and skews their clocks (`drift`). `sim.run(i) { }` runs a block on node `i`, with its disk.

```kotlin dovy
import cluster
import cluster.{Cluster, ClusterConfig, Faults, MemberState, Node, RemoteErrorKind, Simulation}
import fs
import fs.{File}

// Waits up to twenty seconds for `ready`, polling.
fun waitFor(ready: () -> Bool): Bool {
    var tries = 0
    while tries < 400 {
        if ready() {
            return true
        }
        sleep(Duration(50000000))
        tries += 1
    }
    return false
}

fun lost(on: Cluster, node: Node): Bool = (on.stateOf(node) ?? MemberState.Alive) == MemberState.Lost

// Whether every running node sees `count` live members.
fun converged(sim: Simulation, count: Int): Bool = sim.running().all { it.nodes().count == count }

fun config(): ClusterConfig = ClusterConfig(
    probeInterval = Duration(50000000),
    probeTimeout = Duration(100000000),
    suspectTimeout = Duration(400000000),
    callTimeout = Duration(1000000000),
)

fun main() {
    let sim = cluster.simulate(nodes = 5, faults = Faults(drop = 0.02, delay = Duration(1000000), jitter = Duration(5000000), seed = 7), config = config()).ok() ?? fail("start")
    print(waitFor { converged(sim, 5) })
    let a = sim.at(0) ?? fail("a")
    let b = sim.at(1) ?? fail("b")
    b.handle("echo") { r -> Ok(r.payload) }
    // A call can be lost with its message: try a few times.
    var echoed = false
    for _ in 0..<5 {
        if (a.call(b.node, "echo", "hi".bytes()).ok()?.decodeUtf8() ?? "") == "hi" {
            echoed = true
            break
        }
    }
    print(echoed)

    // An entry point runs on its node, with its node's disk.
    b.handle("note") { r ->
        match fs.writeText("note.txt", r.payload.decodeUtf8() ?? "") {
            Ok(_) -> Ok(Bytes.empty())
            Err(e) -> Err(e.message)
        }
    }
    var noted = false
    for _ in 0..<5 {
        if a.call(b.node, "note", "on b".bytes()).ok() != null {
            noted = true
            break
        }
    }
    print("$noted ${sim.run(1) { fs.readText("note.txt").ok() }} ${sim.run(0) { fs.exists("note.txt") }}")

    // Node 4 is cut off: each side declares the other lost.
    let d = sim.at(4) ?? fail("d")
    sim.isolate(4)
    print(waitFor { lost(a, d.node) and lost(b, d.node) and lost(d, a.node) })
    print(waitFor { a.nodes().count == 4 and d.nodes().count == 1 })
    match a.call(d.node, "echo", Bytes.empty()) {
        Ok(_) -> print("reached?")
        Err(e) -> print("${e.kind == RemoteErrorKind.NodeLost} ${e.isTransient}")
    }
    sim.heal()
    sleep(Duration(300000000))
    print("${lost(a, d.node)} ${a.nodes().count}")
    sim.crash(4)

    // Node 3 crashes without a word; the others find out, and a restart
    // is a new node.
    let c = sim.at(3) ?? fail("c")
    sim.run(3) {
        use f = File.update("state").ok() ?? fail("state")
        f.writeAt(0, "durable").ok() ?? fail("write state")
        f.sync().ok() ?? fail("sync state")
        fs.syncDir("").ok() ?? fail("sync dir")
        f.writeAt(0, "LOST").ok() ?? fail("overwrite state")
        fs.writeText("scratch", "lost too").ok() ?? fail("scratch")
    }
    sim.crash(3)
    print(sim.at(3) == null)
    print(waitFor { lost(a, c.node) and lost(b, c.node) })
    let again = sim.restart(3).ok() ?? fail("restart")
    print(again.node.id != c.node.id)
    print(sim.run(3) { "${fs.readText("state").ok()} ${fs.exists("scratch")}" })
    print(waitFor { converged(sim, 4) })
    print(lost(a, c.node))
    sim.close()
}
```

```text
true
true
true on b false
true
true
true true
true 4
true
true
true
durable false
true
true
```

Inside `deterministic(seed) { }`, the whole simulated cluster runs on one carrier with a virtual clock: seconds of cluster time pass in milliseconds, and the same seed replays the same run to the nanosecond. A failure found once with a seed can be replayed and debugged; `dovy test --race` runs each test under many seeds.

```kotlin dovy
import cluster
import cluster.{Cluster, ClusterConfig, Faults, MemberState, Node}

fun waitFor(ready: () -> Bool): Bool {
    var tries = 0
    while tries < 400 {
        if ready() {
            return true
        }
        sleep(Duration(50000000))
        tries += 1
    }
    return false
}

fun lost(on: Cluster, node: Node): Bool = (on.stateOf(node) ?? MemberState.Lost) == MemberState.Lost

fun config(): ClusterConfig = ClusterConfig(
    probeInterval = Duration(50000000),
    probeTimeout = Duration(100000000),
    suspectTimeout = Duration(400000000),
    callTimeout = Duration(1000000000),
)

fun scenario(seed: Int): String {
    return deterministic<String>(seed = seed) {
        let start = __monotonicNanos()
        var log = List<String>()
        let sim = cluster.simulate(nodes = 5, faults = Faults(drop = 0.05, delay = Duration(1000000), jitter = Duration(5000000), seed = seed), config = config()).ok() ?? fail("start")
        _ = waitFor { sim.running().all { it.nodes().count == 5 } }
        log.add("converged at ${(__monotonicNanos() - start) / 1000000}ms")
        let a = sim.at(0) ?? fail("a")
        let d = sim.at(4) ?? fail("d")
        sim.isolate(4)
        _ = waitFor { lost(a, d.node) }
        log.add("lost at ${(__monotonicNanos() - start) / 1000000}ms")
        sim.close()
        log.join(", ")
    }
}

fun main() {
    let one = scenario(3)
    let two = scenario(3)
    // The same seed replays the same run, to the millisecond.
    print("converged and lost: ${one.contains("converged at") and one.contains("lost at")}")
    print("replayed: ${two == one}")
    print("another seed, another run: ${scenario(4) != one}")
}
```

```text
converged and lost: true
replayed: true
another seed, another run: true
```

## Rolling upgrades

During an upgrade, old and new builds run side by side, so they must agree on what they send each other. `dovy build --cluster-manifest` writes the remote methods, tasks and entry points of a build, with the shapes of the values they carry. `dovy cluster check old new` compares the manifests of two builds and reports what they would not agree on, before the upgrade starts.

Fields marked `@Id(n)` keep their identity across renames, and a field added with a default value is compatible in both directions. Removing or retyping a field is reported.

## Pitfalls

- **Treating a remote call like a local one.** It can take a network round trip, time out after having run, or reach a lost node. Handle the `Result`, and make retried operations idempotent (a request id the receiver remembers, or a `compareAndSet`).
- **Chatty calls.** Ten remote calls in a loop are ten round trips. Send one task that does the ten steps where the data is (`on.run(owner) { }`), or one call with a list.
- **Moving data to code.** Prefer moving the code to the data: `cluster.owner(key)` and sharded objects put the work where the state is.
- **Assuming membership is instant.** A lost node is noticed after `suspectTimeout`, and for that time calls to it time out. Size the timeouts for your network, and test with `Faults`.
- **Split brain.** During a network cut, both sides may think the other is lost. Use replicated state, leases and fencing tokens for anything that must have a single owner, never "the node with the smallest id".
- **Clocks.** Nodes' clocks drift. Order events with a replicated log or version numbers, not with timestamps from different machines.
- **Testing only the happy path.** Run the cluster tests under `Faults` and several seeds; that is what the simulator is for.

## Akka, Erlang and Kubernetes in Dovy

| Elsewhere | Dovy |
|---|---|
| Erlang process, Akka actor | A fiber with a mailbox channel ([actors](09-concurrency.md#actors-a-fiber-that-owns-its-state)); across nodes, a remote or sharded object |
| Akka Cluster membership, Erlang `net_kernel` | `cluster.join`, gossip with failure detection |
| Akka Cluster Sharding | `cluster.sharded`, `consensus.sharded` |
| `rpc:call`, gRPC between services | `on.run(node) { }`, `Remote<T>`, typed `Endpoint` |
| etcd, ZooKeeper, a Raft library | `consensus.replicated`, leases, fencing tokens |
| Spark | `on.distributed(items)` |
| Jepsen-style fault testing | `cluster.simulate` with `Faults` under `deterministic` |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
