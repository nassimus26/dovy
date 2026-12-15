# Getting started

This page starts with what works today, a cache inside a Dovy program, and then shows how the Dovy-Cache server will be run and reached once it is built.

## A cache in a program (works today)

The `cache` package is part of the standard library: import it and make a `Cache`. This program is one of the compiler's conformance tests (`tests/conformance/run/cache.dovy`):

```kotlin dovy
import cache.{Cache}

fun main() {
    let c = Cache<String, Int>(size = 3)
    c["a"] = 1
    c["b"] = 2
    c["c"] = 3
    print(c.get("a"))
    c["d"] = 4
    print("${c.keys} ${c.get("b")} ${c.count}")
    print(c.stats())
}
```

```text
1
[c, a, d] null 3
CacheStats(hits=1, misses=1, evictions=1, expirations=0, size=3)
```

Reading `a` made it recently used, so adding `d` past the size of 3 evicted `b`, the least recently used entry.

Load a missing value with `getOrLoad`. The load runs outside the cache's lock, and once per key at a time: a fiber that misses a key another fiber is loading waits for that load instead of loading it again.

```kotlin dovy
let squares = Cache<Int, Int>()
let n = squares.getOrLoad(12) { 12 * 12 }
```

Cache a whole function with `@Cached`:

```kotlin dovy
import cache.{Cached}

@Cached(size = 10_000, ttl = 10min)
fun exchangeRate(from: String, to: String): Result<Decimal> = ratesApi.get(from, to)
```

Only `Ok` results of a `Result` are kept, so a failed call is tried again next time.

## The server (planned)

> **Planned.** The commands below describe the server as it is specified; they do not run yet.

Start a node, then a cluster of three:

```sh
dovy-cache --port 6379
dovy-cache --port 6379 --cluster --join node1:7000,node2:7000,node3:7000
```

Any Redis client connects:

```sh
redis-cli -p 6379 set greeting hello
redis-cli -p 6379 get greeting
```

A Redis client for Dovy programs comes with the server, as the `@Cached` store of [Caching in services](caching-in-services.md); a Dovy program will also be able to run a node in-process for its tests.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
