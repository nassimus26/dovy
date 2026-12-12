# Thread-safe collections

The plain collections (`List`, `Map`, `Set` and the rest) are values: a fiber changes its own copy, and another fiber that receives it gets a snapshot. That is enough for most programs, and it is why a data race cannot compile. When many fibers must change **one** collection at the same time, the `sync` package has thread-safe collections: shared objects that any number of fibers and threads change at once, without a lock around them.

This page explains when to use them, what each one guarantees, what it costs, and how to use it, with complete programs. Every program on this page is part of the compiler's test suite and prints what is shown under it. The full algorithms are in [chapter 28.4 of the specification](https://github.com/nassimus26/dovy/blob/main/spec/28-collections-and-streams.md#284-thread-safe-collections). They implement the same traits as the plain collections (`MutableKeyed`, `Queue`, ...): the [collections guide](04-collections.md) shows the whole tree.

## Do you need one?

| Situation | Use |
|---|---|
| One fiber builds a result, others read it afterwards | A plain collection: pass it, or return it from a task |
| A few fields that change together under one rule | A `shared class` holding plain collections: its methods hold its lock |
| A map or set that many fibers read and write all the time (caches, sessions, indexes) | `ConcurrentMap`, `ConcurrentSet` |
| The same, kept in key order, with range queries | `ConcurrentSortedMap`, `ConcurrentSortedSet` |
| Read on every request, changed rarely (listeners, routing tables, feature flags) | `CopyOnWriteList`, `CopyOnWriteSet`, `SeqLock` |
| A queue between producers and consumers that wait | `Channel` (see [Producers and consumers](21-producer-consumer.md)) |
| A queue that never makes anyone wait | `ConcurrentQueue`, `SpscQueue`, `ConcurrentDeque`, `ConcurrentPriorityQueue`, `WorkStealingDeque` |
| Counters, flags, maxima, a reference swapped whole | `Counter`, `Atomic<T>`, `AtomicArray<T>` |

A `shared class` is simpler to reason about when several fields must change together, because one method sees and changes all of them atomically. A thread-safe collection is faster when many fibers touch different keys, because they do not wait for each other.

## Guarantees shared by the whole family

- **Each operation is atomic.** `get`, `put`, `remove`, `push`, `pop` and `compareAndSet` take effect at one instant. The compound operations on one key, `getOrPut`, `putIfAbsent`, `compute` and `merge`, are atomic too: two fibers merging into the same key both count.
- **Sequences of operations are not.** `if map.get(k) == null { map.set(k, v) }` can lose a race; `putIfAbsent(k, v)` cannot. Use the compound operation, or a `shared class` method.
- **Readers never wait.** Reading takes no lock: `get` on a map, `read` on a `SeqLock`, iterating a copy-on-write list.
- **Iteration is weakly consistent.** It never fails and never blocks writers. It sees every element present for the whole iteration once, and may or may not see changes made during it. `snapshot()` gives a plain collection when you need an exact picture.
- **Memory is reclaimed safely.** Removed nodes are freed through epoch-based reclamation in the runtime, so a reader never touches freed memory.
- **Elements must be shareable**: values, strings, numbers, immutable data, or `shared class` instances. The compiler rejects a plain `class` instance.
- **The functions given to `getOrPut`, `compute` and `merge` run at most once per call**, while that key's bin is held. Keep them short: other writers of the same bin wait for them.

The progress terms used below:

| Term | Meaning |
|---|---|
| Wait-free | Every call finishes in a bounded number of its own steps, whatever the other fibers do |
| Lock-free | Some call always finishes; a call retries only because another one succeeded. No lock is taken, so a fiber descheduled in the middle holds nobody up |
| Optimistic | A read takes no lock and retries if a write overlapped it |
| Fine-grained locking | A short internal lock on one small part (one bin of a map), never taken by readers |

## Concurrent maps and sets

`ConcurrentMap<K, V>` is a hash table of bins. Reads take no lock and write nothing to shared memory. An empty bin is filled with one compare-and-swap; a non-empty bin is changed under that bin's own lock, so writers of different keys rarely meet. `ConcurrentSet<T>` is the same table without values.

