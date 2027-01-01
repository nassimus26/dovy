# Getting started

This page starts with a cache inside a Dovy program, and then runs the Dovy-Cache server and reaches it with a Redis client.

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

## The server

From 0.3.0 the server is an image (on ghcr.io, quay.io and docker.io, for amd64 and arm64):

```sh
docker run -d -p 6379:6379 ghcr.io/nassimus26/dovy-cache
```

Or build it and start a node (`--maxmemory 100mb --maxmemory-policy allkeys-lru`, `--requirepass`, `--databases` and `--bind` work as in Redis):

```sh
dovy build --release products/cache/server -o dovy-cache
./dovy-cache --port 6379
```

TLS takes Redis's options, with the certificate chain and a PKCS#8 key in PEM files (TLS 1.3):

```sh
./dovy-cache --port 6379 --tls-port 6380 --tls-cert-file redis.crt --tls-key-file redis.key
redis-cli -p 6380 --tls --cacert ca.crt ping
```

A cluster of three: each node gets an id, the address its nodes talk on, and a seed to join through ([Clusters](clusters.md)):

```sh
dovy-cache --port 7001 --node-id 1 --cluster 10.0.0.1:17001 --seeds 10.0.0.1:17001 --nodes 3
dovy-cache --port 7001 --node-id 2 --cluster 10.0.0.2:17001 --seeds 10.0.0.1:17001 --nodes 3
dovy-cache --port 7001 --node-id 3 --cluster 10.0.0.3:17001 --seeds 10.0.0.1:17001 --nodes 3
redis-cli -c -p 7001 set greeting hello
```

Any Redis client connects:

```sh
redis-cli -p 6379 set greeting hello
redis-cli -p 6379 get greeting
```

A Redis client for Dovy programs comes with the server, as the `@Cached` store of [Caching in services](caching-in-services.md); a Dovy program can also run a node in-process for its tests (`CacheServer.start`).

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
