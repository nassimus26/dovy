# Multithreading

**Level 12 · Advanced.** Using every core: parallel work, shared state that cannot race, and fast builds.

Fibers run on a pool of threads, one per core by default (`DOVY_THREADS` sets the number). So the concurrency of level 11 is also parallelism: tasks that compute run on different cores at the same time.

```kotlin dovy
// Counts the primes below a limit on every core.

fun isPrime(n: Int): Bool {
    if n < 2 {
        return false
    }
    var d = 2
    while d * d <= n {
        if n % d == 0 {
            return false
        }
        d += 1
    }
    return true
}

fun countPrimes(from: Int, until: Int): Int {
    var count = 0
    for n in from..<until {
        if isPrime(n) {
            count += 1
        }
    }
    return count
}

shared class Progress {
    var done = 0
    var found = 0

    pub fun report(primes: Int) {
        done += 1
        found += primes
    }

    pub fun waitForAll(parts: Int): Int {
        waitUntil { done == parts }
        return found
    }
}

fun main() {
    let limit = 200000
    let parts = 8
    let size = limit / parts
    let chunks = [0, 1, 2, 3, 4, 5, 6, 7]

    let counts = chunks.parMap { countPrimes(it * size, (it + 1) * size) }
    print("primes below $limit: ${counts.sum()}")

    let progress = Progress()
    for c in chunks {
        async {
            progress.report(countPrimes(c * size, (c + 1) * size))
        }
    }
    print("counted again with a shared class: ${progress.waitForAll(parts)}")
}
```

```text
primes below 200000: 17984
counted again with a shared class: 17984
```

## Splitting the work

`parMap` gives each chunk of numbers to a fiber, the fibers run on all the cores, and the results come back in order. This is the simplest way to use a machine fully: split the data, map in parallel, combine.

## Shared state without data races

Data that several threads touch must be protected, and Dovy checks it at compile time:

- Values, strings and lists are copied or shared read-only between tasks, so reading them from many threads is always safe.
- A `shared class` is the type for state that tasks change together. Each method runs with the object to itself, so `report` can update two fields without anyone seeing half an update.
- `waitUntil { condition }` inside a method of a shared class waits until another task's call makes the condition true.
- The compiler also refuses a method that waits (for I/O, a sleep or a channel) while holding its object's lock, and two classes whose methods take each other's locks in opposite orders, so the two classic lock bugs do not compile. The [concurrency guide](../docs/09-concurrency.md#what-the-compiler-proves-about-locks) shows both errors.
- An ordinary `class` cannot be captured by a task at all: the compiler refuses, instead of letting a race in.

A program in which every task waits for another stops with a deadlock message instead of hanging.

## Thread-safe collections

A `shared class` locks the whole object for each call. When many fibers update **different** entries of one collection, the `sync` package does better: its collections let them work at the same time, without a lock around the collection. Here every page is counted on its own fiber, and all of them write one map:

```kotlin dovy
import sync.{ConcurrentMap, Counter}

fun main() {
    let pages = [
        "fibers park instead of blocking threads",
        "channels carry values between fibers",
        "shared classes guard their fields with a lock",
        "fibers and channels and shared classes",
    ]
    let words = ConcurrentMap<String, Int>()
    let total = Counter()
    // Every page on its own fiber, all writing the same map.
    _ = pages.parMap { page ->
        for w in page.split(" ") {
            _ = words.merge(w, 1) { a, b -> a + b }
            total.increment()
        }
        0
    }
    print("${total.sum()} words, ${words.count} different")
    let common = words.snapshot().entries.filter { it.1 > 1 }.sortedBy { it.0 }
    for (w, n) in common {
        print("$w: $n")
    }
}
```

```text
25 words, 19 different
and: 2
channels: 2
classes: 2
fibers: 3
shared: 2
```

- `merge(key, 1) { a, b -> a + b }` stores 1 for a new word and adds to an existing one, in one atomic step. Reading with `get` and then writing with `set` would lose counts when two fibers meet on the same word.
- `Counter` is a total that many fibers add to. Each core adds to its own stripe, so adding never waits.
- `snapshot()` gives a plain `Map` to sort and print: the iteration order of a concurrent map is unspecified.

The `sync` package also has sorted maps and sets, copy-on-write lists for listeners, lock-free queues, `Atomic<T>` and `SeqLock<T>`. The [Thread-safe collections](../docs/22-thread-safe-collections.md) guide describes each one, its guarantees and its costs.

## Speed

`dovy build --release` compiles with LLVM at full optimization, with vector instructions where the loops allow them. For numeric code, `Simd<f32, auto>` gives explicit vector types that fit the processor, and `sync` offers lock-free counters and queues for the hot paths.

Previous: [Concurrency](11-concurrency.md) · Next: [Artificial intelligence](13-artificial-intelligence.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
