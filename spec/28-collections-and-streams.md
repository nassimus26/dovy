# 28. Collections and streams

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**. It defines how the standard collections are built, what each operation costs, and how data flows through pipelines: eager, lazy, concurrent, parallel, push-based and from I/O. [Chapter 17](17-standard-library.md#173-collections) lists the methods; this chapter is normative for their behaviour and cost. Every rule here serves the performance rule of [chapter 27](27-performance.md): pipelines are fused, and no pipeline allocates per element.

## 28.1 Principles

- **Value semantics everywhere.** Every plain collection is a value with copy-on-write storage; the thread-safe collections of [28.4](#284-thread-safe-collections) are shared objects instead. `let` makes it immutable and `var` makes it mutable, so there is no separate read-only or mutable family of types. Passing a collection to a function or storing it is O(1); a copy happens only when a shared buffer is about to change, and the compiler skips the check when it can prove the buffer is unique.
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
| `Keyed<K, V>` | `[k]` returning `V?`, `keys`, `values`, `entries`, `getOrPut` | `Map`, `SortedMap`, `PersistentMap`, `ConcurrentMap`, `ConcurrentSortedMap` |
| `Buildable<T>` | Building from elements, used by `collect(into = ...)` and literals | Every collection |

Functions take the weakest trait they need: `fun total(xs: some Iterable<Money>)` accepts a list, a set, a range or a sequence, with static dispatch and no box ([2.14](02-types.md#214-traits)).

## 28.3 The collections

Costs are worst case unless marked amortized (am.) or average (avg.). *n* is the number of elements. They are the costs on a buffer with one holder. The first mutation after a copy or a snapshot was taken, while that copy is still alive, copies the buffer first and costs O(n) once; the following mutations are at the listed cost again.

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
| `RecencyMap<K, V>` | As `Map`, with each entry also on an intrusive doubly linked recency list | O(1) avg.; a read moves the entry to the newest end | O(1) avg.; with `capacity = n`, inserting past `n` evicts the least recently used entry and calls `onEvict` | Least to most recently used |
| `EnumMap<E, V>`, `EnumSet<E>` | An array indexed by the variant's tag; a set is one or a few 64-bit words | O(1), no hashing | O(1) | Variant order |
| `IdentityMap<K, V>`, `IdentitySet<T>` | As `Map`, hashing and comparing class instances by identity (`===`), not `Eq` | O(1) avg. | O(1) avg. | Insertion |
| `WeakMap<K, V>` | As `IdentityMap`, holding its keys weakly ([10.5](10-memory.md#105-cycles)); an entry goes when its key is freed | O(1) avg. | O(1) avg.; dead entries are removed when the key's count reaches zero | Insertion |
| `BiMap<K, V>` | Two `Map`s kept in step; `inverse` is a view with no copy | O(1) avg. both ways | O(1) avg.; putting a value already present is an error unless `forcePut` | Insertion |
| `MultiSet<T>` | `Map<T, Int>` of counts, with the zero counts removed | `count(x)` O(1) avg. | `add(x, n)`, `remove(x, n)` O(1) avg. | Insertion of each distinct element |
| `SortedMultiSet<T>`, `SortedMultiMap<K, V>` | B-tree of counts or of lists | O(log n) | O(log n) | Key order |
| `Table<R, C, V>` | `Map<R, Map<C, V>>` with a column index kept in step | `[r, c]` O(1) avg.; `row(r)`, `column(c)` views O(1) | O(1) avg. | Insertion of rows, then of columns |
| `RangeMap<K, V>`, `RangeSet<K>` | B-tree of disjoint ranges, merged on insertion | `get(k)`, `contains(k)` O(log n) | O(log n + k) for the k ranges merged or split | Ascending |
| `Trie<V>` | Compressed radix tree over the bytes of `String` keys | O(key length) | O(key length) | Key order; `withPrefix(p)` O(p + k) |
| `BloomFilter<T>`, `CountMinSketch<T>`, `HyperLogLog<T>` | Bit arrays and counters sized from the wanted error rate | O(k hashes) | O(k hashes) | None: they answer questions, not iteration |

- **Why `Map` keeps insertion order.** Iteration over a dense entry array is as fast as over a list, and insertion order makes output, tests and serialized documents reproducible whatever the hash seed. One map type serves every use, so there is no separate ordered and unordered map: `Map` and `Set` are what Java calls `LinkedHashMap` and `LinkedHashSet`, at the cost of a plain hash map. `RecencyMap` is the access-ordered `LinkedHashMap`, and with `capacity` it is an LRU cache with no subclass to write.
- **Navigating sorted collections.** `SortedMap` and `SortedSet` have Java's `NavigableMap` operations: `first`, `last`, `floor`, `ceiling`, `lower`, `higher`, `pollFirst`, `pollLast`, the views `range(a..<b)`, `headMap(k)`, `tailMap(k)` and `descending()`, which share the tree and cost O(1) to make, and `rank(k)` and `[i]` by position in O(log n), since each B-tree node counts its elements. The order is `Ord` by default, or given: `SortedMap<String, V>(order = { a, b -> a.lowercase().compareTo(b.lowercase()) })`, or `SortedSet(by = { it.priority })`.
- **Read-only views are not needed.** A collection is a value: returning a field's list gives the caller a snapshot that copy-on-write makes free, and the caller's changes never reach the object. So there is no `Collections.unmodifiableList`, and no exception for writing to one. `pub(read)` on a field (chapter 6) lets others read it while only the type changes it.
- **Caches bounded by memory.** `Cache<K, V>(maxBytes = 64.mb)` evicts the least recently used entries when its entries' sizes pass the bound, and gives memory back to a `memory.Budget` (17.10) under pressure; it is the use Java makes of `SoftReference`, with a size that can be planned.
- **Hashing.** `Hash` is derived by `@Derive` or `@Data`. The default hasher is fast and keyed with a random seed per process, so maps resist hash-flooding attacks from untrusted keys. `Map(hasher = h)` accepts another `Hasher`.
- **Capacity.** `List(capacity = n)`, `Map(capacity = n)`, `reserve(n)` and `shrinkToFit()` control allocation where the size is known.
- **Persistent collections.** `let` already makes a collection immutable, and copy-on-write makes copies free until a change. The persistent types are for the remaining case: many versions of a large collection that each change a little, such as undo history, snapshots shared between fibers or the state of an event-sourced aggregate. Each change shares almost all of its structure with the previous version.
- **Plain and thread-safe collections.** Every type in this table is a plain collection: a value, changed by one fiber at a time and shared between fibers as a snapshot, which copy-on-write makes free. A collection that several fibers or threads change at once, without a lock around it, is one of the thread-safe collections of [28.4](#284-thread-safe-collections).
- **From Java.** `ArrayList` is `List`; `LinkedHashMap` and `LinkedHashSet` are `Map` and `Set`; `HashMap` and `HashSet` are also `Map` and `Set`, whose order is a bonus; `LinkedHashMap(accessOrder = true)` is `RecencyMap`; `TreeMap` and `TreeSet` are `SortedMap` and `SortedSet`; `ArrayDeque` and `Stack` are `Deque`; `PriorityQueue` is `PriorityQueue`; `EnumMap`, `EnumSet`, `IdentityHashMap` and `WeakHashMap` are `EnumMap`, `EnumSet`, `IdentityMap` and `WeakMap`; `BitSet` is `BitSet`; `ConcurrentHashMap`, `ConcurrentSkipListMap`, `CopyOnWriteArrayList`, `ConcurrentLinkedQueue` and `ArrayBlockingQueue` are in 28.4; Guava's `Multimap`, `Multiset`, `BiMap`, `Table`, `RangeMap`, `RangeSet`, `BloomFilter` and `ImmutableList` are `MultiMap`, `MultiSet`, `BiMap`, `Table`, `RangeMap`, `RangeSet`, `BloomFilter` and a `let` list. `dovy migrate` maps each one ([16](16-migration.md)).
- **Literals.** `[1, 2, 3]` and `["a": 1]` build the type the context asks for ([chapter 1](01-lexical.md#15-literals)), including `Deque`, `SortedSet`, `PersistentList` and the other `Buildable` types.

## 28.4 Thread-safe collections

The standard library has two families of collections. The plain collections of 28.3 are values: one fiber changes a collection at a time, and other fibers receive snapshots. The thread-safe collections, in `sync`, are shared objects that any number of fibers and platform threads change at the same time with no lock around them. Both families implement the same traits ([28.2](#282-traits)), so code that only reads takes either.

```kotlin dovy
import sync.{ConcurrentMap, CopyOnWriteList}

shared class Sessions {
    let byToken = ConcurrentMap<Token, Session>()
    let listeners = CopyOnWriteList<any Listener>()

    pub fun open(user: User): Session {
        let session = byToken.getOrPut(Token.random()) { Session(user) }      // atomic per key
        for l in listeners { l.opened(session) }                              // reads a snapshot, never locks
        return session
    }

    pub fun close(token: Token) {
        let session = byToken.remove(token) ?? return     // atomic: one caller gets it
        for l in listeners { l.closed(session) }
    }
}
```

### Guarantees

Each operation states its progress guarantee in these exact terms:

| Term | Meaning |
|---|---|
| Wait-free | Every call finishes in a bounded number of its own steps, whatever other fibers do |
| Lock-free | Some call always finishes; a call can retry only because another one succeeded. No lock is taken, so a fiber that is suspended or descheduled never holds others up |
| Fine-grained locking | A short internal lock on a small part of the structure (one bin, one end). It is held for a constant number of steps, never by readers, and never across a call to user code except the function given to `getOrPut`, `compute` or `merge`, and then only for that one bin (below) |

Rules that hold for the whole family:

- **Linearizable.** Every single-element operation (`get`, `put`, `remove`, `push`, `pop`, `compareAndSet`) takes effect at one instant between its call and its return. Compound operations on one key (`getOrPut`, `putIfAbsent`, `replace(k, old, new)`, `compute`, `merge`) are atomic. Bulk operations (`putAll`, `clear`, `removeIf`) are not atomic as a whole; each element they touch is.
- **Readers never wait.** Reading operations take no lock and are lock-free or wait-free, as the table says.
- **Weakly consistent iteration.** Iterating never fails and never blocks writers. It sees every element present for the whole iteration exactly once and may or may not see changes made during it. For an exact picture, copy-on-write collections iterate a snapshot, and `snapshot()` on the others returns a plain collection.
- **Safe memory reclamation.** Removed nodes are freed through epoch-based reclamation in the runtime, so a lock-free reader never touches freed memory and never pays for a reference count per step. Elements themselves are reference counted as everywhere else ([chapter 10](10-memory.md)).
- **Sharing.** Elements must be shareable between fibers ([chapter 11](11-concurrency.md)): values, immutable data or `shared class` instances. The compiler rejects anything else.
- **Lambdas run once.** The function given to `getOrPut`, `compute` or `merge` runs at most once per call, while that key's bin is held. The bin lock is a fiber lock, not a spin lock: if the function parks, for I/O or a channel, only writers to that one bin park behind it; readers and every other bin go on. Using the same collection from inside the function fails, like a deadlock, rather than hanging. If the function fails or its fiber is cancelled, nothing is stored and the bin is released. Keep the function short: a slow one only delays writers of its bin, but `getOrPut` on a hot key serializes them.
- **`count`** is exact when no change is in progress and otherwise a value the collection had at some instant during the call. It costs O(number of cores) on the striped counter.
- **Every target.** On single-threaded WebAssembly the same types compile to their plain counterparts plus the same API; with WebAssembly threads they use its atomic instructions.

### The types

| Type | Built as | Read | Write | Iteration order |
|---|---|---|---|---|
| `ConcurrentMap<K, V>` | Open hash table of bins; an empty bin is filled with one compare-and-swap; a non-empty bin is changed under that bin's own lock; resizing is incremental, and fibers that meet a moved bin help move the rest | `get`, `contains`: O(1) avg., lock-free, no writes to shared memory | `put`, `remove`, `getOrPut`, `compute`: O(1) avg.; lock-free into an empty bin, otherwise fine-grained locking on one bin | Unspecified |
| `ConcurrentSet<T>` | `ConcurrentMap` without values | As `ConcurrentMap` | As `ConcurrentMap` | Unspecified |
| `ConcurrentSortedMap<K, V>`, `ConcurrentSortedSet<T>` | Lock-free skip list with marked links for deletion | `get`, `floor`, `ceiling`, `first`, `last`: O(log n) expected, lock-free | `put`, `remove`, `pollFirst`, `pollLast`: O(log n) expected, lock-free | Key order; range iteration in O(log n + k) |
| `CopyOnWriteList<T>` | An atomic reference to an immutable `List`; a write copies it and publishes the copy | `[i]`, iteration, `count`: O(1) per element, wait-free, over a snapshot | `add`, `set`, `remove`: O(n); writers take turns on one writer lock, readers never wait | Index |
| `CopyOnWriteSet<T>` | An atomic reference to an immutable `Set` | `contains`: O(1) avg., wait-free | `add`, `remove`: O(n); as `CopyOnWriteList` | Insertion |
| `ConcurrentQueue<T>` | Unbounded multi-producer, multi-consumer queue of linked array segments; each end claims a slot with fetch-and-add | | `push`, `pop`: O(1), lock-free | FIFO |
| `ConcurrentQueue<T>(capacity = n)` | Bounded multi-producer, multi-consumer ring with a sequence number per slot; `push` returns `false` when full | | `push`, `pop`: O(1), lock-free | FIFO |
| `SpscQueue<T>(capacity = n)` | Bounded ring for one producer and one consumer | | `push`, `pop`: O(1), wait-free | FIFO |
| `ConcurrentDeque<T>` | Lock-free doubly linked deque; both ends changed with compare-and-swap on node links | `first`, `last`: O(1), lock-free | Push and pop at both ends: O(1), lock-free | Front to back |
| `WorkStealingDeque<T>` | Growable ring; the owning fiber pushes and pops at the bottom, other fibers steal from the top (the scheduler's own run queue) | | Owner `push`: O(1) am., wait-free; owner `pop`: O(1), lock-free; `steal`: O(1), lock-free | Owner LIFO, thieves FIFO |
| `ConcurrentPriorityQueue<T>` | `ConcurrentSortedMap` keyed by priority and arrival | `peek`: O(1), lock-free | `push`, `pop`: O(log n) expected, lock-free | Priority |

`Channel<T>` ([11.7](11-concurrency.md#117-channels)) is the blocking queue: a consumer parks until an element arrives and a producer parks when it is full. The queues above never park; `pop` returns `null` when empty.

### Atomics

| Type | Operations | Progress |
|---|---|---|
| `Atomic<T>` for `Bool`, `Char` and every integer type | `load`, `store`, `swap`, `compareAndSet`, `add`, `sub`, `and`, `or`, `xor`, `max`, `min` | Wait-free where the processor has one instruction for it (x86-64, Armv8.1 and later); lock-free otherwise, as a load-linked/store-conditional loop |
| `Atomic<T>` for `f32` and `f64` | `load`, `store`, `swap`, `compareAndSet` on the bits; `add` | `load`, `store`, `swap`: wait-free. `compareAndSet` compares bits, so `-0.0` and `0.0` differ and a NaN equals itself; `add`: lock-free |
| `Atomic<T>` for a class reference or any immutable value | `load`, `store`, `swap`, `compareAndSet` (by identity for classes, by `Eq` for values), `update { }` | `load`: wait-free; the rest lock-free. A value wider than one machine word is published as a reference to an immutable copy |
| `AtomicArray<T>` | The operations of `Atomic<T>` on each element | As `Atomic<T>` |
| `Counter` | `add`, `increment`, `sum`, `reset` | `add`: wait-free, on a stripe per core; `sum`: O(number of cores) |
| `SeqLock<T>` for a `value` type of fixed size | `read` (a copy), `write`, `update { }` | `read`: lock-free, never writes to shared memory; it copies the value and retries if a writer was active, so a torn copy is never returned. Writers take turns on one lock. For small, read-mostly state such as index page headers and routing tables |

`update { old -> new }` retries its function until its compare-and-swap succeeds, so the function must have no effects other than its result. Every operation is sequentially consistent by default. `load(order = Acquire)`, `store(v, order = Release)`, `Relaxed` and `AcqRel` are available where profiling shows that the default costs too much; the compiler checks that the order is valid for the operation.

## 28.5 Pipelines on collections

Operations on a collection are eager: `orders.filter { it.paid }.map { it.total }` returns a `List`. They are also fused. In a release build, a chain of operations on a collection compiles to one loop with no intermediate collection, when its lambdas have no side effect that another stage could observe, which is the case for nearly every pipeline. A chain whose lambdas do perform such effects runs stage by stage, in the order written, and `--explain` ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) lists it.

```kotlin dovy
let revenue = orders
    .filter { it.paid }
    .groupBy { it.customer }
    .mapValues { os -> os.sumOf { it.total } }        // one pass over orders, one Map built
```

Lambdas passed to collection operations are inlined, so there are no closure objects and no indirect calls. `sum`, `min`, `max` and other reductions over numbers are vectorized.

Results are collected with `toList`, `toSet`, `toMap`, `groupBy`, `partition`, `associate`, `join`, or `collect(into = T())` for any `Buildable` type.

## 28.6 Sequences: lazy, pull-based streams

`Seq<T>` is the single stream type for data produced on demand, whether it comes from memory, a computation, a file, a socket or a database. It is described in [chapter 8](08-control-flow.md#86-sequences-and-yield).

- **Errors in the type.** `Seq<T, E = Never>`. A sequence that cannot fail is a `Seq<T>`, unchanged. A `seq` block or a stage lambda that uses `?` on a `Result<_, E>` makes the sequence a `Seq<T, E>`; errors of several stages convert into one type with `From`, as `?` does. Its iterator's `next()` returns `Result<T?, E>`. A failure ends the sequence after closing its sources.
- **Consuming a fallible sequence.** Terminal operations return `Result<_, E>` when `E` is not `Never`: `s.toList()?`, `s.fold(0) { ... }?`, `s.writeTo(out)?`. Postfix `?` on a `Seq<T, E>` gives a `Seq<T>` that, on a failure, leaves the enclosing function with the `Err`, so a loop reads `for row in rows? { ... }`. Cancellation is not an error of the sequence: it unwinds the consumer's fiber ([chapter 11](11-concurrency.md)).
- **Lazy.** `list.lazy()`, `seq { ... }`, ranges and I/O sources produce a `Seq`. Nothing runs until a terminal operation (`for`, `toList`, `fold`, `first`, `countAll`, `forEach`) pulls elements.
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

## 28.7 Concurrent stages

Some pipelines need several fibers: calling a service for each element, reading while writing, or combining sources that produce at their own pace. These operators start their fibers inside the consumer's scope ([structured concurrency](11-concurrency.md)), connect them with bounded buffers so backpressure still holds, and cancel them when the consumer stops.

```kotlin dovy
fun enrich(ids: Seq<Int>, api: CrmApi): Seq<Customer, CrmError> =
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

A failure in any stage cancels the other stages and reaches the consumer as an `Err` of the sequence's error type (28.6). `mapConcurrent(n) { f }` with `f` failing with `E` gives a `Seq<U, E>`; `retry(policy)` keeps the error type and gives up with the last error; `timeout(d)` adds `Timeout` to it.

## 28.8 Push-based streams: events, state and subscriptions

When producers push values to subscribers who did not ask for them, such as events, price ticks or UI state, two types cover the need. Both are read as a `Seq`, so every operator above applies.

```kotlin dovy
let prices = Broadcast<Tick>(buffer = 1024, overflow = DropOldest)
scope.spawn { for t in feed.ticks() { prices.send(t) } }    // `scope` owns the task (11.3)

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

## 28.9 Parallel pipelines

`collection.parallel()` returns a `ParSeq<T>` that splits the work across all cores with the work-stealing scheduler.

```kotlin dovy
let brightness = pixels.parallel()
    .map { luminance(it) }
    .average()
```

- Each chunk runs as one fused, vectorized loop. The work is split by a tree that depends only on the element count and `minChunk` (default 1024 elements, `parallel(minChunk = n)` to override): a range is halved until a half is at most `minChunk`. The cost observed and the number of cores decide which worker runs each leaf and whether neighbouring leaves run as one loop, never where the leaves are cut or how their results combine.
- Order is kept by default for `map`, `filter` and `toList`; `.unordered()` drops it where it is not needed.
- `reduce` and `fold` require an associative combining function, and results are combined in the order of that tree. A floating-point `sum`, `average` or `reduce` therefore gives the same bits on every run, on any number of cores and on every machine, for the same input and `minChunk`. It may differ from the sequential sum, which adds left to right; within a leaf the vectorized loop uses a fixed lane count of 8 accumulators so the target's vector width does not change the result either. `.unordered()` gives up this guarantee.
- Lambdas must satisfy the sharing rules of [chapter 11](11-concurrency.md); a lambda that captures a mutable variable is a compile error.
- Parallel pipelines over tensors and on GPUs belong to [chapter 27](27-performance.md#276-tensors).

## 28.10 I/O streams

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

## 28.11 Performance requirements

These join the targets of [chapter 27](27-performance.md#272-targets) and its benchmark gates.

| Metric | Target |
|---|---|
| `List` push, index and iteration; `Map` and `Set` lookup, insertion and iteration | Within 1.1x of the fastest widely used C++ and Rust implementations |
| A fused collection pipeline or `Seq` pipeline | Within 1.05x of the hand-written loop; no allocation per element |
| `parallel()` pipelines | At least 0.8x linear speed-up up to the number of cores, on work over 1 ms |
| Concurrent stages | Under 100 ns of overhead per element through a stage |
| `ConcurrentMap` `get` with no contention | Within 1.3x of a plain `Map` lookup |
| `ConcurrentMap` reads under contention | At least 0.8x linear speed-up up to the number of cores, with up to 10% of operations writing |
| `ConcurrentQueue`, `ConcurrentSortedMap`, `Atomic` | Within 1.1x of the fastest widely used C++ and Rust implementations of the same algorithm, uncontended and with one fiber per core |
| I/O pipelines | Limited by the device or the network, not by the CPU, for compression and JSON decoding up to 1 GB/s per core |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
