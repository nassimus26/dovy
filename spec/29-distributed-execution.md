# 29. Distributed execution

[Back to the index](../SPEC.md)

Running one program across many machines, with the fibers, channels, structured concurrency and supervision of [chapter 11](11-concurrency.md) working the same way across them, is **Locked**. The design below is **Locked** as well. It is scheduled for Phases 5 and 9 of the [roadmap](roadmap.md); the compile-time rules of 29.3 constrain every feature from now on, as WebAssembly does.

## 29.1 Principles

Fibers already spread a program over every core of one machine. A cluster spreads it over many machines, and Dovy treats that as the next step of the same model, not as a separate framework:

- **One program, many nodes.** A *node* is one running process of the program. Every node runs a native binary built from the same source; nodes may be on different operating systems and architectures. No code is shipped at run time and nothing is interpreted: a node asks another to run code that is already compiled into both ([29.8](#298-code-identity-and-rolling-upgrades)).
- **Location-transparent communication, visible failure.** Sending on a channel, calling a method of a remote object and starting a task are written the same way whether the other end is local or remote. What changes is what can go wrong: a machine can disappear, so every operation that crosses a machine has a failure that the types show ([29.6](#296-failure)).
- **Only data crosses machines.** A value sent to another node is copied in a canonical wire format. Objects with identity, locks and references to local memory never cross; the compiler checks it ([29.3](#293-what-may-cross-machines)).
- **Locks stay local.** An object lock is held only on the node of its object, and the parking proof of 11.6 forbids holding one across a remote call, except in a method marked `@ParksLocked`. Outside such methods no deadlock through object locks ever spans machines ([29.5](#295-remote-objects)); inside them, the runtime's wait graph, which spans the cluster, reports one.
- **Structured across machines.** A remote task belongs to the scope that started it, exactly as a local one does. When the scope ends, or its node dies, the remote work is cancelled: a cluster never keeps orphaned work running ([29.4](#294-remote-tasks)).
- **Nothing to install.** The cluster runtime is part of the runtime library of [23.1](23-targets-and-execution.md#231-execution-model-no-virtual-machine). There is no broker, coordinator service or agent to run beside the program, and a program that never joins a cluster pays nothing for the feature.

```kotlin dovy
import cluster

fun main() {
    use node = cluster.join()?                         // reads [cluster] from dovy.toml
    let workers = cluster.nodes(label = "worker")

    let reports = workers.parMap { w ->
        w.run { analyse(loadShard(w.index)) }          // runs on w; Result<Report, RemoteError>
    }
    print(merge(reports.filterOk()))
}
```

## 29.2 Nodes and the cluster

A program becomes a node by calling `cluster.join()`, which returns a `Node` handle for itself and closes its membership when the handle is closed. The configuration comes from the `[cluster]` table of `dovy.toml` ([chapter 12](12-modules-and-packages.md)) and may be overridden by the environment, like any configuration ([24.3](24-conveniences.md#243-configuration)):

```toml
[cluster]
name = "billing"
discovery = "dns:billing-nodes.internal"     # or "static", "kubernetes", "mdns" for development
transport = "quic"                           # "tcp", "quic"; "shm" is chosen automatically between nodes on one host
labels = ["worker", "gpu"]
identity = "certs/node.pem"                  # mutual TLS is required outside `dovy run --dev`
```

| Operation | Gives |
|---|---|
| `cluster.join()` | `Result<Node, ClusterError>`; the node is a member until the handle is closed |
| `cluster.self` | This node |
| `cluster.nodes(label = ...)` | The live members, optionally filtered by label |
| `cluster.members` | A `Signal<Set<Node>>` ([28.8](28-collections-and-streams.md#288-push-based-streams-events-state-and-subscriptions)) that changes when a node joins, leaves or is declared lost |
| `cluster.any`, `cluster.least(load)`, `cluster.owner(key)` | Placement choices: any live node, the least loaded, or the node that owns a key by consistent hashing |

**Membership** uses a gossip protocol with indirect probing (SWIM): each node probes a few others, a node that misses its probes is first suspected and then declared lost, and the declaration reaches every member in a time logarithmic in the size of the cluster. A node declared lost is never readmitted under the same identity; if it was only partitioned away, it rejoins as a new node, so no member ever sees the same node die and come back.

**Transport.** Nodes on one host talk through shared memory, other nodes through QUIC or TCP with TLS 1.3 and mutual authentication by certificate. Messages to one node share one connection, with separate streams so that a large transfer does not delay small messages.

**Status (2026-12-10).** The first part of the cluster runtime is in `std/cluster`: `cluster.join(ClusterConfig)` gives a `Cluster` handle (the node is `handle.node`, and closing the handle leaves the cluster), with `nodes(label)`, `stateOf(node)`, SWIM membership (probe, indirect probe through two members, suspect, lost after `suspectTimeout`, refutation by a new incarnation, an announced leave), and named entry points: `handle(name) { request -> ... }` and `call(node, name, payload, limit)`, which gives `Result<Bytes, RemoteError>` with `NodeLost`, `Unreachable`, `TimedOut`, `Gone` (no such entry point) or `Failed` (the entry point failed or returned an error). Typed entry points are `Endpoint<A, R>(name)` values, served with `cluster.serve(node, endpoint) { a -> r }` and called with `cluster.request(node, other, endpoint, arg)`, their values in the binary format of 29.3 (a reply that does not decode gives `Incompatible`). Calls to one node share one TCP connection of length-prefixed frames, matched by call id. TLS, QUIC, shared memory, `dovy.toml` configuration, the generated wire format of typed values, remote tasks, `Remote<T>`, cross-machine channels and simulated clusters come next.

**Security.** A node accepts connections only from nodes whose certificate the cluster trusts. A peer can ask a node to run only the entry points compiled into its binary ([29.8](#298-code-identity-and-rolling-upgrades)), with arguments that are checked data, never code. A compromised node can therefore misuse the program's own operations but cannot run code of its choosing elsewhere. `cluster.restrict` limits which labels may call which entry points.

## 29.3 What may cross machines

A type is **transferable** if a value of it can be copied to another machine and mean the same thing there. Like shareable ([11.5](11-concurrency.md#115-what-may-cross-fibers)), the property is derived by the compiler and never declared, and generic code states it as a bound: `fun publish<T: Transfer>(item: T)`. Every transferable type is shareable.

| Type | Transferable? |
|---|---|
| Primitives, `String`, `Bytes`, `Decimal`, `Duration`, `Instant`, dates and times, `Uuid` | Yes |
| Values, enums, tuples, `Array<T, N>` and collections of transferable types | Yes. They are copied |
| `Remote<T>`, `Node`, a `Channel<T>` of a transferable `T` | Yes. They are addresses, not the things they name ([29.5](#295-remote-objects), [29.7](#297-channels-across-machines)) |
| Tensors of transferable elements | Yes; [29.10](#tensors-and-training-on-many-machines) |
| A lambda | Only if everything it captures is transferable. Its code is not sent: an identifier of code compiled into every node is ([29.8](#298-code-identity-and-rolling-upgrades)) |
| An instance of a plain `class` | No. It belongs to one fiber |
| An instance of a `shared class` | Not by value. It is reached through `Remote<T>` |
| `Lock`, `Mutex`, `RwLock`, `Atomic`, `Condition`, the concurrent collections, `Task`, `TaskScope` | No. They synchronize memory of one machine |
| `weak` references, `Ptr`, foreign handles, files, sockets, anything that holds one | No. They name local resources |

What the compiler checks:

- A block run on another node (`run`, `spawn(on = ...)`, `parMap(on = ...)`, distributed pipelines) may capture only transferable values.
- The parameters and results of a method called through `Remote<T>` must be transferable.
- What is sent on a channel that may cross machines must be transferable. A `Channel<T>` with a shareable but not transferable `T` stays usable locally, and the compiler rejects only the point where it would leave the node.

The error names the field that stops a type from crossing:

```text
error: `Order` cannot cross machines: field `customer` is a `Customer`, a class
  --> billing.dovy:12:24
   |  w.run { price(order) }
   |                ^^^^^ captured here
help: send a value instead (`CustomerInfo`), or publish the object and send a `Remote<Customer>`
```

**Status (2026-12-10).** The format is the `encoding.binary` package (`import encoding.binary`): `binary.encode(x): Bytes` and `binary.decode<T>(bytes): Result<T, BinaryError>`, expanded per type at compile time by reflection. Integers are zigzag variable-length numbers, floats their IEEE bits in little-endian order, strings and `Bytes` a length and the bytes, a nullable a presence byte, collections a count and their items in order, an enum the index of its variant followed by that variant's fields, a value its fields in declaration order; the encoding is canonical, and damaged input is a `BinaryError`, never a crash. A class, or a value with a class field, is rejected where it would be encoded, naming the field. Values that cross machines between builds use the wire form of the same package, `binary.encodeWire` and `binary.decodeWire`, which every remote call, remote task, channel and typed endpoint uses: it is the format above except that the fields of a value and of an enum variant are tagged with an id and their length, and a variant is named by an id. A field's id is its `@Id(n)` (`encoding.binary.Id`), else one derived from its name, so a reader skips fields it does not know, gives a missing field its declared default, and refuses as `Incompatible` a value missing a field without one, or a variant it does not know, never giving a wrong value (`run/binary_wire.dovy`). A value that declares a field of type `binary.UnknownFields` keeps there the fields its build does not know, and the wire format sends them again after its own, so a node of an older build passes on what a newer one sent (`run/binary_unknown_fields.dovy`); the manifest leaves that field out. `binary.encode` stays the compact positional form, for data stored and read back by one build. Not yet: `@Id` on variants, unknown fields of enum variants, tuples and arrays checked separately, the `Transfer` bound, the checks on captures, schema fingerprints, streaming of large collections and the fixed-layout fast path.

**The wire format** is generated per type at compile time, like the encoders of [24.2](24-conveniences.md#242-serialization), and streams: a large collection is sent and received element by element. A `value` whose fields are all fixed-size numbers is sent as its bytes in a canonical little-endian layout, and `Bytes` and numeric buffers are sent without a copy on either side where the transport allows it. Each type has a schema fingerprint, used by the compatibility check of 29.8. `@Derive(Binary)` uses the same format, so a value can be stored and later sent unchanged.

## 29.4 Remote tasks

Work runs on another node in two ways, the distributed forms of a call and of `spawn`:

```kotlin dovy
let report = node.run { analyse(shard) }               // Result<Report, RemoteError>: parks until done
let price = async { pricing.run { quote(cart) } }      // a local task waiting on a remote one

scope.spawn(on = cluster.least(Load.Cpu)) {
    while true { index(feed.receive() ?? break) }
}
```

- `node.run { }` runs the block on `node` and returns its value as `Result<T, RemoteError>`. The calling fiber parks while it waits, so concurrency comes from the usual tools: `async`, `parMap`, `race`.
- `scope.spawn(on = placement) { }` starts long-lived work on another node, owned by a local `TaskScope`, exactly as in [11.3](11-concurrency.md#113-structured-concurrency).
- **Structure holds across machines.** A remote task belongs to the scope that started it. When the scope ends, fails or is cancelled, its remote tasks are cancelled and awaited like local ones, and the scope does not finish until each of them is *settled*, in the sense of the table below.
- **Leases.** A remote task holds a lease from its parent's node, renewed by the membership protocol. If the parent's node is lost, the lease runs out and the task is cancelled on its own node. No work outlives the lease that owns it.

**The life of a remote cancellation.** Across a partition the parent cannot see the child stop, so "cancelled and awaited" is a protocol with named states, not a promise:

| State | Meaning | Settled? |
|---|---|---|
| requested | The parent sent the cancellation; no answer yet | No |
| acknowledged | The child's node confirmed that the task stopped, with its outcome | Yes, with that outcome |
| lease expired | No answer, but the lease the task ran under has run out on the parent's clock, plus the drift bound of 29.9. The child's node stops any task whose lease it cannot renew before that point, so the task is known to have stopped running | Yes, as `NodeLost`: whether its effects happened is unknown |
| completion unknown | The child's node was lost before acknowledging and the lease has not yet run out | No: the scope waits for the lease |

- A scope returns `NodeLost` for a task only in the *lease expired* state: it never reports a task as gone while that task could still be running. The wait is bounded by the lease time (`cluster.config.leaseTtl`, 10 s by default), and a scope that must answer sooner uses a deadline, which gives `TimedOut` and leaves the task in *completion unknown*, visible through `task.state`.
- **Effects outside the cluster are fenced.** A task that ran under a lease carries its lease's fencing token (`lease.token`, increasing for each grant). A write to an external system that may outlive the lease passes that token, and a system that accepts it rejects any write carrying an older token than one it has seen. `sql` transactions, the `events` queues and `cluster.lock` take the token directly; for other systems, the token is a value the program passes on. A task with no fencing whose effect must not happen after cancellation is the case the lease cannot cover, and the documentation of `spawn(on =)` says so.
- **Cancellation and deadlines travel.** Cancelling a remote task cancels it on its node with the semantics of [11.4](11-concurrency.md#114-cancellation-and-timeouts). A `Deadline` in the context goes with the task, and so does every context value whose type is transferable ([11.9](11-concurrency.md#119-context-values)): request identifiers and trace spans follow work from node to node without code.
- **Failures.** A bug in a remote task, `fail(...)`, comes back as `RemoteError.Failed`, carrying the message and the remote stack trace. The caller decides: `?` passes it on as an error, and `.orFail()` turns it back into a failure of the calling fiber.
- `parMap(on = placement)` and `race(on = ...)` are the distributed forms of the helpers of 11.2.

**Status (2026-12-11).** `on.run(node) { ... }` is in: `on` is the calling node's `Cluster` handle (there is no current node to read it from), and the block, written at the call, becomes an entry point of its own made by the compiler, the same on every node of one build. What the block captures is copied to `node` in the binary format of 29.3, and its value comes back as `Result<T, RemoteError>`; capturing `self`, an object or a `var`, or returning a type that cannot cross machines, is a compile error at the call. The task runs on a fiber of `node`, with that node's disk in a simulation; a failure in it is `Failed` with its message, and a lost node `NodeLost`. The task runs under the lease of the node that sent it: once membership declares that node lost, the task is cancelled where it runs. A caller that stops waiting, cancelled or past `ClusterConfig.taskTimeout` (an hour by default), sends the task's token to its node, which cancels it there (`run/cluster_remote_tasks.dovy`). `on.spawn(node) { ... }` starts long-lived remote work owned by `TaskScope.current`: closing the scope cancels it where it runs, and its failure counts as a failure of a task of the scope; `on.leastLoaded(label)` picks the live node running the fewest remote tasks; a task sent to the calling node itself runs on a fiber of that node, never on the caller's (`run/cluster_remote_spawn.dovy`). A remote task's lease is renewed by its caller's node every quarter of `ClusterConfig.leaseTtl` (10 s by default) while the caller waits, and the task's node stops it once half the lease passes without a renewal; a caller that stops waiting, cancelled, failed or timed out, waits until the task is settled: *acknowledged* once its node says it stopped, or *lease expired* once the lease ran out unrenewed on the caller's clock, by which time the node has stopped it, so closing a scope never leaves its remote tasks running (`run/cluster_remote_settle.dovy`). Placements are values implementing the `Placement` trait: `cluster.any(label)` goes round the live members, `cluster.least(load, label)` picks the node reporting the lowest `Load.Tasks`, `Load.Memory` or `Load.Cpu`, the processor time its process used lately in thousandths of a core (`on.loadOf(node)` gives a node's `LoadReport`, sent in the wire format), `cluster.owner(key)` the node rendezvous hashing gives the key, the same from every node, and `cluster.on(node)` one node while it is live; `on.pick(placement)` gives the node, and `cluster.here()` is the node a remote task, remote method or entry point runs on (`run/cluster_placement.dovy`). A failure in a remote task or a remote method comes back as `Failed` with its message in `detail` and the stack trace where it happened on the remote node in `RemoteError.trace`, and a spawned remote task that fails counts as a failure of its scope with both (`run/cluster_remote_traces.dovy`). `on.parMap(items, placement) { item -> ... }` runs the block for each item as a remote task on the node the placement picks for it, all at once, and gives the values in the items' order, or the first error in that order once every task ended; `on.race(nodes) { ... }` runs the block on each node and gives the first value back, cancelling the other tasks where they run and settling them before it returns, with an error only when every node gives one (`run/cluster_par_map_race.dovy`). `on.spawn(node) { ... }` gives a `RemoteTask` whose `state` is *running*, *done*, *failed*, *requested* once its scope asked it to stop, then *acknowledged* or *lease expired* once settled, or *completion unknown* while its node is lost before the lease ran out (`run/cluster_task_state.dovy`). A remote task takes its context with it: the deadline of the innermost `timeout` around the call (`Deadline.current()`), which stops the task on its node once it passes, and the value of each context key the program declares as `lazy let key = ContextKey<T>()` with a `T` that can cross machines (named by its package and name, as `cluster.travelling<T>(name)` names one explicitly), as well as the `log` package's fields and the `trace` package's current span; a value that came with a task goes on with the tasks it sends, and a `with` on the remote node hides it (`run/cluster_context_travel.dovy`). Fencing tokens are `cluster.Fence(name, token)` values: `lease.fence()` (and `lock.fence()`) gives the fence of a lease this node holds, `cluster.fenced(f) { ... }` or `lease.fenced { ... }` runs a block under it, so the remote tasks it starts carry it and `cluster.fence()` reads it on their node, and a `cluster.FenceGate` guarding a store admits each write under the newest token of a lease and refuses one under an older token (`run/cluster_fencing.dovy`). `scope.spawn(on = placement) { ... }` sends the block as a remote task, owned by `scope`, to the node the placement picks, from the node the caller runs on: `cluster.here()`, which `node.within { }` and a simulation's `sim.run(i)` set, else the node the process joined as; with no node that fits, the task fails as a task of the scope (`run/cluster_spawn_placed.dovy`). Not yet: `sql` transactions and `events` queues that check the fence themselves.

## 29.5 Remote objects

A `shared class` instance can be published, which makes it callable from every node. This is how mutable state is shared between machines: each object lives on one node, its *home*, and other nodes send it calls. It is the actor model, written as an ordinary class.

```kotlin dovy
shared class Inventory {
    var stock: Map<Sku, Int> = [:]

    pub fun reserve(sku: Sku, n: Int): Bool {
        let have = stock[sku] ?? 0
        if have < n then return false
        stock[sku] = have - n
        true
    }
}

let inventory = Inventory()
cluster.publish("inventory", inventory)                 // on the home node

let remote = cluster.lookup<Inventory>("inventory")?    // on any node: Remote<Inventory>
let ok = remote.reserve(sku, 2)?                        // Result<Bool, RemoteError>
```

- `Remote<T>` exposes every `pub` method and property of `T` whose parameters and result are transferable. Each returns `Result<R, RemoteError>`, or `Result<R, RemoteCallError<E>>` for a method that already returns `Result<R, E>`, which keeps the method's own error apart from what the network did (29.6).
- **A call runs as a local call on the home node**, on a fiber there, holding the object's lock there for the duration of the method, as in [11.6](11-concurrency.md#116-shared-class). Calls from one caller fiber to one object arrive in the order they were made.
- **Locks never span nodes.** A remote call parks, so a method that holds its object's lock cannot make one: the parking proof of 11.6 rejects it at compile time, with the remote call on the path it shows. The lock-order proof therefore never needs to reason about other machines. The one exception is a `@ParksLocked` method, which may call a remote object under its lock; a cycle through such calls is found at run time by the cluster's wait graph, which fails the fiber that would close it with a `deadlock` failure listing the nodes. `locked(a, b)` rejects a `Remote` argument.
- **Lifetime is local.** A published object lives as long as its home keeps it, through the scope that published it or a reference held there. A `Remote<T>` does not keep it alive: once the object is gone or unpublished, calls return `RemoteError.Gone`. There is no distributed reference counting and no distributed cycle collection to get wrong ([10.13](10-memory.md#1013-objects-and-other-machines)).
- **Placement.** `cluster.publish(name, obj)` keeps the object where it was made. `cluster.host(name, on = placement) { Inventory() }` builds it on the chosen node, and with a `Supervisor` rebuilds it elsewhere when that node is lost.
- **Sharded objects.** `cluster.sharded<K, T>(name) { key -> T(key) }` gives one object per key, placed by consistent hashing over the members, created on first use and moved when membership changes. `shards[key].method(...)` routes to the right node. This is the virtual-actor model of Orleans with Dovy's checked types.
- **Custom placement.** `cluster.sharded(name, placement = p)` takes any implementation of the `Placement` trait instead of consistent hashing: `cluster.RangePlacement` partitions an ordered key space into ranges that split when they grow, merge when they shrink and move by load.

**Status (2026-12-11).** Remote objects are in `std/cluster/remote.dovy`. Every non-generic `shared class` declared in a file that imports `cluster` gets a generated `__remoteCall` (it implements `cluster.Published`); `cluster.publish(node, name, obj)` serves it, `cluster.unpublish(node, name)` stops, and `cluster.lookup<T>(node, name)` finds it on this node or asks the live members, giving a `Remote<T>` (`lookupOn` asks one node). `remote.m(a, b)` is checked against `T.m` at compile time: the method must be public, without type parameters of its own, without `inout`, `lazy` or variadic parameters, and its parameters and result must cross machines (29.3); every argument is passed. The call becomes `Result<R, RemoteError>`, with `Gone` once the object is unpublished, `Incompatible` when an argument or result does not decode, and `Failed` with the failure's message when the method fails. Since there is no current node, `publish` and `lookup` take the node handle. Not yet: properties, `RemoteCallError<E>` for methods returning `Result`, call order per caller fiber beyond one connection, `@ParksLocked` and the cluster wait graph, `cluster.host`, and moving a single published object. Sharded objects are in (`std/cluster/shard.dovy`): `cluster.sharded<K, T>(node, name) { key -> T(key) }`, declared the same way on every node that uses them, gives a `Sharded<K, T>` whose `at(key)` is the `Remote<T>` of the key's object, made on first use, once, on the owner that rendezvous hashing over the live members picks; `owner(key)` tells which node that is (`run/cluster_sharded.dovy`). Without moves, a key whose owner changes gets a new object on its new owner. Sharded objects that move are `consensus.sharded<K, T>(node, name, restore) { key -> T(key) }` (`std/cluster/consensus/shards.dovy`), for a `T` that implements `Movable` (`snapshot(): Bytes`): which node owns a key, and at which epoch, is agreed in a table replicated by Raft (29.9), so every node reads the same owner, and `move(key, to)` carries the object: its old home holds new calls and lets the running ones finish, sends the snapshot to `to`, which rebuilds the object with `restore`, then the table commits the new owner at the next epoch only if the old home still owns the key at the epoch the move began from; held calls and old `Remote<T>`s then get `Gone`, and `at(key)` leads to the new home. A move that is not agreed resumes the object where it was. A key whose owner is lost gets a new owner in the table and a fresh object there (`run/cluster_shard_moves.dovy`).

**Moving a shard.** A move is a protocol, and the guarantee "never lost or applied twice by the move itself" holds only because of these rules:

- **The placement is agreed.** Which node owns which key is held in a `Replicated` placement table (29.9), not computed by each node from its own view of membership. Every owner has an *ownership epoch*, which increases with each move of that key range. A node serves a call only for a range it owns at the epoch the call names; a call for an older epoch is refused with a redirect, and the caller's routing cache retries once at the new home.
- **The state travels as a snapshot.** A sharded type must be transferable or implement `Movable` (`snapshot(): Seq<Bytes, IoError>` and `restore`); a type that is neither cannot be sharded with moves, and the compiler says so at `cluster.sharded`.
- **The steps.** (1) The old home stops starting new calls for the range and lets the running ones finish; (2) it streams the snapshot to the new home; (3) the placement table commits the new owner at epoch + 1; (4) held calls are forwarded. Until step 3 commits, the old home is the owner and may resume; after it, the old home refuses every call for the range, fenced by the epoch.
- **Failures during a move.** If the old home is lost before step 3, the move is abandoned and the range is rebuilt by its `Supervisor` from its last durable state, if it has one, or lost with `Gone` if it has none, exactly as without a move. If the new home is lost after step 3, the range is lost from the new home, the same case. Calls that were in flight to the old home when it was lost return `NodeLost`, as any call does: the move adds no new outcome.

## 29.6 Failure

Across machines, failure is normal and must be visible in the types. Everything in this chapter that crosses a machine returns a `Result` whose error is `RemoteError`, or `RemoteCallError<E>` when the remote method has an error `E` of its own:

```kotlin dovy
enum RemoteError : Error {
    NodeLost(node: Node)                       // the node was declared lost during the call
    Unreachable(node: Node)                    // no connection could be made
    TimedOut                                   // the deadline passed
    Gone                                       // the remote object no longer exists
    Incompatible(entry: String)                // the nodes' builds disagree on this entry point (29.8)
    Rejected(reason: String)                   // refused by `cluster.restrict` or by backpressure
    Cancelled(reason: CancelReason)            // the remote side cancelled the work: lease expired, shutdown
    Failed(message: String, trace: RemoteTrace) // a bug on the remote side: `fail`, `require`, a panic

    get isTransient: Bool = match self {
        NodeLost(_) | Unreachable(_) | TimedOut -> true
        else                                    -> false
    }
}

enum RemoteCallError<E> : Error {
    App(error: E)                              // the method ran and returned its own error
    Remote(error: RemoteError)                 // the call did not complete as a call: transport, bug or cancellation
}
```

- **Four kinds, never mixed.** An application error is `App(e)`, and only the method itself can produce it. Transport failures are `NodeLost`, `Unreachable`, `TimedOut`, `Rejected`, `Gone` and `Incompatible`; a remote bug is `Failed`; cancellation from the other side is `Cancelled`. Cancelling the *calling* fiber is not an error at all: it is the local cancellation of [11.4](11-concurrency.md#114-cancellation-and-timeouts), and the remote call is cancelled with it.
- **`?` and conversions.** `RemoteCallError<E>` implements `From<RemoteError>`, and `E2` gets an automatic conversion from `RemoteCallError<E>` when it implements both `From<E>` and `From<RemoteError>`, by the rule of [9.4](09-errors.md#94-postfix-). `call.app()` gives `Result<Result<R, E>, RemoteError>` for code that handles the network first and the method's error second.

- **What a lost reply means.** If a node is lost during a call, the call returns `NodeLost`, and the caller cannot know whether the work was done. Remote calls are at most once: the runtime never retries one on its own.
- **Retrying.** A method or a block that is safe to repeat says so with `@Idempotent`, and then the runtime retries it on a transient error, on another node if the placement allows it. `@Retry`, `@Timeout` and `@CircuitBreaker` of [24.7](24-conveniences.md#247-caching-scheduling-and-resilience) apply to remote calls unchanged, since they act on `isTransient`.
- **Exactly once** is not promised by the transport, which no system can do across failures. Effects that must happen once use an idempotency key, as `charge` does in 24.7, or the replicated state of 29.9.
- **Supervision.** A `Supervisor` ([11.12](11-concurrency.md#1112-supervision)) takes a placement: `Supervisor(on = cluster.nodes(label = "worker"), restart = Backoff(1s, max = 1min))`. When a supervised remote task fails or its node is lost, it is restarted according to its policy on a live node. Supervisors nest across machines as they do on one.
- **Rebalancing.** A service that keeps data on the nodes reacts to the members it places data on: `cluster.rebalancing(on, label, grace) { change, coordinating -> ... }` gives `MemberChange.Joined(node)` for each node with the label that comes alive, and `MemberChange.Lost(node)` for each one gone for `grace` without coming back, so a restart or a short cut moves nothing. `coordinating` is true on the live member with the smallest id, where work that must run once (moving data) runs; work every node needs (learning an address) runs on each. Until SWIM settles two nodes may both coordinate, so that work is safe to repeat. Dovy-DB moves its ranges with it, and the cache and the broker their shards and partitions.
- **Partitions.** A partitioned node sees the others as lost and is seen as lost by them; each side keeps running what it owns. Anything that must not run twice during a partition uses a lease or a leader from 29.9.

## 29.7 Channels across machines

A `Channel<T>` of a transferable `T` can be sent to another node, or looked up by name, and then has ends on two machines. It keeps its whole interface ([11.7](11-concurrency.md#117-channels)), so a producer or a consumer does not change when it moves:

```kotlin dovy
let orders = cluster.channel<Order>("orders", capacity = 1000)?    // one named channel, any node

scope.spawn(on = cluster.nodes(label = "worker")) {
    for order in orders { fulfil(order) }                          // consumers on every worker
}

for order in incoming { orders.send(order) }
```

- **Backpressure crosses the network.** Flow control is by credit: a sender gets credit for the free space in the receiving buffer, and `send` parks while it has none, exactly as on a full local channel. A slow consumer slows its producers on other machines, never a queue that grows without bound.
- **Order.** Items from one sending fiber are received in the order sent. Items from several senders interleave.
- **Loss is visible at the receive.** A channel with a remote end has a second receive form, `receiveResult(): Result<T?, RemoteError>`, and its `for` loop is `for order in orders? { }`, which ends normally on a normal close and passes `NodeLost` on as an error, as `?` does on a stream (28.6). Plain `receive()` and plain `for` stay available, and then the compiler requires the end of the loop or a null from `receive` to be followed by a check of `channel.closedBy` (`Normal`, `NodeLost(node)` or `Failed(error)`) in the same function, or reports `unchecked-remote-close`, so that a lost producer is never read as the end of the data. A `send` on a channel closed by loss returns `Err(NodeLost)` from `sendResult`, and fails as it does locally from `send`; `trySend` returns false.
- **Ownership of the ends.** A channel created with `cluster.channel` is owned by the node that created it, which holds its buffer; the other nodes hold ends. When the owner is lost, the channel closes for everyone. When a node holding only ends is lost, the channel stays open for the others, and only the producers and consumers on that node are gone; `channel.ends` lists the live ones. A channel closes normally when its owner closes it, or when every sending end has closed if it was created with `closeWhen = AllSendersDone`.
- **Several producers.** Each sending end has its own order and its own credit, so one slow or lost producer does not block the others; items from different producers interleave in arrival order.
- **Delivery and acknowledgement.** An item received was sent once. An item in flight when a node is lost may be lost with it. `cluster.channel(name, delivery = Acknowledged)` keeps each item at the owner until the consumer's `ack(item)`, which redelivers it to another consumer if the first one's node is lost before acknowledging: at least once, so the consumer must be idempotent or deduplicate by an item key. Work that must survive the loss of the owner itself uses the durable queues of the `events` module.
- `select` works over channels with remote ends, local ends and timers in one statement.

**Status (2026-12-11).** In `std/cluster/channel.dovy`: `cluster.channel<T>(on, name, capacity)` makes a channel whose buffer is on `on`, and `cluster.openChannel<T>(on, name)` gives an end of it on any node; both are a `ClusterChannel<T>` with `send`, `sendResult`, `trySend`, `receive`, `receiveResult`, `for` loops, `close` and `closedBy` (`Open`, `Normal`, `NodeLost`). A sending end asks the owner for credit, a batch of reserved slots, before it sends, and parks while none is free; a receiving end on another node polls the owner, which holds each poll briefly. A lost owner closes the channel for every end as `NodeLost` (`run/cluster_channels.dovy`). Not yet: one `Channel<T>` type for local and remote ends, sending a channel inside a message, the `unchecked-remote-close` check, `closeWhen`, `ends`, credit given back when a sending node is lost, and `Acknowledged` delivery. `select` takes ends of channels across machines with local channels and `after`: an end selected on fetches its next item ahead into a local buffer of one, through which all its receives then go, so items keep their order.

## 29.8 Code identity and rolling upgrades

Dovy ships no bytecode and has no interpreter ([23.1](23-targets-and-execution.md#231-execution-model-no-virtual-machine)), so a node can only run code it already has. What travels is an identifier:

Three things are kept apart: what an entry point *is* (its identity), which *version* of its shape a build has (its schema), and whether two versions *can talk* (compatibility).

- **Identity.** Every block that may run on another node, every method reachable through `Remote<T>` and every transferable type gets a stable identifier. For a named function, method or type, it is its package and its path. A lambda that may run remotely has no name of its own, so its identity would change whenever the code around it moves; such a lambda must be given one, with `@Remote("indexer.v1")` or by being a named function, before it can be used with `node.run`, `spawn(on =)` or a distributed pipeline. A lambda without one is accepted only in programs that never mix builds (`[cluster] mixedBuilds = false`, the default for `dovy run` and tests), where its identity is its position and the build's own hash.
- **Schema.** Each field of a transferable type and each enum variant has a stable *field id*. By default it is derived from its name; `@Id(4)` fixes it, so that a field can be renamed without changing its id. The *fingerprint* of an entry point is a hash of its parameter and result schemas. Ids are never reused: `dovy cluster check` keeps the retired ids of each type in `cluster-schema.lock`, which is committed with the code.
- **Compatibility is directional.** On the wire, a value carries field ids. A receiver fills a field missing from the message with its declared default, and a field without a default makes the change incompatible. A receiver skips a field id it does not know, and keeps it in the value's `unknownFields` when the value is sent on unchanged, so a middle node on an older build does not lose data. A new enum variant is compatible only in the direction where the receiver knows it: the check reports, for each type and each direction, old to new and new to old, whether the two builds can exchange it. A receiver that gets an unknown variant anyway returns `Incompatible` for that call, never a wrong value.
- **The cluster manifest.** The compiler writes identities, schemas and fingerprints into the binary. When two nodes connect, they exchange manifests, and each call is checked against the receiver's schema for that entry point in that direction. Two builds of the same source always agree, on every target and architecture.
- **Rolling upgrades are checked before deployment.** `dovy cluster check old new` compares the manifests of two builds and reports every entry point and type the two would not agree on, with the reason and the direction. What it checks is the shapes: field ids, defaults, variants and signatures. It does not check that a method still means what it meant, which no compiler can know: a change of meaning behind an unchanged signature needs a new entry point, such as `reserveV2`. The report says which changes need a two-step rollout, and in which order.
- **Different programs.** Two programs may form one cluster if they share a package that defines their remote interface. Only the entry points of that package are callable between them.

**Status (2026-12-11).** The manifest is text, one line per remote method (`method OrderBook.place(order: Order) -> Int`), remote task and type that crosses machines (`type Order = value(item: String, quantity: Int)`). `dovy cluster manifest [path]` prints it, `dovy build --cluster-manifest` writes it beside the output, and `dovy cluster check old new` compares two builds, each a project, a file or a saved manifest: a method gone or new, a changed signature, and a type whose values one build can no longer read from the other, in each direction: values are matched field by field under their ids (written `name#id` for an `@Id`, with `= default` for a field that has one), so a field the reader needs must be sent or have a default, a field both know must keep its type, and each variant sent must be known to the reader, and exits with 1 when it finds any (`crates/dovy_cli/tests/cluster_check.rs`). Remote tasks are known by their place in the build. Each binary carries its manifest, and before a node first calls a remote method or task on another node it fetches that node's manifest and compares the two for that entry point and the types both send: a field both builds know with two types refuses the call as `Incompatible` with the reason, before anything is sent, while a field only one knows is left to the wire format (`crates/dovy_cli/tests/cluster_check.rs`, with three builds in a real cluster). Not yet: the check for typed endpoints, `cluster-schema.lock`, `@Remote` names and `[cluster] mixedBuilds`.

## 29.9 Agreement: leases, leaders and replicated state

The tools above make each operation fail visibly; some programs also need nodes to agree. The `cluster.consensus` module provides it, built on Raft:

```kotlin dovy
@Derive(Binary)
enum Command { Credit(account: AccountId, amount: Money) }

let ledger = consensus.replicated<Ledger, Command>(cluster, "ledger", Ledger.empty(), replicas = 5) { state, cmd ->
    match cmd {
        Credit(account, amount) -> state.credit(account, amount)
    }
}
ledger.apply(Credit(id, Money(50)))?            // linearizable: applied once, by every replica, in one order
let balance = ledger.read { it.balance(id) }?   // reads the agreed state
```

| Type | Use |
|---|---|
| `Replicated<S, C>` | A state of type `S` changed only by commands `C`, replicated on several nodes and applied in one agreed order. The update function must be deterministic, which the compiler checks: it may not reach I/O, the clock, random numbers or remote calls |
| `consensus.lease(cluster, name, ttl)` | Held by at most one node at a time while the majority is reachable, with a fencing token to pass to external systems: `acquire()` takes or renews it, `keep()` renews it in the background, `token()` is the token while this node holds it |
| `consensus.leadership(cluster, name)` | Every node that declares it campaigns for a leadership lease: `leader()` is the current holder, `leads()` whether this node holds it now |
| `consensus.lock(cluster, name)` | A distributed mutual-exclusion lease, with a fencing token: `lock()` waits for it, `unlock()` gives it up. It is not an object lock and gives no compile-time proof; it is for coordinating work, not memory |

The replicas of a replicated state are the members rendezvous hashing ranks first for its name when it is declared, so every node that declares it the same way agrees on them; a node that is not one of them reaches them. Leases read only monotonic clocks and compare no clock across nodes: a holder counts its lease from the moment it sent the request that granted or renewed it, for `ttl` shortened by the drift bound, and another node takes it only after it has seen the same holder at the same renewal round for `ttl` lengthened by twice that bound on its own clock, naming that round so the take fails if the holder renewed meanwhile.

**At database scale.** A store that replicates each range of its data separately runs thousands of groups per node. `cluster.consensus.Group` supports that:

- **Many groups per node.** Groups on the same pair of nodes share one heartbeat and one connection, and idle groups stop ticking until they are written to.
- **The log where the program wants it.** A group takes a `LogStore` (append, sync, truncate, read a range); the default stores it in files with the durability operations of [17.10](17-standard-library.md#1710-files-bytes-and-memory-for-systems-software), and a database stores it in its own engine.
- **Snapshots.** The state machine provides `snapshot()` and `restore(stream)`; a new or lagging replica receives a streamed snapshot, then the log after it.
- **Membership changes** by joint consensus, adding and removing replicas one change at a time while the group keeps serving.
- **Leader leases.** A leader that holds a lease serves linearizable reads without a round of consensus, under a stated bound on clock drift; reads from followers take a staleness bound instead.

**The clock model.** Leases measure time on each node's monotonic clock, never on wall-clock time, so a clock step does not end or extend a lease. What they assume is a bound on *rate drift* between nodes: `cluster.config.maxDrift`, 500 parts per million by default. A lease holder treats its lease as ending early by that fraction, and a node that grants a lease treats it as ending late by the same fraction, so two holders never overlap while the bound holds. A node checks its rate against its peers on every heartbeat, and one whose drift exceeds half the bound stops holding leases and reports `clock-drift` until it is back in range. A process paused longer than its lease (a stop-the-world pause in a foreign runtime, a suspended virtual machine) finds the lease expired on its next check before it acts, which is why every lease use goes through the token and not a cached flag.

**Effects and versions of a replicated state.** The update function of `Replicated<S, C>` is deterministic and has no effects. A command whose acceptance must cause an effect, such as sending an email when a payment is recorded, returns that effect as data: the update function's result may be `(S, List<Effect>)`, and the effects are carried out by the current leader after the command commits, each with its log index as idempotency key, so a new leader that redoes them after a failover can be deduplicated. The state and the command types are versioned like any transferable type (29.8); a replica on a new build replays the old log with the old command schema, and an update function that changes how an existing command behaves must keep the old behaviour for log entries before a stated index, `@Since(logIndex)`, or the group refuses mixed builds.

`consensus.replicated` is the one-group form of the same machinery.

Status: the consensus core is implemented, without I/O, in `cluster.consensus`: `Raft` is one replica of one group, driven by `tick()`, `step(envelope)`, `propose`, `readIndex`, `changeMembership` and `transferLeadership`, whose `ready()` lists the messages to send, the entries to apply, a snapshot to restore and the reads that may be served; `LogStore` is the log interface, with `MemoryLog` and `FileLog`, the default, which keeps checksummed records in a directory, drops a torn tail when it opens and writes the log again by a rename after each snapshot (`run/raft_file_log.dovy`); `SharedLog` keeps the logs of every group a node runs in one such file, each group's snapshot in its own directory, so `RaftService` syncs one file per round however many groups wrote, rewrites the file from the groups' logs once it has grown past a bound, and moves a group's `FileLog` into it the first time the group opens (`run/raft_shared_log.dovy`); `RaftHost` holds the groups of one node, batches their messages per destination, quiets idle groups and sends one `Alive` per pair of nodes in their place (`run/raft_consensus.dovy`). `consensus.replicated<S, C>` runs one group per declared state over the cluster transport (`RaftService` with its own entry point), with linearizable `apply` and `read`, and compacts its log by snapshotting the state; `lease`, `lock` and `leadership` are replicated states of that kind (`run/raft_replicated.dovy`, `run/raft_lease.dovy`). Range leaders of Dovy-DB answer reads under their lease or after a ReadIndex round (`RaftService.read`). Not yet: moving the replicas of a replicated state when members come and go, snapshots streamed in chunks, measured clock drift, follower reads, effects and `@Since`, the compiler's check that the update function is deterministic.

## 29.10 Data-parallel work on a cluster

`collection.parallel()` spreads a pipeline over the cores of one machine ([28.9](28-collections-and-streams.md#289-parallel-pipelines)); `distributed()` spreads it over the cluster with the same operators:

```kotlin dovy
let revenue = cluster.dataset<Sale>("s3://sales/2026/*.parquet")
    .distributed()
    .filter { it.country == "FR" }
    .groupBy { it.product }
    .map { (product, sales) -> (product, sales.sumOf { it.amount }) }
    .collect()?                                  // Result<Map<ProductId, Money>, JobError>
```

- **Partitions.** The input is split into partitions, each processed as a fused, vectorized loop on one node, close to its data when the source reports locality. `groupBy`, `join` and `sortBy` exchange data between nodes over the transport, streamed and with backpressure.
- **Lambdas** must be transferable (29.3). Nothing is serialized but their captured values.
- **Fault tolerance by recomputation.** The runtime records how each partition was computed. When a node is lost, its partitions are recomputed on others from their inputs, which is correct only if the stages have no other effect. The compiler infers that from the call graph, as it infers parking ([11.6](11-concurrency.md#what-the-compiler-proves-about-object-locks)): a pipeline whose stages are free of effects outside their result is recomputed on loss; one with an effect, such as writing to a database, runs each partition at most once, and losing a partition fails the job with `JobError.Lost` unless the stage is marked `@Idempotent`.
- **Determinism.** `reduce` and `fold` need an associative function, as on one machine, and the result is deterministic for a given partitioning.
- `parMap(on = placement)` covers the simple case of independent tasks without a pipeline.

### Tensors and training on many machines

Tensors are transferable, and the `tensor` and `ml` modules of [chapter 14](14-numerics-and-ai.md) extend to a cluster:

- A `Mesh` names devices across nodes, such as 8 GPUs on each of 4 nodes. `tensor.shard(mesh, axis = 0)` splits a tensor over it, and operations on sharded tensors run where their shards are, with the communication inserted by the compiler from the sharding of their operands.
- Collectives (`allReduce`, `allGather`, `reduceScatter`, `broadcast`) go over the fastest path available: the vendor's collective library between GPUs (NCCL, RCCL), RDMA between hosts where it is present, the cluster transport otherwise.
- Data-parallel, tensor-parallel and pipeline-parallel training are strategies of the `ml` module over a `Mesh`, with checkpoints written so that a job restarts on a different number of nodes.

**Status:** `on.distributed(items, partitions, placement)` splits a list into partitions (one per live node by default) with `map`, `filter`, `flatMap`, `groupBy`, `sortBy`, `keyBy` with `join`, `reduce`, `collect` and `count`: the compiler makes each stage's block an entry point of the build, so a partition goes through every stage up to the next exchange on one node, sent once with what the blocks capture (checked as for remote tasks); `groupBy` gives `Group(key, items)` values: a job runs in phases split at each exchange (`groupBy`, `sortBy`, `join`); at a `groupBy` every node buckets the groups of its partitions by the encoding of their keys and keeps the buckets, and each partition of the next phase is made on a node that fetches its bucket from every node of the phase before, so the data goes from node to node and only the results come back to the caller; the phases do not wait for each other: every task of a job up to a sort starts at once, and a partition fetches each bucket as soon as the partition that makes it is done, asking the caller which node keeps it, so a slow partition delays only the buckets it makes; a partition is cut into chunks (`on.distributed(items, chunk = 4096)`, and `chunk` lines for `textFiles`): at a `groupBy` or `join`, each chunk goes through the stages and is bucketed in turn, the partition's node is told to the next phase when it starts, each partition of the next phase takes the chunks of its bucket as they are made, joining them, and a chunk is dropped from the node that made it once taken, while a partition with more than four chunks per bucket not yet taken waits for the next phase; a chunked partition whose node is lost makes the job run again rather than moving; `on.textFiles(files)` makes a partition of the lines of each `FileAt(node, path)`, read on that node, where the stages up to the first exchange run too, and a file whose node is lost fails the job (`run/cluster_text_files.dovy`); `on.parquetFiles<T>(files)` reads the rows of Parquet files the same way, each field of the value `T` from the column of its name (a missing column giving null to a nullable field, a LIST column of primitives filling a `List` field, a group of columns a value of several fields, a MAP a `Map`), the caller sending a shape of `T` so the reading node writes the rows' encoding without code of `T`; `on.textObjects(store, keys)` and `on.parquetObjects<T>(store, keys)` read the objects of a bucket (`objectstore.StoreAt`, the bucket's address and credentials) on the nodes the placement picks, so a lost node's objects are read again on another, and `on.dataset<T>("s3://sales/2026/*.parquet")` lists the keys a pattern matches here and reads them so, the bucket's endpoint, region and credentials taken from the environment as AWS's tools take them (`StoreAt.fromUrl`) unless a `store` is given (`run/cluster_sources.dovy`); a job's buckets are dropped when it ends, and a job that lost a node with buckets runs again from its inputs when its stages may; `sortBy` sorts each partition on its node and keeps it there, the caller chooses key ranges from samples of the sorted keys the nodes send back, each node splits its sorted partition by the ranges, and each partition of the next phase fetches its range from every node and merges the sorted runs, ties in partition order; `keyBy` pairs elements with their keys and `left.join(right)` gives the `Joined(key, left, right)` of an inner join: both sides run their phases, bucket their pairs by key into as many buckets as the left side has partitions, and each partition of the next phase fetches its bucket of both sides and pairs them, each key's pairs in one partition in the left side's order; `leftJoin` also keeps the left elements without a pair, with `null` on the right, and `fullJoin` the elements of both sides without one; `reduce` reduces each partition on its node, then the partials in order. A partition whose node is lost runs again on another node when no stage may park, which the effects pass of 11.6 decides per stage; parking inside a function marked `@Idempotent` (imported from `cluster`) does not count; otherwise the job fails with `JobErrorKind.Lost` (`run/cluster_distributed.dovy`, `errors/distributed.dovy`). Parquet columns nested to any depth (lists of groups, lists of lists, maps of lists, lists and maps inside groups) are assembled on the nodes from their definition and repetition levels. A chain of `map`, `filter` and `flatMap` runs as one pass over each partition, with one entry point for the whole chain. The chunks of a bucket are pushed: each partition of the next phase is placed before the job starts, so a chunked partition sends each chunk's buckets to the nodes of the tasks that take them as soon as the chunk is bucketed, and a node holds the send while its task is more than four chunks behind; the takers read their chunks where they run, and a taker whose node is lost makes the job run again, as a chunked partition does. Data-parallel training runs over remote tasks (29.4): the `ml` module packs parameters and rows as `Shipment`s, `workerStep` computes a worker's gradients on its node, and `gather` weights them by rows in worker order, giving the same result as one model on the whole batch ([14.9](14-numerics-and-ai.md)); `ml.cluster.DataParallel(on, model, optimizer, label)` is the trainer over them: `step(x, y) { node, job -> on.run(node) { runJob(makeModel(), job, lossOf) } }` runs every node's share at once, runs the rows of a node lost or unreachable during the step again on the nodes left (up to `attempts` rounds), gives a share to nodes that joined from the next step on, and stops with a `TrainError`, changing nothing, on any other remote failure; `save(path)` writes the parameters, buffers, optimizer state (`ml.Optimizer.stateTensors`) and step count to one safetensors file renamed into place, and `resume(path)` takes them back on any number of nodes (`run/ml_data_parallel.dovy`). A `Mesh` is `on.mesh(nodes, perNode)`, devices numbered across the nodes in order; `mesh.shard(t, axis)` splits an `f32` tensor along an axis into one shard per device, the first ones a row longer, each kept in its node's memory, and a `ShardedTensor` gives element-wise operations with a tensor sharded the same way, scaling, `relu`, `exp`, `tanh`, `matmul` of row shards by a right side sent to every device and `sum`, all run where the shards are, and `gather` joins the shards here; `t.shard(mesh, axis)` writes the split on the tensor, and `ts.perDevice(mesh)` on a list of tensors (both imported by name from `cluster`); operands sharded differently are brought together from their shardings: `resharded(axis)` moves a sharded tensor to another axis node to node (each device fetching its slice of every other shard, cut where it is kept), an element-wise operation reshards its right side to the left side's axis first, and `matmulSharded(right)` reshards the left side by rows when it is not and gathers `right` on every device node to node before each device multiplies its rows; tensors of `f64` are sharded the same way (`t.shard(mesh)` on a `Tensor<f64>`, `mesh.shard64`, `mesh.replicate64`), their operations and collectives run in `f64` on the nodes, and `gather64`, `sum64`, `scaled64`, `matmul64` and `tensors64` give and take `f64`, while mixing the two element types is `MeshErrorKind.Shape`; tensors of `f16` and `bf16` are sharded too (`t.shard(mesh)`, `mesh.shard16`, `mesh.shardBf16`), their elements crossing machines as their own values and each operation on the nodes computing in `f32` and rounding its result as `Tensor<f16>` does (a collective adds in `f32` and rounds once), `matmul16`, `matmulBf16`, `gather16` and `gatherBf16` giving and taking them, and mixing element types in an operation being `MeshErrorKind.Shape`; tensors of `Int` are sharded too (`t.shard(mesh)`, `mesh.shardInt`), their operations exact on the nodes, `gatherInt`, `sumInt` and `matmulInt` giving and taking `Int`s, and `exp`, `tanh` and scaling by a fraction refused as `MeshErrorKind.Shape`; `mesh.plan()` gives a `Plan` that records operations on sharded matrices (`input`, `matmul`, `sum`, `difference`, `product`, `relu`, `tanh`, `exp`, `scaled`) before running them, then chooses for every intermediate result whether it is sharded by rows or columns and for every product whether it runs by rows (the right side gathered), by columns (the left side gathered) or by the inner dimension (partial products added node to node), so that the fewest elements cross machines over the whole graph, counted as a reshard moving `(n - 1) / n` of a tensor, a gather `n - 1` times it and adding partial products `n - 1` times the product; `cost(out)`, `stepwiseCost(out)` (what deciding one operation at a time moves), `explain(out)` and `run(out, axis)` give the choice and run it, freeing the intermediate results; a `Planned` result implements `Add`, `Sub`, `Mul` and `MatMul` and has `relu`, `tanh`, `exp`, `scaled`, `run`, `cost` and `explain`, so the graph comes from ordinary tensor expressions on the plan's inputs: `((x @ w1).relu() @ w2).run()`; `x @ y` between two `ShardedTensor`s itself starts a plan on their mesh and gives a `Planned`, so such an expression is planned as a whole wherever it is written, and two `Planned` values of different plans combine by copying the steps of the right one's graph into the left one's plan (its inputs shared, not copied, and a step copied once however often it is reached), while `x + y`, `x - y` and `x * y` between two `ShardedTensor`s still run at once and a `ShardedTensor` on the right of a `Planned` joins its plan; and a function marked `@AutoShard` (imported from `cluster`, in a file that imports `cluster`) whose parameters are `ShardedTensor`s and whose result is `Result<ShardedTensor, MeshError>` is planned by the compiler: its body is plain tensor code over the parameters (`= (x @ w1).relu() @ w2`), and the checker writes a twin of the function over `Planned` values with the same body, so the body records a plan on the tensors' mesh, which chooses every intermediate sharding for the whole body and runs it; parameters of other types (a rate, a flag) are passed to the twin as they are, so the body may mix them with the tensors; `Planned` also takes a `ShardedTensor` (made in the body, which joins the plan as an input), a plain `Tensor<f32>` (a constant the plan shards when it runs, by rows or by columns as it prefers, counted as its size sent from the caller) and an `f32` factor as the other operand; a tensor-parallel layer runs with one collective: a `PerDevice` input times a weight sharded by columns (`PerDevice.matmulSharded`) gives a product sharded by columns with no communication, and a tensor sharded by columns times one sharded by rows the same way (`matmulLocal`) gives each device a partial product whose `allReduce` is the whole; a pipeline of layers is `mesh.pipeline(weights)`, layer `i` (`relu(x @ w)`, the last without `relu`) kept on device `i`, and `forward(x, micro)` cuts the batch into micro-batches that device 0 takes in turn, each device sending its result for a micro-batch straight to the next device's node and going on with the next one, so every stage works at once (a stage that fails tells the next, which stops waiting); `train(x, target, micro, rate)` is one step of gradient descent on the mean squared error through the same pipeline: the last stage starts each micro-batch's backward pass as soon as it has its output, every stage sends its input's gradient to the stage before, node to node, and once every micro-batch went back each stage moves its own layer, so only activations and their gradients cross machines and the step equals the same step on one machine; the step runs one forward, one backward: stage `i` of `n` keeps the inputs and outputs of at most `n - i` micro-batches and, holding that many, waits for the gradient of the oldest before taking the next, so a stage's memory does not grow with the number of micro-batches, and `peaks()` gives the most each stage held in the last step; `train(..., optimizer = Optimizer.adam())` or `Optimizer.sgd(momentum)` moves each layer and bias as `ml.Adam` and `ml.SGD` do, each stage keeping the optimizer's state for its own layer on its node, so the state never crosses machines and `free()` drops it with the layers; `checkpoint()` fetches the layers, biases, optimizer state and step count as a `Checkpoint`, and `mesh.resume(checkpoint)` lays them on another mesh, of other nodes or fewer, whose next step is the one the original would have taken; `mesh.layered(layers, replicas = r)` (and `pipeline(weights, replicas)`) combines pipeline and data parallelism: replica `j`'s layer `i` is on device `j * layers + i`, each replica trains on its share of the rows, and before moving, the copies of a layer send each other their gradients node to node and add them in replica order, so every copy takes the same step, the one a single pipeline takes on the whole batch; besides dense layers (whose input rows are flattened when they have more than two axes), a stage can be `Layer.conv(weight, bias, stride, padding, activation)`, a 2-D convolution of `[batch, channels, height, width]` as `ml.Conv2d` computes it, or `Layer.attention(query, key, value, output, heads, causal)`, self-attention over `[batch, positions, size]` as `ml.MultiHeadAttention` computes it, each with its own tensors kept and trained on its device (`layers()` fetches them all); a stage keeps only the inputs of the micro-batches it holds and computes the stage again from them in the backward pass, so its memory does not hold intermediate results; `weights()` fetches the layers; `mesh.layered(layers)` builds a pipeline of `Layer(weight, bias, activation)` values (`Relu`, `Tanh` or `Identity`, a bias added to each row and trained too, `biases()` fetching them), and `train(..., loss = Loss.CrossEntropy)` minimizes the cross-entropy of the softmax of the last layer's output, which must be `Identity`, against target rows of probabilities, and `Loss.MeanAbsolute`, `Loss.Huber` (squared within 1 of the target, absolute beyond) and `Loss.BinaryCrossEntropy` (of the sigmoid of each output, which must come from an `Identity` layer) average over elements; a `PerDevice` tensor (`mesh.perDevice(ts)`, `mesh.replicate(t)`) has a tensor of its own on each device, and its collectives go node to node without the caller: `reduceScatter(axis)` leaves each device its slice of the sum, cut on every other device's node and fetched from there, `allGather` gives every device the whole of a sharded tensor, `allReduce` is the two in turn, and `broadcast(from)` copies one device's tensor to all; a wrong shape or axis is `MeshErrorKind.Shape`, and a lost node `Lost` (`run/cluster_mesh.dovy`). Compiled derivatives go through these operations, each collective's pullback its transpose ([27.8](27-performance.md#278-automatic-differentiation); `run/autodiff_mesh.dovy`). Not yet: `DataParallel` adding the gradients between the workers (an all-reduce) rather than on the calling node, keeping buffers such as batch-norm statistics from the workers, and types a remote block names without their import in its file; devices that are GPUs and the vendor collective libraries and RDMA between them, the compiler choosing shardings for tensor code that neither starts with a product of sharded tensors nor sits in an `@AutoShard` function (`x + y` of two sharded tensors runs at once) and losses beyond those of `Loss`.

## 29.11 Observability, debugging and testing

- **Tracing.** Every remote call, task and channel hop carries the trace context, so a request is one trace across every node it touched ([24.8](24-conveniences.md#248-observability)).
- **Stack traces cross machines.** A failure in a remote task shows its own stack followed by the logical stack of the caller on the other node, as the logical stack of [20.3](20-debugging.md#203-fibers-in-the-debugger) does across fibers.
- **The debugger attaches to several nodes** at once and shows one task tree for the cluster, with each remote task under the scope that started it. `dovy cluster status` shows the members, their load, the published objects and the remote tasks of a running cluster.
- **The flight recorder** of each node records the cluster's messages with the fiber events, so a recording from several nodes replays as one timeline.
- **Deterministic simulation.** In tests, `test.cluster(nodes = 5)` runs a whole cluster inside the test process, with a simulated network, the virtual clock of [19.9](19-testing.md#199-concurrency-in-tests) and one seeded random source. Faults are injected by policy: lost and reordered messages, slow links, partitions, nodes that crash and restart, and storage faults on each node's simulated disk ([19.9](19-testing.md#199-concurrency-in-tests)). A failure prints its seed, and the same seed replays the same run exactly:

```kotlin dovy
test "a reservation survives the loss of the home node" {
    let net = test.cluster(nodes = 5, faults = Faults.random(seed = 42))
    net.run { deployInventory() }
    net.partition(net.nodes[0])
    net.crash(net.nodes[1])
    assert net.run { totalReserved() } == Ok(expectedTotal)
}
```

- **What the simulation covers, and what it does not.** Inside `test.cluster`, every node is a set of fibers on one deterministic scheduler, and everything the runtime does for them is simulated: the network, the clocks (each node's monotonic clock drifts within `maxDrift` by the seeded source, so lease bugs show up), timers, `test.fs` disks and the cluster runtime itself. The run is exactly reproducible as long as the code under test reaches the outside world only through these. A call that leaves the simulation (a real socket, a real file, a foreign library with its own threads, the wall clock through a foreign call) is a compile error inside a `test.cluster` block unless it goes through a declared stub (`net.stub(sql.connect) { ... }`), and one reached only at run time, through reflection or a plugin, fails the test with `left-simulation` and the call's stack, never a silently unrepeatable run. Real threads inside foreign code and real hardware timing are outside the model; `test.cluster(real = true)` runs the same test over real processes and loopback sockets, with fault injection but without replay.

**Status (2026-12-11).** The simulated cluster is `cluster.simulate(nodes, faults, config, disks)` (`std/cluster/sim.dovy`), which gives a `Simulation`: every node is a `Cluster` in the process over a simulated network that loses, delays and reorders messages by a seeded `Faults` policy, with `isolate`, `partition`, `heal`, `crash` (no word to the others), `restart` (a new node identity) and `run(i) { ... }`. Each node has an `fs.SimDisk` (`std/fs/disk.dovy`) that every `fs` call on its fibers uses: it keeps written and synced data apart, so a crash drops what was not synced, and injects read and write errors, a capacity limit, torn writes at sector granularity and latency by `DiskFaults` (`run/cluster_simulation.dovy`, `run/fs_simulated_disk.dovy`). Run inside `deterministic(seed) { ... }` ([19.9](19-testing.md#199-concurrency-in-tests)), every node's fibers share one carrier with a virtual clock and a fixed or seeded order, so a run replays exactly and seconds of cluster time pass in milliseconds (`run/cluster_deterministic.dovy`). Each node's clock drifts: `Faults(drift = ppm)` gives every node index its own rate within that bound, drawn from the seed and kept across restarts (`sim.drift(i)`), which the node's monotonic clock and its sleeps follow, and so its leases and membership probes (a `timeout` still runs on true time) (`run/cluster_clock_drift.dovy`). Not yet: `test.cluster` as the name of the whole, and the compile-time check on calls that leave the simulation.

## 29.12 WebAssembly and other targets

- Every native tier-1 target can be a full node. Nodes of different architectures and operating systems mix freely, since the wire format is canonical.
- `wasm32-wasi` builds can be full nodes where the host gives them sockets.
- `wasm32-web` builds join as **client nodes** over WebTransport or WebSocket through a gateway node: they can call `Remote` objects and use channels, but no task is placed on them, since a browser tab can leave at any time.
- The `freestanding` profile ([23.8](23-targets-and-execution.md#238-embedded-and-freestanding-programs)) has no cluster runtime.

## 29.13 Performance requirements

Targets, not measurements. They join the benchmark gates of [chapter 27](27-performance.md) when the cluster runtime lands:

| Measure | Target |
|---|---|
| A remote call with small arguments, nodes in one data centre | At most 20 µs above the network round trip, at the 99th percentile |
| Remote calls between nodes on one host | Under 5 µs, through shared memory |
| Encoding of fixed-size values and numeric buffers | No copy beyond the transport's own |
| Channel throughput between two nodes, small items | At least 80% of the link's bandwidth, with batching |
| A node declared lost | Within 2 s by default, configurable |
| A distributed pipeline against the leading cluster frameworks | At least 2x faster on the same hardware, and lower memory per node |

## 29.14 What is deliberately not done

- **No transparent remote objects without `Result`.** Making a remote call look exactly like a local one hides the commonest failure of a distributed system; Dovy keeps the syntax and changes the type.
- **No code shipping.** Sending closures as code would need a virtual machine or a run-time compiler; identifiers of compiled entry points give the same reach with the security and speed of ahead-of-time code.
- **No distributed garbage collection.** Remote references do not keep objects alive, so nothing has to agree about reachability across machines.
- **No distributed object locks.** Agreement goes through leases and replicated state (29.9), which are explicit and fenced.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