```kotlin dovy
import sync.{ConcurrentMap, ConcurrentSet, Counter}

fun main() {
    let lines = [
        "the cat sat on the mat",
        "the dog sat on the log",
        "a cat and a dog",
        "the end",
    ]
    let counts = ConcurrentMap<String, Int>()
    let seen = ConcurrentSet<String>()
    let words = Counter()
    // Each line on its own fiber; all of them write the same map.
    let done = lines.parMap { line ->
        for w in line.split(" ") {
            _ = counts.merge(w, 1) { a, b -> a + b }
            _ = seen.add(w)
            words.increment()
        }
        line.split(" ").count
    }
    print("words ${words.sum()} ${done}")
    print("distinct ${seen.count}")
    print("the ${counts.get("the") ?? 0}, cat ${counts.get("cat") ?? 0}")
    let top = counts.snapshot().entries.sortedBy { it.0 }.sortedBy { -it.1 }.take(4)
    print(top)
    // getOrPut runs `make` at most once per key, even when fibers race.
    let made = Counter()
    let cache = ConcurrentMap<Int, String>()
    let all = [1, 2, 1, 2, 1, 3].parMap { k ->
        cache.getOrPut(k) {
            made.increment()
            "value $k"
        }
    }
    print("${all} made ${made.sum()}")
    _ = cache.compute(3) { old -> null }
    print("${cache.containsKey(3)} ${cache.count}")
}
```

```text
words 19 [6, 6, 5, 2]
distinct 10
the 5, cat 2
[(the, 5), (a, 2), (cat, 2), (dog, 2)]
[value 1, value 2, value 1, value 2, value 1, value 3] made 3
false 2
```

| `ConcurrentMap<K, V>` | Does |
|---|---|
| `get(k)`, `getOrDefault(k, d)`, `containsKey(k)` | Read, lock-free |
| `set(k, v)`, `put(k, v)` | Store; `put` gives the previous value |
| `putIfAbsent(k, v)` | Store only when absent; gives the value that was there, or `null` |
| `getOrPut(k) { make }` | The value, or `make()` stored and returned; two fibers asking for the same key get the same value |
| `merge(k, v) { old, new -> }` | `v` when absent, otherwise the combination; gives the value stored |
| `compute(k) { old -> new }` | Replaces the value; a `null` result removes the key |
| `replace(k, v)`, `remove(k)`, `removeIf { k, v -> }` | Change or remove; `removeIf` is atomic per entry, not as a whole |
| `count`, `isEmpty` | Exact when no change is in progress |
| `snapshot()`, `keys`, `values`, `entries`, `for (k, v) in map` | A plain copy, or weakly consistent iteration |

`ConcurrentSet<T>` has `add` (gives `true` when the element was new), `remove`, `contains`, `count`, `snapshot()` and iteration.

**Costs.** O(1) on average for every operation. Throughput grows with the number of cores as long as fibers touch different keys; a single hot key serializes its writers on its bin. `count` reads a striped counter, O(number of cores).

## Sorted maps and sets, and the priority queue

`ConcurrentSortedMap<K, V>` and `ConcurrentSortedSet<T>` are lock-free skip lists, in key order, with the navigation of `SortedMap`: `first`, `last`, `floor`, `ceiling`, `lower`, `higher`, `pollFirst`, `pollLast` and `range(start, end)` (start included, end excluded), which costs O(log n + k) for the k entries it returns. `ConcurrentPriorityQueue<T>` is built on the same skip list, smallest first, and equal elements leave in the order they came. All three use the element type's `Ord` unless given another order: `ConcurrentSortedMap<Int, V>(order = { a, b -> b - a })`, `ConcurrentPriorityQueue<T>(priority = ...)`, or `by(key)`, as in `ConcurrentSortedSet<String>.by { it.lower() }`. The order is a shared function, called from many threads at once, and must not change.

