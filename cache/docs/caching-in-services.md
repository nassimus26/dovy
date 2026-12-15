# Caching in services

Most caching in an application is a function whose results are worth keeping. Dovy does that with one annotation, `@Cached`, and with `memoize` for a function value. Both work today, in one program; the Dovy-Cache server will become their shared store.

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

## A cache shared by every instance (planned)

> **Planned.** A pluggable store for `@Cached` and `cache.invalidate(f)` are specified (chapter 24.7 of the specification) and not built yet.

A service running on several machines wants one cache, not one per process. The store behind `@Cached` is a trait, and Dovy-Cache is its first remote store:

```kotlin dovy preview
@Cached(ttl = 10min, store = "orders-cache")
fun exchangeRate(from: Currency, to: Currency): Result<Decimal> = ratesApi.get(from, to)
```

```toml
[cache.orders-cache]
url = "dovy-cache://cache1:6379,cache2:6379,cache3:6379"
```

Values cross the network in Dovy's binary encoding, keys are derived from the function and its arguments, and `cache.invalidate(exchangeRate)` drops every entry of a function across the cluster.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
