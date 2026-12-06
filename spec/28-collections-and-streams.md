# 28. Collections and streams

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**. It defines how the standard collections are built, what each operation costs, and how data flows through pipelines: eager, lazy, concurrent, parallel, push-based and from I/O. [Chapter 17](17-standard-library.md#173-collections) lists the methods; this chapter is normative for their behaviour and cost. Every rule here serves the performance rule of [chapter 27](27-performance.md): pipelines are fused, and no pipeline allocates per element.

## 28.1 Principles

- **Value semantics everywhere.** Every standard collection is a value with copy-on-write storage. `let` makes it immutable and `var` makes it mutable, so there is no separate read-only or mutable family of types. Passing a collection to a function or storing it is O(1); a copy happens only when a shared buffer is about to change, and the compiler skips the check when it can prove the buffer is unique.
- **Flat storage.** Elements of value types are stored inline. A `List<Point>` is one contiguous buffer of points, with no per-element object and no boxing. Nullable value elements use spare bit patterns where the type has them.
- **Safe iteration.** A `for` loop iterates the collection as it was when the loop started. Changing the collection inside the loop is allowed and never invalidates the iteration.
- **Complexity is part of the contract.** The costs in 28.3 are guarantees. An implementation that is slower is a defect, and every method's documentation states its cost.
- **One type per need.** The table below is the whole set. A type is added only when no existing type meets a need with the stated cost.

## 28.2 Traits

| Trait | Provides | Implemented by |
|---|---|---|
| `Iterable<T>` | `iterator()`; every operation of [17.3](17-standard-library.md#173-collections) | Every collection, `Seq`, ranges, strings (by character) |
| `Collection<T>` | `count`, `isEmpty`, `contains` in the stated cost | Every finite collection |
| `Indexed<T>` | `[i]`, slices, `indices`, binary search on sorted data | `List`, `Array`, `Deque`, `PersistentList`, `Bytes` |
| `Keyed<K, V>` | `[k]` returning `V?`, `keys`, `values`, `entries`, `getOrPut` | `Map`, `SortedMap`, `PersistentMap`, `ConcurrentMap` |
| `Buildable<T>` | Building from elements, used by `collect(into = ...)` and literals | Every collection |

Functions take the weakest trait they need: `fun total(xs: Iterable<Money>)` accepts a list, a set, a range or a sequence.

## 28.3 The collections

Costs are worst case unless marked amortized (am.) or average (avg.). *n* is the number of elements.

| Type | Built as | Index or lookup | Insert and remove | Iteration order |
|---|---|---|---|---|
| `List<T>` | Contiguous growable array; grows by 1.5x | O(1) | Push and pop at the end O(1) am.; elsewhere O(n) | Index |
| `Array<T, N>` | Fixed-size inline array | O(1) | Not resizable | Index |
| `SmallList<T, N>` | Up to `N` elements inline, then a heap array | O(1) | As `List` | Index |
| `Deque<T>` | Ring buffer | O(1) | Both ends O(1) am.; elsewhere O(n) | Index |
| `Map<K, V>` | Dense entry array plus an open-addressing index probed with SIMD | O(1) avg. | O(1) avg.; removal leaves a hole that compaction reclaims, O(1) am. | Insertion |
| `Set<T>` | As `Map` without values | O(1) avg. | O(1) avg. | Insertion |
| `SortedMap<K, V>`, `SortedSet<T>` | B-tree | O(log n) | O(log n) | Key order; range queries in O(log n + k) |
| `PriorityQueue<T>` | Binary heap, ordered by `Ord` or by a key | Top O(1) | Push and pop O(log n) | Unspecified |
| `MultiMap<K, V>` | `Map<K, List<V>>` with the empty lists removed automatically | O(1) avg. | O(1) avg. | Insertion |
| `BitSet` | Packed 64-bit words; set operations with SIMD | O(1) | O(1) | Ascending |
| `LinkedList<T>` | Doubly linked | O(n) | O(1) at a cursor; splicing O(1) | Link order |
| `Bytes` | Reference-counted immutable byte slice; slicing shares the buffer | O(1) | Immutable; `ByteBuffer` builds one | Index |
| `PersistentList<T>` | Relaxed radix-balanced tree, branching 32 | O(log₃₂ n) | Push, update, concatenate and split O(log₃₂ n) | Index |
| `PersistentMap<K, V>`, `PersistentSet<T>` | Compressed hash array mapped trie | O(log₃₂ n) | O(log₃₂ n) | Unspecified |
| `ConcurrentMap<K, V>` | Sharded hash map; lock-free reads | O(1) avg. | O(1) avg. | Unspecified |
| `ConcurrentQueue<T>` | Lock-free multi-producer, multi-consumer ring, bounded or unbounded | | O(1) | FIFO |

- **Why `Map` keeps insertion order.** Iteration over a dense entry array is as fast as over a list, and insertion order makes output, tests and serialized documents reproducible whatever the hash seed. One map type serves every use, so there is no separate ordered and unordered map.
- **Hashing.** `Hash` is derived by `@Derive` or `@Data`. The default hasher is fast and keyed with a random seed per process, so maps resist hash-flooding attacks from untrusted keys. `Map(hasher = h)` accepts another `Hasher`.
- **Capacity.** `List(capacity = n)`, `Map(capacity = n)`, `reserve(n)` and `shrinkToFit()` control allocation where the size is known.
- **Persistent collections.** `let` already makes a collection immutable, and copy-on-write makes copies free until a change. The persistent types are for the remaining case: many versions of a large collection that each change a little, such as undo history, snapshots shared between fibers or the state of an event-sourced aggregate. Each change shares almost all of its structure with the previous version.
- **Concurrent collections.** `ConcurrentMap` and `ConcurrentQueue`, in `sync`, are the only collections that may be changed by several fibers at once. Everything else is shared by value or inside a `shared class` ([chapter 11](11-concurrency.md)).
- **Literals.** `[1, 2, 3]` and `["a": 1]` build the type the context asks for ([chapter 1](01-lexical.md#15-literals)), including `Deque`, `SortedSet`, `PersistentList` and the other `Buildable` types.

## 28.4 Pipelines on collections

Operations on a collection are eager: `orders.filter { it.paid }.map { it.total }` returns a `List`. They are also fused. In a release build, a chain of operations on a collection compiles to one loop with no intermediate collection, when its lambdas have no side effect that another stage could observe, which is the case for nearly every pipeline. A chain whose lambdas do perform such effects runs stage by stage, in the order written, and `--explain` ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) lists it.

```kotlin dovy
let revenue = orders
    .filter { it.paid }
    .groupBy { it.customer }
    .mapValues { os -> os.sumOf { it.total } }        // one pass over orders, one Map built
```

Lambdas passed to collection operations are inlined, so there are no closure objects and no indirect calls. `sum`, `min`, `max` and other reductions over numbers are vectorized.

Results are collected with `toList`, `toSet`, `toMap`, `groupBy`, `partition`, `associate`, `join`, or `collect(into = T())` for any `Buildable` type.

## 28.5 Sequences: lazy, pull-based streams

`Seq<T>` is the single stream type for data produced on demand, whether it comes from memory, a computation, a file, a socket or a database. It is described in [chapter 8](08-control-flow.md#86-sequences-and-yield).

- **Lazy.** `list.lazy()`, `seq { ... }`, ranges and I/O sources produce a `Seq`. Nothing runs until a terminal operation (`for`, `toList`, `fold`, `first`, `count`, `forEach`) pulls elements.
- **Asynchronous with no second type.** A `Seq` may park on I/O. Because fibers have no function colouring ([chapter 11](11-concurrency.md)), the same `Seq`, `map` and `filter` serve in-memory data and network streams.
- **Backpressure by construction.** A producer runs only when its consumer asks for the next element, so a slow consumer can never be flooded and no buffer grows without bound.
- **Single pass and cleanup.** A `Seq` is consumed once. A source that holds a resource closes it when the consumer finishes, stops early with `break` or `take`, or fails.
- **No allocation per element.** A `seq` block is a state machine and `Seq` operators are specialized for their lambdas, so a pipeline costs one allocation at most when it is built, and none per element. A `Seq` is boxed only when it is stored or returned through `dyn`.

| Group | Operations |
|---|---|
| Everything in [17.3](17-standard-library.md#173-collections) | `map`, `filter`, `flatMap`, `zip`, `chunked`, `windowed`, `takeWhile`, `fold`, and the rest |
| Building | `seq { }`, `Seq.generate`, `Seq.iterate(seed) { }`, `Seq.of(...)`, `Seq.empty`, `repeat` |
| Combining | `concat`, `interleave`, `zip`, `scan`, `distinctUntilChanged` |
| Effects | `onEach`, `onEnd`, `onError` |

## 28.6 Concurrent stages

Some pipelines need several fibers: calling a service for each element, reading while writing, or combining sources that produce at their own pace. These operators start their fibers inside the consumer's scope ([structured concurrency](11-concurrency.md)), connect them with bounded buffers so backpressure still holds, and cancel them when the consumer stops.

```kotlin dovy
fun enrich(ids: Seq<Int>, api: CrmApi): Seq<Customer> =
    ids.buffer(256)
       .mapConcurrent(16) { api.customer(it)? }     // 16 requests in flight, results in input order
       .filter { it.active }
```

| Operation | Meaning |
|---|---|
| `buffer(n)` | Run the upstream in its own fiber, up to `n` elements ahead |
| `mapConcurrent(n) { }`, `mapUnordered(n) { }` | Apply a function with up to `n` calls in flight, keeping or relaxing order |
| `merge(other, ...)` | Elements of several sequences as they arrive |
| `combineLatest(other) { a, b -> }` | A new element whenever either source produces one |
| `batch(size, maxWait)` | Lists of up to `size` elements, emitted early after `maxWait` |
| `windowed(duration)` | Elements grouped by time |
| `throttle(d)`, `debounce(d)`, `sample(d)` | Rate control over time |
| `timeout(d)` | Fail with `Timeout` if no element arrives in time |
| `retry(policy)` | Restart a failed source, with the policies of [chapter 24](24-conveniences.md#247-caching-scheduling-and-resilience) |

A failure in any stage cancels the other stages and reaches the consumer as an `Err`, like any other `Result`.

## 28.7 Push-based streams: events, state and subscriptions

When producers push values to subscribers who did not ask for them, such as events, price ticks or UI state, two types cover the need. Both are read as a `Seq`, so every operator above applies.

```kotlin dovy
let prices = Broadcast<Tick>(buffer = 1024, overflow = DropOldest)
spawn { for t in feed.ticks() { prices.send(t) } }

let acme = prices.subscribe().filter { it.symbol == "ACME" }.throttle(100ms)
for t in acme {
    chart.update(t)
}

let user = Signal<User?>(null)                       // the latest value, and its changes
for u in user.changes() { render(u) }
```

- **`Broadcast<T>`** delivers every value to every current subscriber. Each subscriber has its own buffer and an overflow policy: `Wait` (the sender parks, which is backpressure), `DropOldest`, `DropNewest` or `Fail`.
- **`Signal<T>`** holds a current value. `changes()` yields the current value and then every change, skipping intermediate values a slow reader missed. Signals derived with `map` and `combine` update when their inputs change.
- **`@On` events** of [chapter 24](24-conveniences.md#249-events) are built on `Broadcast`.

## 28.8 Parallel pipelines

`collection.parallel()` returns a `ParSeq<T>` that splits the work across all cores with the work-stealing scheduler.

```kotlin dovy
let brightness = pixels.parallel()
    .map { luminance(it) }
    .average()
```

- Each chunk runs as one fused, vectorized loop. Chunks are sized from the element count and the cost observed, with `parallel(minChunk = n)` to override.
- Order is kept by default for `map`, `filter` and `toList`; `.unordered()` drops it where it is not needed.
- `reduce` and `fold` require an associative combining function, and the result is deterministic for a given chunking. Floating-point sums are therefore reproducible from run to run on the same machine.
- Lambdas must satisfy the sharing rules of [chapter 11](11-concurrency.md); a lambda that captures a mutable variable is a compile error.
- Parallel pipelines over tensors and on GPUs belong to [chapter 27](27-performance.md#276-tensors).

## 28.9 I/O streams

Every I/O source is a `Seq`, so files, sockets, HTTP bodies and query results use the same operators, with zero-copy `Bytes` chunks underneath.

```kotlin dovy
use input = fs.open("events.json.gz")?
use output = fs.create("errors.csv")?

input.chunks()                                    // Seq<Bytes>, no copies
    .gunzip()
    .pipe(json.decodeEach<Event>)                 // elements of a top-level array, one at a time
    .filter { it.level == Error }
    .pipe(csv.encode<Event>)
    .writeTo(output)?
```

| Source or sink | Stream form |
|---|---|
| `Reader`, `Writer` | `chunks(): Seq<Bytes>`, `lines(): Seq<String>`, `writeTo(writer)` |
| Codecs | `gunzip`, `gzip`, `zstd`, `decodeUtf8`, `encodeUtf8`; `Codec<A, B>` for your own, applied with `pipe` |
| Formats | `json.decodeEach<T>`, `json.encodeEach<T>` (JSON lines or arrays), `csv.decode<T>`, `csv.encode<T>` |
| HTTP | Request and response bodies as `Seq<Bytes>`; server-sent events from a `Seq<Event>`; WebSocket messages as a `Seq` plus `send` |
| SQL | `query` results as `Seq<T>` read from a server-side cursor, one batch at a time |
| Messaging | Channels ([chapter 11](11-concurrency.md#117-channels)) are `Seq`s; queue and log clients in packages expose the same form |

`pipe` applies any function from `Seq<A>` to `Seq<B>`, so codecs and user-defined stages compose like built-in operators.

## 28.10 Performance requirements

These join the targets of [chapter 27](27-performance.md#272-targets) and its benchmark gates.

| Metric | Target |
|---|---|
| `List` push, index and iteration; `Map` and `Set` lookup, insertion and iteration | Within 1.1x of the fastest widely used C++ and Rust implementations |
| A fused collection pipeline or `Seq` pipeline | Within 1.05x of the hand-written loop; no allocation per element |
| `parallel()` pipelines | At least 0.8x linear speed-up up to the number of cores, on work over 1 ms |
| Concurrent stages | Under 100 ns of overhead per element through a stage |
| I/O pipelines | Limited by the device or the network, not by the CPU, for compression and JSON decoding up to 1 GB/s per core |