```kotlin dovy
import sync.{ConcurrentSortedMap, ConcurrentPriorityQueue, CopyOnWriteList, ConcurrentDeque}

value Job(priority: Int, name: String) : Ord {
    override fun compare(other: Job): Int = priority.compare(other.priority)
}

fun main() {
    // Prices by time, written from several fibers, read in order.
    let prices = ConcurrentSortedMap<Int, Int>()
    let feeds = [0, 1, 2]
    _ = feeds.parMap { f ->
        for i in 0..<4 {
            prices.set(i * 3 + f, 100 + i * 3 + f)
        }
        f
    }
    print("${prices.count} first ${prices.first} last ${prices.lastKey}")
    print("floor(7) ${prices.floor(7)} higher(7) ${prices.higher(7)}")
    print("range ${prices.range(3, 6)}")
    print("oldest ${prices.pollFirst()} then ${prices.firstKey}")

    // Smallest first; equal priorities leave in the order they came.
    let jobs = ConcurrentPriorityQueue<Job>()
    jobs.push(Job(3, "report"))
    jobs.push(Job(1, "alert"))
    jobs.push(Job(2, "email"))
    jobs.push(Job(1, "page"))
    var order: List<String> = []
    while true {
        let j = jobs.pop() ?? break
        order.add(j.name)
    }
    print(order)

    // Listeners: read on every event, changed rarely.
    let listeners = CopyOnWriteList<String>()
    listeners.add("log")
    listeners.add("metrics")
    for l in listeners {
        listeners.add("audit")
        print("notify $l")
    }
    print(listeners.snapshot())

    let deque = ConcurrentDeque<Int>()
    deque.addLast(2)
    deque.addFirst(1)
    deque.addLast(3)
    print("${deque.removeFirst()} ${deque.removeLast()} ${deque.snapshot()}")
}
```

```text
12 first (0, 100) last 11
floor(7) (7, 107) higher(7) (8, 108)
range [3: 103, 4: 104, 5: 105]
oldest (0, 100) then 1
[alert, page, email, report]
notify log
notify metrics
[log, metrics, audit, audit]
1 3 [2]
```

`CopyOnWriteList` iterates a snapshot: the loop above added two elements while it ran, and saw neither. That is what makes it safe for listener lists, where a listener may register another while being notified.

**Costs.** Sorted collections: O(log n) expected for every operation, lock-free, iteration in key order. Copy-on-write collections: reads and iteration are wait-free and O(1) per element; every write copies the whole collection, O(n), and writers take turns. Use them only when reads far outnumber writes. `ConcurrentDeque`: O(1) at both ends, lock-free.

## Atomics, counters and the sequence lock

| Type | For | Operations |
|---|---|---|
| `Counter` | Totals that many fibers add to: requests, bytes, errors | `add`, `increment`, `decrement`, `sum`, `reset`; `add` is wait-free on a stripe per core, `sum` reads the stripes |
| `Atomic<T>` | One value read and replaced as a whole: a flag, a maximum, a configuration | `load`, `store`, `swap`, `update { }`, `getAndUpdate { }`; `compareAndSet` for `Eq` types; `add`, `sub`, `increment`, `decrement`, `getAndAdd`, `max`, `min` for `Int` |
| `AtomicArray<T>` | A fixed number of slots updated independently: histogram buckets, per-shard state | `load(i)`, `store(i, v)`, `swap(i, v)`, `update(i) { }`, `snapshot()`, `count` |
| `SeqLock<T>` | A small value read on every request and written rarely: a routing table, an index header | `read` (a copy, never torn, never waits), `write`, `update { }`, `version` |

The `Int` helpers of `Atomic` and `compareAndSet` are extension functions: import them with `import sync.*`.

