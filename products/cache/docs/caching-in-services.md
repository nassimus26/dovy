# Caching in services

Most caching in an application is a function whose results are worth keeping. Dovy does that with one annotation, `@Cached`, and with `memoize` for a function value. Both work today, in one program, and `@Cached` can keep its results in a Dovy-Cache cluster shared by every instance of a service.

## @Cached (works today)

```kotlin dovy
import cache.{Cached}

@Cached(size = 100)
fun square(x: Int): Int {
    print("computing $x")
    return x * x
}

fun main() {
    print(square(3))    // computing 3, then 9
    print(square(3))    // 9, from the cache
}
```

- Results are kept per argument tuple; the arguments must implement `Hash`.
- `size` bounds the number of entries (least recently used evicted first) and `ttl` gives them a time to live. Both are optional.
- Of a function returning `Result`, only `Ok` results are kept, so an error is not cached.
- The cache is safe from every fiber, and a missing key is computed once at a time: concurrent callers wait for the first call instead of repeating it.
- On a method, the cache belongs to the method and every instance shares it, as on a service.
- `@Cached` nests with `@Retry`, `@Timeout`, `@CircuitBreaker` and `@RateLimit`, the first written outermost.

`@Cached` is tested by the conformance program `tests/conformance/run/wrapping.dovy`.

## memoize (works today)

`cache.memoize(size, ttl) { key -> ... }` turns a function value into a cached one:

```kotlin dovy
import cache

let slowSquare = cache.memoize(size = 10) { n: Int -> n * n }
print("${slowSquare(7)} ${slowSquare(7)}")    // 49 49, computed once
```

## A cache shared by every instance (works today)

A service running on several machines wants one cache, not one per process. `@Cached(store = "name")` keeps its results in the store registered under that name, and a Dovy-Cache client is such a store:

```kotlin dovy preview
import cache
import cache.{Cached}
import dovycache.{CacheClient, cacheStore}

@Cached(ttl = 10min, store = "rates")
fun exchangeRate(from: String, to: String): Result<f64, RateError> = ratesApi.get(from, to)

fun main() {
    let client = CacheClient.connect("cache1", 7301, prefix = "orders:")
    cache.useStore("rates", cacheStore(client))
    print(exchangeRate("EUR", "USD"))    // computed, then kept in the cluster
}
```

- The key is the function's qualified name, its generation in the store and its arguments in Dovy's binary encoding, under the client's `prefix`; the value is the result in the same encoding, sent with `SET ... PX` when `ttl` is given. The arguments and the result must be able to cross machines (values, enums, collections and the like).
- Of a function returning `Result`, only `Ok` values are kept.
- Until a store is registered under the name, and after `cache.dropStore(name)`, the function keeps its results in the process, as without `store`.
- `CacheClient` sends each command to the node that owns the key's slot, learned from `MOVED` answers, waits out `TRYAGAIN`, and keeps its connections for the next call. It speaks RESP2, so it works against a Redis server or cluster too. It waits for a connection and for each answer up to `patience` (10 seconds; `null` for no limit). A command whose connection is lost before the answer is sent again only when running it twice changes nothing: a read, or a `SET` without conditions. Any other gives an error that starts with `UNKNOWN`, since it may have run.
- A store is a `cache.CacheStore`: three functions, `get`, `put` and `remove`, safe to share between fibers, so any client can be one.

Tested by `products/cache/core/src/cluster_test.dovy` (a three-node cluster shared by two clients) and the conformance program `tests/conformance/run/cache_store.dovy`.

### Invalidating a function's results

`cache.invalidate(exchangeRate)` forgets every result kept for `exchangeRate`: the cache it has in this process, and, in every store registered with `cache.useStore`, the results every other process kept. It does so by writing a new generation for the function into the store (one `SET`), which every call reads before its key, so all processes sharing the cluster stop reading the old results at once; those expire with their `ttl`, or are evicted under the memory budget. A call that was already loading when `invalidate` ran may return the old value, but it keeps it under the old generation, where no later call looks.

```kotlin dovy
fun rateChanged(from: String, to: String) {
    cache.invalidate(exchangeRate)          // every instance of the service
}
```

The argument names the function itself, not a lambda or a variable; `cache.invalidateNamed("rates.exchangeRate")` takes the qualified name instead, for a tool or an admin endpoint. Each call through the store costs one more read (the generation) than a call without `invalidate` support would; a function whose results never change can leave `store` out and keep them in the process.

Tested by `tests/conformance/run/cache_invalidate.dovy` and `products/cache/core/src/cluster_test.dovy` (two clients of one cluster: one invalidates, the other recomputes).

Not yet: stores named in `dovy.toml`.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
