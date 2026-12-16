# Status

Dovy-Cache, step 5.2 of the [roadmap](../../spec/roadmap.md), is about 90% done (checked on 2026-12-16): one node passes most of Redis 7.4's own test suite, redis-py's suite passes 857 tests against a three-node cluster, and the cluster spreads slots over Raft groups, moves them online, fails over, grows and heals by itself, restarts from its Raft logs, and backs `@Cached`.

## Works today

| Feature | Where | Tested by |
|---|---|---|
| The `dovy-cache` server: RESP2 and RESP3 (`HELLO`), pipelining, `AUTH`, `SELECT` over 16 databases, `CLIENT` | `cache/server`, `cache/core` (`server.dovy`) | `cache/core/src/server_test.dovy`, Redis's suite |
| 230 commands with Redis's arity, flags and key positions (`COMMAND`) | `commands.dovy` | Redis's suite |
| Strings (bits, `BITFIELD`, ranges, `LCS`, counters), hashes with fields that expire (`HEXPIRE`, `HTTL`, `HPERSIST`...), lists, sets, sorted sets, geo points (`GEOADD`, `GEOSEARCH`, `GEORADIUS`...), streams with consumer groups, HyperLogLog, `SORT` | `cmd_*.dovy`, `extras.dovy`, `cmd_sort.dovy` | Redis's suite |
| Expiry (on access, and sampled every 100 ms), eviction under `maxmemory` by every Redis policy | `db.dovy`, `store.dovy` | `server_test.dovy` |
| Pub/sub with patterns and shard channels | `server.dovy` | `server_test.dovy` |
| `MULTI`/`EXEC`/`WATCH`; blocking commands served in the order clients blocked; `CLIENT UNBLOCK` | `store.dovy`, `server.dovy` | Redis's suite |
| Scripts as Dovy functions called with `FCALL`, undone when they fail | `store.dovy` | `server_test.dovy` |
| `DUMP`/`RESTORE`, the encodings Redis reports, `INFO` with command and error statistics | `extras.dovy`, `store.dovy` | Redis's suite |
| The cluster: hash slots over Raft groups, `MOVED` and the `CLUSTER` commands, failover | `cluster.dovy`, `server.dovy` | `cluster_test.dovy`, redis-cli, redis-py |
| Slots moved online (`CLUSTER MOVESLOTS`, `REBALANCE`) while clients write | `cluster.dovy` | `cluster_test.dovy` |
| Nodes that join take a group and replicas; a lost node's replicas move to the live ones | `cluster.dovy` | `cluster_test.dovy`, redis-py against four `dovy-cache` processes |
| Restart from the Raft logs kept on disk (`--dir`) | `cluster.dovy` | `cluster_test.dovy`, three processes killed and restarted |
| Reads from replicas after `READONLY` | `server.dovy` | `cluster_test.dovy` |
| Seeded fault simulations: a cut, a crash and a new node, a restart from a torn disk; every acknowledged write kept, replayable from its seed | `cluster.dovy` | `sim_test.dovy` (8 seeds; 230 ran clean) |
| `CacheClient` and `@Cached(store = ...)` on a cluster | `client.dovy`, `std/cache` | `cluster_test.dovy`, `tests/conformance/run/cache_store.dovy` |
| `Cache<K, V>` and `@Cached` inside one process | `std/cache` | `tests/conformance/run/cache.dovy` |

Redis 7.4.0's suite, run against one node (`./runtest --host 127.0.0.1 --port 7379 --single unit/type/X`, without the tests that need `DEBUG`, replicas or a local server process): strings, counters, sorted sets, streams, geo (64) and `BITFIELD` (18) pass every test; lists 246 of 248; sets 113 of 115; hashes 73 of 75.

redis-py 8.2.1's own suite (its cluster run, `--redis-cluster-nodes 3`), against three `dovy-cache` nodes on 2026-12-16: 857 tests pass, 157 fail. The failures are features Dovy-Cache does not have: Lua scripts (60, `redis-py`'s `Lock` included), client-side caching through `CLIENT TRACKING` (21), `ACL` (19), TLS (10), `MONITOR` (5), keyspace notifications (3), and 39 others (`DEBUG`, `CLUSTER ADDSLOTS` and `LINKS`, `SLOWLOG` contents, replicas that lead no group).

Not supported: Lua (`EVAL` answers that scripts are Dovy functions), keyspace notifications, `CLIENT TRACKING`, `ACL`, TLS and `MONITOR`.

## Left, in order

| Item | Weight | Done |
|---|---|---|
| The server: RESP2 and RESP3; strings, hashes, lists, sets, sorted sets and streams; expiry and eviction (LRU and LFU) under a memory budget; pub/sub; `MULTI`/`EXEC`; scripts as Dovy functions | 40% | 97% |
| The cluster: hash slots resharded online, a Raft group per slot range with failover, rebalancing when a node joins or is lost with `MOVED` redirects, optional persistence on Dovy-DB's log, a `cache` store for `@Cached`. Done since: group logs compacted into snapshots, which restarts and joining nodes start from; reads from replicas after `READONLY`. Left: `cache.invalidate(f)` across nodes | 40% | 94% |
| Simulated fault runs replayable from a seed; Redis clients' test suites run against it; benchmarks against Redis published with the cases Dovy loses; this documentation completed. Done: Redis's suite on one node, the benchmark (below), seeded fault simulations, redis-py's own suite (857 pass). Left: the features its failures name (Lua, `CLIENT TRACKING`, `ACL`, TLS), another client's suite | 20% | 70% |

## Against Redis

Measured on 2026-12-16: Redis 8.12.2 (the latest release) and `dovy-cache` built by dovy 0.1.1 side by side on one 4-core x86-64 cloud machine, with Redis's own `redis-benchmark`, 50 clients and 200,000 requests, median of three runs. Dovy loses every case today:

- One node, one command at a time: 69 to 91% of Redis's throughput.
- One node, 16 commands pipelined: 30 to 47%. Redis runs one event loop on one thread; each Dovy connection is a lightweight thread, and waking and parking them costs more than the commands. Pipelined commands run in batches under one hold of the store's lock, found by name without making a new string, with one clock reading per batch.
- Three nodes: reads at 44 to 50% of Redis; writes at 8 to 9% one at a time and 12 to 14% pipelined. Dovy commits every write to three replicas through Raft before it answers, so a write survives the loss of a node; the Redis masters measured had no replicas and answer before replicating. Pipelined writes to one group go into one Raft entry (21,000 to 114,000 writes a second), and every write proposed in one round shares one append per follower, sent without waiting for a reply.

The chart is on the [ecosystem page](https://dovy.cc/ecosystem.html#cache); the figures, the raw output and the scripts are in `bench/cache` and `bench/results/2026-12-16-cache-vs-redis-linux-x64.json`.

## Done when

Existing Redis clients run their own test suites against a three-node cluster that loses a node and keeps serving, and gains a node and rebalances onto it without stopping; simulated fault runs pass; the benchmarks against Redis are published.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
