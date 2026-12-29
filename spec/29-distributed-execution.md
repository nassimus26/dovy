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

**Deployment warning.** The current transport uses unauthenticated plaintext TCP. Use an isolated, trusted network. The certificate configuration and mutual authentication below are design requirements ([25.10](25-semantics.md#2510-conformance-suite)).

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

**Membership** uses a gossip protocol with indirect probing (SWIM): each node probes a few others, a node that misses its probes is first suspected and then declared lost, and the declaration reaches every member in a time logarithmic in the size of the cluster. A node declared lost that was only slow, frozen or partitioned away comes back as the same member, without a restart: the members ask the lost ones again, less and less often, and a node that learns it was held for lost refutes it with a new incarnation. What was settled by the loss stays settled: its leases and remote tasks are over, its channels are closed, and the sharded objects it held start anew. Two kinds of node never come back: one that left, and one whose place another node took meanwhile (`cluster.settlePlaces`). A process that starts again is always a new member.

**Transport.** Nodes on one host talk through shared memory, other nodes through QUIC or TCP with TLS 1.3 and mutual authentication by certificate. Messages to one node share one connection, with separate streams so that a large transfer does not delay small messages.

**Status (2026-12-10).** The first part of the cluster runtime is in `std/cluster`.

Done:

- `cluster.join(ClusterConfig)` gives a `Cluster` handle. Closing it leaves the cluster.
- Membership by SWIM: probes, indirect probes, suspicion, refutation, announced leaves and the return of a node that was only away. `nodes(label)` and `stateOf(node)` read it.
- Named entry points: `handle(name) { request -> ... }` serves one, `call(node, name, payload, limit)` calls it.
- Typed entry points: `Endpoint<A, R>(name)`, served with `cluster.serve` and called with `cluster.request`, their values in the binary format of 29.3.
- Errors are `RemoteError`: `NodeLost`, `Unreachable`, `TimedOut`, `Gone`, `Failed` or `Incompatible`.
- Calls to one node share one TCP connection.

Not yet: TLS, QUIC, shared memory and `dovy.toml` configuration.

**Security.** A node accepts connections only from nodes whose certificate the cluster trusts. A peer can ask a node to run only the entry points compiled into its binary ([29.8](#298-code-identity-and-rolling-upgrades)), with arguments that are checked data, never code. A compromised node can therefore misuse the program's own operations but cannot run code of its choosing elsewhere. `cluster.restrict` limits which labels may call which entry points.

## 29.3 What may cross machines

A type is **transferable** if a value of it can be copied to another machine and mean the same thing there. Like shareable ([11.5](11-concurrency.md#115-what-may-cross-fibers)), the property is derived by the compiler and never declared, and generic code states it as a bound: `fun publish<T: Transfer>(item: T)`. Every transferable type is shareable.

| Type | Transferable? |
|---|---|
| Primitives, `String`, `Bytes`, `Decimal`, `Duration`, `Instant`, dates and times, `Uuid` | Yes |
| Values, enums, tuples, `Array<T, N>` and collections of transferable types | Yes. They are copied |
| `Remote<T>`, `Node`, a `Channel<T>` of a transferable `T` | Yes. They are addresses, not the things they name ([29.5](#295-remote-objects), [29.7](#297-channels-across-machines)) |
| Host tensors of transferable elements | Yes. A `DeviceTensor` names local device storage. Use `toCpu()` before transfer and `to(dev)` at the destination. See [29.10](#tensors-and-training-on-many-machines) |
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

**Status (2026-12-10).** The format is the `encoding.binary` package.

- `binary.encode(x)` and `binary.decode<T>(bytes)` give the compact form, for data one build writes and reads back. The encoding is canonical, and damaged input is a `BinaryError`, never a crash.
- `binary.encodeWire` and `binary.decodeWire` give the wire form, used by every remote call, task, channel and endpoint. Fields are tagged by id (`@Id(n)`, or one derived from the name), so a reader skips fields it does not know and gives a missing field its default.
- A value missing a field that has no default, or a variant the reader does not know, is refused as `Incompatible`. It never decodes to a wrong value.
- A field of type `binary.UnknownFields` keeps the fields an older build does not know and sends them on.
- A class, or a value with a class field, is refused at compile time, naming the field.

Not yet: `@Id` on variants, the `Transfer` bound, schema fingerprints and streaming of large collections.

**The wire format** is generated per type at compile time, like the encoders of [24.2](24-conveniences.md#242-serialization), and streams: a large collection is sent and received element by element. A `value` whose fields are all `f64` or `f32` is sent as its bytes, little-endian, and `Bytes` and numeric buffers are sent without a copy on either side where the transport allows it. Each type has a schema fingerprint, used by the compatibility check of 29.8. `@Derive(Binary)` uses the same format, so a value can be stored and later sent unchanged.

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
- **Scope ownership across machines.** A remote task belongs to the scope that started it. When the scope ends, fails or is cancelled, the parent asks its remote tasks to stop, and the scope does not finish until each of them is *settled*, in the sense of the table below.
- **Leases.** A remote task holds a lease from its parent's node, renewed by the membership protocol. When the lease expires, the remote node requests cancellation under [11.4](11-concurrency.md#114-cancellation-and-timeouts). A computation without a cancellation point or a blocking foreign call can continue past expiry.

**The life of a remote cancellation.** Across a partition the parent cannot see the child stop, so "cancelled and awaited" is a protocol with named states, not a promise:

| State | Meaning | Settled? |
|---|---|---|
| requested | The parent sent the cancellation; no answer yet | No |
| acknowledged | The child's node confirmed that the task stopped, with its outcome | Yes, with that outcome |
| lease expired | No answer, but the lease the task ran under has run out on the parent's clock, plus the drift bound of 29.9. The parent can stop waiting, but the child may still be running | Yes, as `NodeLost`: whether its effects happened is unknown |
| completion unknown | The child's node was lost before acknowledging and the lease has not yet run out | No: the scope waits for the lease |

- A scope returns `NodeLost` for a task only in the *lease expired* state: this settles the parent’s wait for a reply. Only acknowledgement confirms termination. The expiry threshold includes the lease time (`cluster.config.leaseTtl`, 10 s by default) and the drift allowance. A caller that must answer sooner can report `TimedOut` while the scope continues to settle the task. The current implementation checks the local lease time after each probe without adding the drift allowance ([25.10](25-semantics.md#2510-conformance-suite)).
- **Fencing external effects.** A task that ran under a lease carries its lease's fencing token (`lease.token`, increasing for each grant). A write to an external system that may outlive the lease passes that token, and a system that accepts it rejects any write carrying an older token than one it has seen. The design requires `sql` transactions, the `events` queues and `cluster.lock` to take the token directly. SQL and event queues currently lack automatic enforcement ([25.10](25-semantics.md#2510-conformance-suite)). For other systems, the token is a value the program passes on. A task with no fencing whose effect must not happen after cancellation is the case the lease cannot cover, and the documentation of `spawn(on =)` says so.
- **Cancellation and deadlines travel.** Cancelling a remote task cancels it on its node with the semantics of [11.4](11-concurrency.md#114-cancellation-and-timeouts). A `Deadline` in the context goes with the task, and so does every context value whose type is transferable ([11.9](11-concurrency.md#119-context-values)): request identifiers and trace spans follow work from node to node without code.
- **Failures.** A bug in a remote task, `fail(...)`, comes back as `RemoteError.Failed`, carrying the message and the remote stack trace. The caller decides: `?` passes it on as an error, and `.orFail()` turns it back into a failure of the calling fiber.
- `parMap(on = placement)` and `race(on = ...)` are the distributed forms of the helpers of 11.2.

**Status (2026-12-11).** Remote tasks are in.

- `on.run(node) { ... }` runs a block on another node and gives `Result<T, RemoteError>`. Capturing `self`, an object or a `var` is a compile error.
- `on.spawn(node) { ... }` starts long-lived remote work owned by the current `TaskScope`. Closing the scope requests cancellation and waits for settlement.
- Leases: the caller's node renews each task's lease. Expiry requests cooperative cancellation. A lost reply leaves the outcome unknown.
- A `RemoteTask` reports its state: running, done, failed, requested, acknowledged, lease expired or completion unknown.
- Placements: `cluster.any(label)`, `cluster.least(load)`, `cluster.owner(key)` and `cluster.on(node)`. `scope.spawn(on = placement) { ... }` uses them.
- `on.parMap(items, placement)` runs one task per item at once. `on.race(nodes)` keeps the first answer and cancels the rest.
- A failure comes back with its message and the stack trace from the remote node.
- Context travels with a task: the deadline, declared context keys, log fields and the current trace span.
- A receiver using `cluster.FenceGate` rejects tokens older than the newest it has seen. Token ordering alone cannot detect expiry before a newer token arrives.

Not yet: `sql` transactions and `events` queues that check the fence themselves.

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

**Status (2026-12-11).** Remote objects and sharded objects are in.

- Every non-generic `shared class` in a file that imports `cluster` can be published. `cluster.publish(node, name, obj)` serves it, and `cluster.lookup<T>(node, name)` gives a `Remote<T>`.
- `remote.m(a, b)` is checked against `T.m` at compile time and gives `Result<R, RemoteError>`.
- `cluster.sharded<K, T>(node, name) { key -> T(key) }` makes one object per key on the node that rendezvous hashing picks.
- `consensus.sharded<K, T>` makes objects that move. Raft keeps the table of owners, and `move(key, to)` carries the object's snapshot to its new home. A key whose owner is lost gets a fresh object elsewhere.

Not yet: properties, `RemoteCallError<E>` for methods returning `Result`, `@ParksLocked`, `cluster.host` and moving a single published object.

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
- **Retrying.** `@Idempotent` declares that repeating a remote operation is safe. `@Retry` selects the retry policy for such an operation. A transient failure alone gives no permission to repeat a remote effect. A retry is a new attempt and must reuse the logical operation’s idempotency key when one is needed. `@Timeout` and `@CircuitBreaker` follow [24.7](24-conveniences.md#247-caching-scheduling-and-resilience).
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
- **Schema.** Each field of a transferable type and each enum variant has a stable *field id*. By default it is derived from its name; `@Id(4)` from `encoding.binary` fixes it, so that a field can be renamed without changing its id. The *fingerprint* of an entry point is a hash of its parameter and result schemas. Ids are never reused: `dovy cluster check` keeps the retired ids of each type in `cluster-schema.lock`, which is committed with the code.
- **Compatibility is directional.** On the wire, a value carries field ids. A receiver fills a field missing from the message with its declared default, and a field without a default makes the change incompatible. A receiver skips a field id it does not know, and keeps it in the value's `unknownFields` when the value is sent on unchanged, so a middle node on an older build does not lose data. A new enum variant is compatible only in the direction where the receiver knows it: the check reports, for each type and each direction, old to new and new to old, whether the two builds can exchange it. A receiver that gets an unknown variant anyway returns `Incompatible` for that call, never a wrong value.
- **The cluster manifest.** The compiler writes identities, schemas and fingerprints into the binary. When two nodes connect, they exchange manifests, and each call is checked against the receiver's schema for that entry point in that direction. Two builds of the same source always agree, on every target and architecture.
- **Rolling upgrades are checked before deployment.** `dovy cluster check old new` compares the manifests of two builds and reports every entry point and type the two would not agree on, with the reason and the direction. What it checks is the shapes: field ids, defaults, variants and signatures. It does not check that a method still means what it meant, which no compiler can know: a change of meaning behind an unchanged signature needs a new entry point, such as `reserveV2`. The report says which changes need a two-step rollout, and in which order.
- **Different programs.** Two programs may form one cluster if they share a package that defines their remote interface. Only the entry points of that package are callable between them.

**Status (2026-12-11).** The manifest and its checks are in.

- The manifest is text: one line per remote method, remote task and type that crosses machines.
- `dovy cluster manifest` prints it, and `dovy build --cluster-manifest` writes it beside the output.
- `dovy cluster check old new` compares two builds, in both directions, and exits with 1 on any break: a method gone or changed, or a type one build can no longer read from the other.
- Each binary carries its manifest. Before a node first calls another, it compares the two and refuses a call whose types disagree, as `Incompatible`, before anything is sent.

Not yet: the check for typed endpoints, `cluster-schema.lock`, `@Remote` names and `[cluster] mixedBuilds`.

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
ledger.apply(Credit(id, Money(50)))?            // one ordered update per committed request. A lost reply leaves its outcome unknown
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

**Status.** The consensus core is in `cluster.consensus`.

- `Raft` is one replica of one group, without I/O. The caller drives it with `tick`, `step`, `propose`, `readIndex`, `changeMembership` and `transferLeadership`.
- Logs: `FileLog` (checksummed, survives a torn tail) and `SharedLog`, one file for every group on a node.
- `RaftHost` runs many groups on a node, batches their messages and keeps idle groups quiet.
- `consensus.replicated<S, C>` replicates a state with linearizable `apply` and `read`. `lease`, `lock` and `leadership` are built on it.
- Large snapshots stream in chunks.
- Clock drift is measured. A node that drifts gives up its leases.
- Follower reads: linearizable, or at once within `maxStaleness`.
- Replicas move with the members: a lost node is replaced, and a group short of replicas grows as nodes join.
- Effects are data, carried out once by the leader after commit.
- Behaviour versions (`@Since`) switch only once every replica has the newer build.

Not yet: the compiler's check that the update function is deterministic.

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

**Status.** Distributed collections, distributed training and sharded tensors are in.

Distributed collections (`on.distributed(items)`):

- Stages: `map`, `filter`, `flatMap`, `groupBy`, `sortBy`, `keyBy` with `join`, `leftJoin`, `fullJoin`, `reduce`, `collect` and `count`.
- The compiler makes each stage an entry point of the build. A chain of `map`, `filter` and `flatMap` runs as one pass.
- Data moves node to node at each exchange. Only results come back to the caller.
- Phases overlap, and partitions are cut into chunks so memory stays bounded.
- Sources: lists, text files and Parquet files on the nodes, objects in an S3-style store, and `on.dataset<T>("s3://...")` patterns.
- A partition whose node is lost runs again elsewhere when its stages may. Otherwise the job fails with `JobErrorKind.Lost`.

Training across machines:

- `ml.cluster.DataParallel` trains one model on every node's share of the batch. It survives a lost node, takes in new nodes, and saves and resumes on any number of nodes.
- The workers keep a replica of the run (parameters, buffers, optimizer state) and add their gradients up between themselves: a reduce-scatter, where each worker sums one span of every share's gradients in row order, then an all-gather, after which each worker steps its replica with an optimizer rebuilt from `optimizer.recipe()`. No gradient reaches the caller; `trainer.pull()` (and `save`) brings the caller's model up to date, and a node that joins fetches the replica from one that has it. An optimizer without a recipe, or `allReduce = false`, gathers the gradients on the caller instead.
- Buffers come back from the workers averaged by rows: BatchNorm's running mean is the one a model on the whole batch keeps, its running variance the mean of the shares'.
- `ml.cluster.SyncBatchNorm2d` normalizes by the statistics of the whole batch: the workers of a step exchange their partial sums node to node in the forward and the backward pass, so a step matches one model with `BatchNorm2d` on the whole batch, running statistics included. Outside such a step it is `BatchNorm2d`. Because the shares meet, a node lost in any phase makes the whole step run again on the nodes left.
- `trainer.stepLoaded(batch, rows)` has the workers load their own rows: each job names its rows (`job.rows`), and the block passes a named loading function to `runJob(model, job, loss, data = load)`, so no row crosses machines from the caller.
- `trainer.onPhase` is called between the phases of a step (`"reduce"`, `"apply"`), where tests of a simulated cluster lose nodes.
- `ml.cluster.TensorParallel` splits a model between shards, Megatron-style: `ColumnLinear` gives each shard some of a layer's outputs, `RowLinear` some of its inputs, and the shards sum the partial outputs forward and the partial input gradients backward, node to node. Both start from the weights `Linear` with the same seed has, so the model trains step by step as its twin with `Linear` layers; `trainer.state()` joins the shards.
- `ml.cluster.PipelineParallel` keeps one stage of a model on each node and sends each batch through in micro-batches, GPipe-style: activations go to the next stage's node, gradients back, and each stage steps with its gradients summed over the micro-batches, as the whole model would.
- `ShardedAttention` splits multi-head attention by heads (query, key and value projections by rows, the output projection by columns, one sum forward and one backward) and starts from the weights of `MultiHeadAttention` with the same seed.
- Pipelines run the 1F1B schedule by default (`Schedule.OneFOneB`): once the pipeline is full each stage alternates a forward and a backward pass, so stage `i` of `n` keeps at most `n - i` copies of itself at once; `Schedule.GPipe` runs every micro-batch forward, then every one backward.
- `replicas` puts data parallelism on top of either: that many groups of shards, or pipelines, each take a run of the batch's rows, and each part adds its gradients up with the same part of the other groups before stepping. `PipelineParallel(shards = n)` splits every stage between `n` shards as well, so data, pipeline and tensor parallelism run at once.
- `PipelineParallel(chunks = v)` makes the `stages` stages virtual: each node keeps `v` model chunks (node `d` of `stages / v` holds stages `d`, `d + stages / v`, and so on) and runs them in the interleaved 1F1B order of Megatron-LM, so the pipeline fills and drains in passes of one chunk and stands idle `v` times less; it needs a number of micro-batches that is a multiple of the nodes per pipeline. `trainer.timeline()` gives the ticks a step takes and those each node is busy, each pass of a stage over a micro-batch taking one.
- Sequence parallelism: between a `RowLinear` and the next `ColumnLinear`, each shard computes the normalizations and activations on its rows only. `SequenceSplit` cuts the input into rows (of the batch, or of its positions), `ColumnLinear`, `RowLinear` and `ShardedAttention` made with `sequence = true` gather the rows before their products and scatter their sums after them (an all-gather and a reduce-scatter where an all-reduce was), `SequenceShared(layer)` adds up the gradients of a layer every shard keeps whole, such as `LayerNorm`, and `SequenceGather` joins the rows again.
- `DataParallel(zero = 1, 2 or 3)` shards the run's state across the workers, as ZeRO and FSDP do: the vector of every parameter then every buffer is cut into one piece per worker (the spans of the reduce-scatter), and each worker keeps the optimizer state of its piece only, steps it with its summed span and copies the new piece to the next worker, so one lost node loses no state. Stage 2 also frees each worker's gradients once the reduce-scatter has read them; stage 3 keeps only the pieces between steps, a worker fetching every piece at the start of its share and dropping the whole model once its gradients are computed. SGD and Adam are elementwise, so a sharded run takes the steps of an unsharded one to the bit; `trainer.kept()` gives the elements each node keeps.
- `save(path)` writes every part's parameters, optimizer state and split axes and the step count; `resume(path)` takes them back with the same number of parts, on any number of nodes and replicas, and the run goes on with the steps it would have taken.
- Both keep each part's parameters and optimizer state on its node, step it there with an optimizer built from a recipe (`ml.cluster.sgd`, `adam`), and copy the new state to a backup node. A node lost during a step marks the attempt failed on every node, which wakes the parts waiting on it; the step runs again with the lost node's parts on their copies' nodes.

Sharded tensors (`on.mesh(nodes, perNode)`):

- `mesh.shard(t, axis)` splits a tensor across devices. Element-wise operations, `matmul`, `sum` and `gather` run where the shards are.
- Element types: `f32`, `f64`, `f16`, `bf16` and `Int`.
- `mesh.plan()` records a graph of operations and picks the shardings that move the fewest elements. `@AutoShard` does it for a whole function written as plain tensor code.
- Tensor-parallel layers need one collective. `PerDevice` tensors offer `reduceScatter`, `allGather`, `allReduce` and `broadcast`.
- Pipelines: `mesh.pipeline` and `mesh.layered` keep one layer per device and train with micro-batches, Adam or SGD, checkpoints, and replicas for data parallelism.
- Layers can be dense, convolutions or attention. Losses: mean squared, cross-entropy, mean absolute, Huber and binary cross-entropy.
- Compiled derivatives go through every operation ([27.8](27-performance.md#278-automatic-differentiation)).

Not yet:

- GPU devices, vendor collective libraries and RDMA.
- Automatic sharding for tensor code outside a plan or an `@AutoShard` function.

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

- **What the simulation covers, and what it does not.** Inside `test.cluster`, every node is a set of fibers on one deterministic scheduler, and everything the runtime does for them is simulated: the network, the clocks (each node's monotonic clock drifts within `maxDrift` by the seeded source, so lease bugs show up), timers, `test.disk` disks and the cluster runtime itself. The run is exactly reproducible as long as the code under test reaches the outside world only through these. A call that leaves the simulation (a real socket, a real file, a foreign library with its own threads, the wall clock through a foreign call) is a compile error inside a `test.cluster` block unless it goes through a declared stub (`net.stub(sql.connect) { ... }`), and one reached only at run time, through reflection or a plugin, fails the test with `left-simulation` and the call's stack, never a silently unrepeatable run. Real threads inside foreign code and real hardware timing are outside the model; `test.cluster(real = true)` runs the same test over real processes and loopback sockets, with fault injection but without replay.

**Status (2026-12-11).** The simulated cluster is in.

- `cluster.simulate(nodes, faults)` runs every node in one process over a network that loses, delays and reorders messages.
- `isolate`, `partition`, `heal`, `crash` and `restart` inject failures.
- Each node has a simulated disk: a crash drops unsynced data, and faults include read and write errors, a full disk and torn writes.
- Inside `deterministic(seed) { ... }`, a run replays exactly, and seconds of cluster time pass in milliseconds.
- Each node's clock drifts by its own rate, so leases and probes are tested under drift.

Not yet: `test.cluster` as the name of the whole, and the compile-time check on calls that leave the simulation.

## 29.12 WebAssembly and other targets

- Every native tier-1 target can be a full node. Nodes of different architectures and operating systems mix freely, since the wire format is canonical.
- `wasm32-wasi` builds can be full nodes where the host gives them sockets.
- `wasm32-web` builds join as **client nodes** over WebTransport or WebSocket through a gateway node: they can call `Remote` objects and use channels, but no task is placed on them, since a browser tab can leave at any time.
- The `freestanding` profile ([23.8](23-targets-and-execution.md#238-embedded-and-freestanding-programs)) has no cluster runtime.

## 29.13 Performance requirements

Targets, not measurements. They join the benchmark gates of [chapter 27](27-performance.md) as each is measured:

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

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
