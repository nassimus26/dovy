# API reference

The `cache` package of the standard library, which works today. Its source is [src/std/cache/cache.dovy](../../../src/std/cache/cache.dovy), with a comment on every public declaration. The server's commands are on the [Commands](commands.md) page.

## Cache<K: Hash, V>

`Cache(size = 0, ttl = null)` makes a cache of up to `size` entries (0 for no limit), each expiring `ttl` after it was put (null for never). It is a `shared class`, safe to use from every fiber.

| Member | What it does |
|---|---|
| `get(key): V?` | The value if it is there and not expired; counts a hit or a miss and marks the entry as recently used |
| `peek(key): V?` | The value, without counting or marking it |
| `containsKey(key): Bool` | Whether a live entry is there, without marking it |
| `cache[key] = value`, `set(key, value)` | Puts a value with the cache's time to live |
| `put(key, value, ttl = null)` | Puts a value with its own time to live |
| `getOrLoad(key) { ... }` | The value, loading and keeping it when missing; the load runs outside the lock and once per key at a time |
| `getOrLoadIf(key, keep) { ... }` | The same, keeping the loaded value only when `keep` returns true |
| `getOrTry(key) { ... }` | For a load returning `Result`: keeps only `Ok` results and returns errors as they are |
| `invalidate(key): Bool` | Drops an entry; true when there was one |
| `invalidateAll()` | Drops every entry |
| `purgeExpired(): Int` | Drops every expired entry and returns how many |
| `keys: List<K>` | The keys, least recently used first |
| `count: Int` | The number of entries |
| `stats(): CacheStats` | What the cache has done since it was made or last reset |
| `resetStats()` | Starts the counts again |

## CacheStats

`CacheStats(hits, misses, evictions, expirations, size)`, with `hitRate`, the hits over all lookups (0 before the first lookup).

## memoize

`memoize<K: Hash, V>(size = 0, ttl = null, f: shared (K) -> V): shared (K) -> V` returns `f` with its results kept in a `Cache` of its own.

## @Cached

`@Cached(size = 0, ttl = null)` on a function or method keeps its results per argument tuple in a `Cache` of its own; of a function returning `Result`, only `Ok` results ([Caching in services](caching-in-services.md)).

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