`WorkStealingDeque<T>` belongs here too: it is the structure the scheduler itself uses for fork-join work. Its owner pushes and pops at the bottom (last in, first out, which keeps the owner's data hot in cache), and other fibers `steal` from the top (first in, first out, which takes the oldest, usually largest, piece of work).

```kotlin dovy
import sync.*

value Route(version: Int, target: String)

fun main() {
    let requests = Counter()
    let peak = Atomic<Int>(0)
    let inFlight = Atomic<Int>(0)
    let buckets = AtomicArray<Int>(4, 0)
    var ids: List<Int> = []
    for i in 0..<400 {
        ids.add(i)
    }
    _ = ids.parMap(limit = 8) { i ->
        let now = inFlight.increment()
        _ = peak.max(now)
        requests.increment()
        _ = buckets.update(i % 4) { it + 1 }
        _ = inFlight.decrement()
        i
    }
    print("requests ${requests.sum()} in flight ${inFlight.load()}")
    print("peak at most 8: ${peak.load() <= 8}")
    print("buckets ${buckets.snapshot()}")
    print("cas ${peak.compareAndSet(-1, 0)} swap ${inFlight.swap(5)} now ${inFlight.load()}")

    // Many readers, a rare writer: a read never waits and never sees half a write.
    let route = SeqLock<Route>(Route(1, "blue"))
    let reader = async {
        var reads = 0
        for i in 0..<1000 {
            let r = route.read()
            if r.target == "blue" or r.target == "green" {
                reads += 1
            }
        }
        reads
    }
    _ = route.update { r -> Route(r.version + 1, "green") }
    print("reads ${await reader} route ${route.read()} version ${route.version}")

    // One owner pushes and pops at the bottom; thieves steal from the top.
    let work = WorkStealingDeque<Int>()
    for i in 1..6 {
        work.push(i)
    }
    let thief = async {
        var stolen: List<Int> = []
        for k in 0..<2 {
            let x = work.steal() ?? break
            stolen.add(x)
        }
        stolen
    }
    let stolen = await thief
    print("stolen $stolen, owner pops ${work.pop()} ${work.pop()}, left ${work.count}")
}
```

```text
requests 400 in flight 0
peak at most 8: true
buckets [100, 100, 100, 100]
cas false swap 0 now 5
reads 1000 route Route(version=2, target=green) version 1
stolen [1, 2], owner pops 6 5, left 2
```

`update { }` retries its function until its compare-and-swap succeeds, so the function must compute the new value and do nothing else. A `Counter` is much cheaper than an `Atomic<Int>` when many fibers add at once, because each core adds to its own stripe; an `Atomic<Int>` is the right choice when you need the exact value after every change (as for the `inFlight` gauge above).

## Pitfalls

- **Check-then-act.** Two calls are two atomic steps, not one. Use `putIfAbsent`, `getOrPut`, `merge`, `compute` or `compareAndSet`, which decide and change in one step.
- **Slow functions inside `getOrPut` and `compute`.** They run while the key's bin is held, so writers of that bin wait. Compute expensive values before, then `putIfAbsent`.
- **Changing the map from inside its own `compute`, `merge` or `getOrPut`.** Reading it there is fine, but a change made to the same key from inside the function is overwritten by the function's result when it returns. Compute what you need first, then make one change.
- **Copy-on-write for write-heavy data.** Every write copies the whole list. A list of a thousand elements written on every request is a thousand copies per request.
- **Polling an empty queue.** The `sync` queues never park, so a consumer that loops on `pop` burns a core. Use a `Channel` when consumers should wait ([Producers and consumers](21-producer-consumer.md)).
- **Counting with `count`.** It is exact only when nothing changes. For totals that must add up, count with a `Counter` as items go in and out.
- **Printing in tests.** Iteration order of `ConcurrentMap` and `ConcurrentSet` is unspecified: sort a snapshot before printing, as the examples do.

## Java's types in Dovy

| Java | Dovy |
|---|---|
| `ConcurrentHashMap` | `ConcurrentMap` (`merge`, `compute`, `computeIfAbsent` as `getOrPut`) |
| `ConcurrentHashMap.newKeySet()` | `ConcurrentSet` |
| `ConcurrentSkipListMap`, `ConcurrentSkipListSet` | `ConcurrentSortedMap`, `ConcurrentSortedSet` |
| `CopyOnWriteArrayList`, `CopyOnWriteArraySet` | `CopyOnWriteList`, `CopyOnWriteSet` |
| `ConcurrentLinkedQueue`, `ConcurrentLinkedDeque` | `ConcurrentQueue`, `ConcurrentDeque` |
| `PriorityBlockingQueue` | `ConcurrentPriorityQueue` (non-blocking) |
| `ArrayBlockingQueue`, `LinkedBlockingQueue`, `SynchronousQueue` | `Channel` |
| `AtomicInteger`, `AtomicLong`, `AtomicReference`, `AtomicBoolean` | `Atomic<T>` |
| `AtomicIntegerArray`, `AtomicReferenceArray` | `AtomicArray<T>` |
| `LongAdder` | `Counter` |
| `StampedLock` optimistic reads | `SeqLock<T>` |
| `Collections.synchronizedMap(...)` | A `shared class` with a `Map` field |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
