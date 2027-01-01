# Expiry and eviction

A cache forgets on purpose: entries expire after a time to live, and when memory runs short the least useful entries are evicted. Both work today in the in-process cache; the server adds a memory budget and LFU.

## Time to live (works today)

`Cache(ttl = 30ms)` gives every entry a time to live; `put(key, value, ttl = 1h)` gives one entry its own. An expired entry is never returned. It is dropped when it is next read, or by `purgeExpired()`, which drops every expired entry at once and returns how many it dropped. This is part of the conformance test of the `cache` package:

```kotlin dovy
let short = Cache<String, Int>(ttl = 30ms)
short["x"] = 1
short.put("forever", 2, ttl = 1h)
print("${short.get("x")} ${short.get("forever")}")    // 1 2
sleep(40ms)
print("${short.get("x")} ${short.get("forever")} ${short.stats().expirations}")    // null 2 1
```

Time is measured on the monotonic clock, so a change of the system's wall clock neither ends nor extends an entry's life. Under `test.clock`, expiry follows the virtual clock, so a test of expiry never waits.

## Eviction by size (works today)

`Cache(size = n)` keeps at most `n` entries. Past that, putting a new entry evicts the least recently used one. Reading an entry with `get` or `getOrLoad` marks it as recently used; `peek` and `containsKey` read without marking it. `stats().evictions` counts the entries evicted.

## Eviction under a memory budget (server)

> **Works on one node today** (`--maxmemory`, `--maxmemory-policy`). The server keeps every node under a memory budget.

| Setting | Effect |
|---|---|
| `maxmemory` | The node's budget, in bytes of keys, values and their overhead |
| `maxmemory-policy` | What to evict when the budget is reached: `allkeys-lru`, `allkeys-lfu`, `volatile-lru`, `volatile-lfu`, `volatile-ttl`, `allkeys-random`, `volatile-random` or `noeviction`, as in Redis |

LRU and LFU are approximated by sampling, as Redis does, so eviction costs the same whatever the number of keys. With `noeviction`, writes that would pass the budget fail with `OOM`, and reads go on.

Expired keys are removed lazily when read, and actively by a background fiber that samples keys with a time to live, so memory held by expired keys that nobody reads is given back.

## Statistics

`stats()` returns `CacheStats(hits, misses, evictions, expirations, size)` and its `hitRate`; `resetStats()` starts the counts again. The server exposes the same counts in `INFO stats` and as metrics.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
