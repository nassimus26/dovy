# Distributed systems

A Dovy program can run as a cluster: the same executable on several machines, which find each other and share work through the same ideas as fibers on one machine. Remote calls return `Result`s, so a lost node is an error the code handles, and every distributed feature can be tested inside one process with a deterministic simulator.

## Joining a cluster

`cluster.join(ClusterConfig(...))` starts a node and joins the others through seed addresses. Membership is kept by gossip with failure detection: a node that stops answering is declared lost on every side, and comes back as a new node.

## Remote tasks

`on.run(node) { }` runs a block on another node and gives its value back as a `Result`. What the block captures is copied there, and the block reads that node's own state, such as its disk. A failure in the block comes back as `Failed`, a lost node as `NodeLost`, and the task stops when its caller stops waiting.

```kotlin dovy preview
value Shard(pub name: String, pub values: List<Int>)

fun analyse(shard: Shard): Int = shard.values.fold(0) { sum, v -> sum + v * v }

let shard = Shard("s1", [1, 2, 3])
print(a.run(b.node) { analyse(shard) })                    // Ok(14)
let factor = 10
print(a.run(c.node) { shard.values.map { it * factor } })  // Ok([10, 20, 30])
```

Placements choose where work runs: `cluster.any` goes round the live members, `cluster.least(load)` picks the least loaded, `cluster.owner(key)` the node that owns a key (the same answer from every node), and `cluster.on(node)` one node while it is live.

## Remote and sharded objects

A `shared class` published on one node is found from the others by name, and its methods are called through a `Remote<T>` as if it were local, each call returning a `Result`.

```kotlin dovy preview
let book = OrderBook()
cluster.publish(b, "orders", book)

let fromA: Remote<OrderBook> = cluster.lookup<OrderBook>(a, "orders").ok() ?? fail("lookup")
print(fromA.place(Order("apple", 3)))      // Ok(1)
```

Sharded objects go further: one object per key, created on first use on the node that owns the key by rendezvous hashing, and moved when the membership changes.

## Channels across machines

A channel owned by one node can have ends on the others. A producer on another node waits while the owner's buffer is full, items from one producer arrive in order, and `select` waits on remote ends as on local ones.

## Replicated state

For state that must survive the loss of a node, a replicated object applies commands in the same order on every replica through Raft consensus: a read from any node sees every command applied before it, logs are compacted, and when the leader's node leaves, the others elect a new one and keep the state. Leases and fencing tokens keep a lost leader from writing after it was replaced.

## Testing a cluster

`cluster.simulate(nodes = 5)` runs a whole cluster inside one process over a simulated network. It loses, delays and reorders messages, cuts the network in two, crashes nodes (each with a disk of its own that keeps only what was synced) and skews their clocks. A run is decided by its seed, so a failure found once can be replayed.

## Rolling upgrades

`dovy build --cluster-manifest` writes the remote methods and tasks of a build, with the shapes of the values they send. `dovy cluster check old new` compares two builds and reports what they would not agree on, before a rolling upgrade puts them side by side.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
