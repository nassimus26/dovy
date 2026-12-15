# Status

Dovy-Cache, step 5.2 of the [roadmap](../../spec/roadmap.md), is planned: 0% of its server is built (checked on 2026-12-15). It comes after the compiler written in Dovy (Phase 4, about 97%), which has priority, and reuses the cluster runtime, consensus and write-ahead log that Dovy-DB already runs on.

## Works today

| Feature | Where | Tested by |
|---|---|---|
| `Cache<K, V>`: size bound with LRU eviction, time to live, statistics, loads once per key, safe from every fiber | `std/cache` | `tests/conformance/run/cache.dovy` |
| `@Cached` on functions and methods, `memoize` | `std/cache` | `tests/conformance/run/wrapping.dovy`, `wrapping_methods.dovy` |
| What the cluster will run on: SWIM membership, Raft (`cluster.consensus`), `cluster.rebalancing`, deterministic simulation | `std/cluster` | Dovy-DB's cluster tests |

## Planned, in order

| Item | Weight |
|---|---|
| The server: RESP2 and RESP3; strings, hashes, lists, sets, sorted sets and streams; expiry and eviction (LRU and LFU) under a memory budget; pub/sub; `MULTI`/`EXEC`; scripts as Dovy functions | 40% |
| The cluster: hash slots resharded online, a Raft group per slot range with failover, rebalancing when a node joins or is lost with `MOVED`/`ASK` redirects, optional persistence on Dovy-DB's log, a `cache` store for `@Cached` | 40% |
| Simulated fault runs replayable from a seed; Redis clients' test suites run against it; benchmarks against Redis published with the cases Dovy loses; this documentation completed | 20% |

## Done when

Existing Redis clients run their own test suites against a three-node cluster that loses a node and keeps serving, and gains a node and rebalances onto it without stopping; simulated fault runs pass; the benchmarks against Redis are published.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
