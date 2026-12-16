# Status

Dovy-Cache, step 5.2 of the [roadmap](../../spec/roadmap.md), is about 81% done (checked on 2026-12-16): one node passes most of Redis 7.4's own test suite, and the cluster spreads slots over Raft groups, moves them online, fails over, grows and heals by itself, restarts from its Raft logs, and backs `@Cached`.

## Works today

| Feature | Where | Tested by |
|---|---|---|
| The `dovy-cache` server: RESP2 and RESP3 (`HELLO`), pipelining, `AUTH`, `SELECT` over 16 databases, `CLIENT` | `cache/server`, `cache/core` (`server.dovy`) | `cache/core/src/server_test.dovy`, Redis's suite |
| 209 commands with Redis's arity, flags and key positions (`COMMAND`) | `commands.dovy` | Redis's suite |
| Strings (bits, ranges, `LCS`, counters), hashes, lists, sets, sorted sets, streams with consumer groups, HyperLogLog, `SORT` | `cmd_*.dovy`, `extras.dovy`, `cmd_sort.dovy` | Redis's suite |
| Expiry (on access, and sampled every 100 ms), eviction under `maxmemory` by every Redis policy | `db.dovy`, `store.dovy` | `server_test.dovy` |
| Pub/sub with patterns and shard channels | `server.dovy` | `server_test.dovy` |
| `MULTI`/`EXEC`/`WATCH`; blocking commands served in the order clients blocked; `CLIENT UNBLOCK` | `store.dovy`, `server.dovy` | Redis's suite |
| Scripts as Dovy functions called with `FCALL`, undone when they fail | `store.dovy` | `server_test.dovy` |
| `DUMP`/`RESTORE`, the encodings Redis reports, `INFO` with command and error statistics | `extras.dovy`, `store.dovy` | Redis's suite |
| The cluster: hash slots over Raft groups, `MOVED` and the `CLUSTER` commands, failover | `cluster.dovy`, `server.dovy` | `cluster_test.dovy`, redis-cli, redis-py |
| Slots moved online (`CLUSTER MOVESLOTS`, `REBALANCE`) while clients write | `cluster.dovy` | `cluster_test.dovy` |
| Nodes that join take a group and replicas; a lost node's replicas move to the live ones | `cluster.dovy` | `cluster_test.dovy`, redis-py against four `dovy-cache` processes |
| Restart from the Raft logs kept on disk (`--dir`) | `cluster.dovy` | `cluster_test.dovy`, three processes killed and restarted |
| `CacheClient` and `@Cached(store = ...)` on a cluster | `client.dovy`, `std/cache` | `cluster_test.dovy`, `tests/conformance/run/cache_store.dovy` |
| `Cache<K, V>` and `@Cached` inside one process | `std/cache` | `tests/conformance/run/cache.dovy` |

Redis 7.4.0's suite, run against one node (`./runtest --host 127.0.0.1 --port 7379 --single unit/type/X`, without the tests that need `DEBUG`, replicas or a local server process): strings, counters, sorted sets and streams pass every test; lists 246 of 248; sets 113 of 115; hashes 73 of 75.

Not supported: Lua (`EVAL` answers that scripts are Dovy functions), keyspace notifications and `CLIENT TRACKING`.

## Left, in order

| Item | Weight | Done |
|---|---|---|
| The server: RESP2 and RESP3; strings, hashes, lists, sets, sorted sets and streams; expiry and eviction (LRU and LFU) under a memory budget; pub/sub; `MULTI`/`EXEC`; scripts as Dovy functions | 40% | 95% |
| The cluster: hash slots resharded online, a Raft group per slot range with failover, rebalancing when a node joins or is lost with `MOVED` redirects, optional persistence on Dovy-DB's log, a `cache` store for `@Cached`. Done since: group logs compacted into snapshots, which restarts and joining nodes start from. Left: reads from followers, `cache.invalidate(f)` | 40% | 92% |
| Simulated fault runs replayable from a seed; Redis clients' test suites run against it; benchmarks against Redis published with the cases Dovy loses; this documentation completed. Done: Redis's suite on one node, the first benchmark (below). Left: the fault simulations, redis-py's own suite | 20% | 45% |

## Against Redis

The first benchmark, on 2026-12-16, ran Redis 8.12.2 (the latest release) and `dovy-cache` built by dovy 0.1.1 side by side on one 4-core x86-64 cloud machine, measured by Redis's own `redis-benchmark` with 50 clients and 200,000 requests (median of three runs on one node). Dovy loses every case today:

- One node, one command at a time: 73 to 82% of Redis's throughput, MSET 56%.
- One node, 16 commands pipelined: 20 to 26% for single-key commands, LRANGE 44%, MSET 35%. Redis runs one event loop on one thread; each Dovy connection is a fiber, and waking and parking fibers costs more than the commands themselves. Consecutive pipelined commands already run under one lock hold; cheaper fiber wake-ups in the runtime come next.
- Three nodes: reads at 40% of Redis, writes at 8% (17,000 a second, up from 12,000 once every write proposed in one round shares one Raft append, sent to the followers without waiting for a reply). Dovy commits every write to three replicas through Raft before it answers, so a write survives the loss of a node; the Redis masters measured had no replicas and answer before replicating. Batching more writes into each Raft round is next.

The chart is on the [ecosystem page](https://dovy.cc/ecosystem.html#cache); the figures, the raw output and the scripts are in `bench/cache` and `bench/results/2026-12-16-cache-vs-redis-linux-x64.json`.

## Done when

Existing Redis clients run their own test suites against a three-node cluster that loses a node and keeps serving, and gains a node and rebalances onto it without stopping; simulated fault runs pass; the benchmarks against Redis are published.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
