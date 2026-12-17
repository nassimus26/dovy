# Status

Dovy-Cache, step 5.2 of the [roadmap](../../spec/roadmap.md), is about 99% done (checked on 2026-12-17): one node passes most of Redis 7.4's own test suite, redis-py's suite passes 989 tests against a cluster of three nodes and three replica-only nodes and ioredis's passes with no failure against one node, and the cluster spreads slots over Raft groups, moves them online, fails over, grows and heals by itself, restarts from its Raft logs, is upgraded one node at a time without losing a write, exports its figures to Prometheus, and backs `@Cached`, `cache.invalidate` included.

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
| Lua scripts: `EVAL`, `EVALSHA`, `EVAL_RO`, `SCRIPT`, libraries with `FUNCTION LOAD` and `FCALL`, `cjson`, `cmsgpack`, `bit`; replicated through the group's log in a cluster | `cache/lua` (a Lua 5.1 interpreter in Dovy), `scripting.dovy` | `cache/lua/src/lua_test.dovy`, `server_test.dovy`, redis-py |
| Users and their rules: `ACL SETUSER` (selectors, key and channel patterns), `GETUSER`, `LIST`, `LOG`, `DRYRUN`, `AUTH` with a user name | `acl.dovy` | `server_test.dovy`, redis-py |
| Client-side caching: `CLIENT TRACKING` (default, `BCAST` with prefixes, `OPTIN`/`OPTOUT`, `NOLOOP`, `REDIRECT`), invalidations in RESP3 and on `__redis__:invalidate` | `store.dovy`, `server.dovy` | `server_test.dovy`, redis-py |
| TLS 1.3: `--tls-port`, `--tls-cert-file`, `--tls-key-file` | `server.dovy`, `std/net/tls` (`TlsStream.writeHalf`) | `server_test.dovy`, redis-py's TLS tests |
| `DUMP`/`RESTORE`, the encodings Redis reports, `INFO` with command and error statistics | `extras.dovy`, `store.dovy` | Redis's suite |
| The cluster: hash slots over Raft groups, `MOVED` and the `CLUSTER` commands, failover | `cluster.dovy`, `server.dovy` | `cluster_test.dovy`, redis-cli, redis-py |
| Slots moved online (`CLUSTER MOVESLOTS`, `REBALANCE`) while clients write | `cluster.dovy` | `cluster_test.dovy` |
| Nodes that join take a group and replicas; a lost node's replicas move to the live ones | `cluster.dovy` | `cluster_test.dovy`, redis-py against four `dovy-cache` processes |
| Restart from the Raft logs kept on disk (`--dir`) | `cluster.dovy` | `cluster_test.dovy`, three processes killed and restarted |
| Reads from replicas after `READONLY` | `server.dovy` | `cluster_test.dovy` |
| Seeded fault simulations: a cut, a crash and a new node, a restart from a torn disk; every acknowledged write kept, replayable from its seed | `cluster.dovy` | `sim_test.dovy` (8 seeds; 230 ran clean) |
| `CacheClient` and `@Cached(store = ...)` on a cluster; `cache.invalidate(f)` for every process sharing it | `client.dovy`, `std/cache` | `cluster_test.dovy`, `tests/conformance/run/cache_store.dovy`, `cache_invalidate.dovy` |
| `PUBLISH` across the nodes of a cluster; shard channels by slot; `CLUSTER SETSLOT` | `server.dovy`, `cluster.dovy` | `cluster_test.dovy`, ioredis's cluster suite |
| Replica-only nodes (`--replica-only`): Raft learners listed as replicas, spread one per group | `cluster.dovy` (`placeReaders`), `server.dovy` | `cluster_test.dovy`, ioredis's and redis-py's cluster suites |
| Sentinel (`--sentinel-master NAME`): one group, `SENTINEL` commands on every node, `+switch-master` | `server.dovy`, `cluster.dovy` | `cluster_test.dovy`, redis-py's Sentinel suite |
| `MIGRATE` (`COPY`, `REPLACE`, `AUTH`, `AUTH2`, `KEYS`) | `server.dovy` | redis-py's suite |
| Upgrades between releases, nodes of both serving at once | `cache/tests/rolling_restart.py --old-bin` | 0.2.0 to now and back, no write lost |
| Prometheus metrics (`--metrics-port`) | `prometheus.dovy` | `server_test.dovy`, `cluster_test.dovy` |
| `--appendfsync always`, `everysec`, `no` | `cluster.dovy`, `std/cluster/consensus` | `cluster_test.dovy`, `cache/tests/rolling_restart.py` |
| Stopping in order (`SIGTERM`): the groups a node leads handed to others first; rolling upgrades | `cluster.dovy` (`handOff`), `cache/server` | `cluster_test.dovy`, `cache/tests/rolling_restart.py` (32,290 writes kept, no client error) |
| `Cache<K, V>` and `@Cached` inside one process | `std/cache` | `tests/conformance/run/cache.dovy` |

Redis 7.4.0's suite, run against one node (`./runtest --host 127.0.0.1 --port 7379 --single unit/type/X`, without the tests that need `DEBUG`, replicas or a local server process): strings, counters, sorted sets, streams, geo (64) and `BITFIELD` (18) pass every test; lists 246 of 248; sets 113 of 115; hashes 73 of 75.

redis-py 8.2.1's own suite against a cluster of three `dovy-cache` nodes and three replica-only nodes (its default layout of six) on 2026-12-17: 989 tests pass, 6 fail (979 passed on 2026-12-16 against three nodes, 857 before Lua, `ACL`, client-side caching and TLS came). Against one node: 983 pass, 23 fail. Its Sentinel suite passes (53 tests) against three nodes started with `--sentinel-master`. What still fails: `PSYNC`, `CLUSTER ADDSLOTS`/`DELSLOTS` (slots belong to Raft groups, not nodes), address remapping, `COMMAND LIST` (Redis 8 lists its modules' commands too), a test that creates an ACL user on one node and logs in on another, and its SSL tests when no certificates are set up. The 2026-12-17 run found and fixed: `MIGRATE` was missing, `WATCH` of a key served elsewhere did not answer `MOVED`, `PUBSUB NUMSUB` answered a map in RESP3, `DEBUG ERROR` was missing, and a stream group created with `ENTRIESREAD` past its stream's entries reported a negative lag.

ioredis 5.11.1's suite on 2026-12-17: against one node 620 tests pass and none fail (135 are skipped: they need Redis 8); its cluster suite against three nodes and three replica-only nodes passes 16 of 17, and the one left fails on a misspelt method in the test itself (`conaints`). The run found and fixed: a blocked client that pipelines more and hangs up was not freed, `MONITOR` hid commands that failed when run, `PUBLISH` stayed on its node, and `CLUSTER SETSLOT` was missing.

Not supported: TLS 1.2 and client certificates.

## Left, in order

| Item | Weight | Done |
|---|---|---|
| The server: RESP2 and RESP3; strings, hashes, lists, sets, sorted sets and streams; expiry and eviction (LRU and LFU) under a memory budget; pub/sub; `MULTI`/`EXEC`; scripts as Dovy functions. Done since: Lua scripts, `ACL`, `CLIENT TRACKING`, TLS, keyspace notifications, `MONITOR`, `CLIENT KILL` filters, `SCRIPT KILL` and `FUNCTION KILL` (a long script lets other clients in, who get `BUSY` past `busy-reply-threshold`). This item is done | 40% | 100% |
| The cluster: hash slots resharded online, a Raft group per slot range with failover, rebalancing when a node joins or is lost with `MOVED` redirects, optional persistence on Dovy-DB's log, a `cache` store for `@Cached`. Done since: group logs compacted into snapshots, which restarts and joining nodes start from; reads from replicas after `READONLY`; `cache.invalidate(f)` across processes; pub/sub across nodes; `--appendfsync`; stopping in order and rolling upgrades; Prometheus metrics. This item is done | 40% | 100% |
| Simulated fault runs replayable from a seed; Redis clients' test suites run against it; benchmarks against Redis published with the cases Dovy loses; this documentation completed. Done: Redis's suite on one node, the benchmark (below), seeded fault simulations, redis-py's own suite (989 pass) and its Sentinel suite, ioredis's suite (620 pass, none fail on one node; 16 of 17 on a cluster), a rolling upgrade from 0.2.0 and back under writes. Left: replication to a stock Redis replica (`PSYNC`) | 20% | 98% |

## Against Redis

Measured on 2026-12-16: Redis 8.12.2 (the latest release) and `dovy-cache` built by dovy 0.1.1 side by side on one 4-core x86-64 cloud machine, with Redis's own `redis-benchmark`, 50 clients and 200,000 requests, median of three runs. Dovy loses every case today:

- One node, one command at a time: 69 to 91% of Redis's throughput.
- One node, 16 commands pipelined: 30 to 47%. Redis runs one event loop on one thread; each Dovy connection is a lightweight thread, and waking and parking them costs more than the commands. Pipelined commands run in batches under one hold of the store's lock, found by name without making a new string, with one clock reading per batch.
- Three nodes: reads at 44 to 50% of Redis; writes at 8 to 9% one at a time and 12 to 14% pipelined. Dovy commits every write to three replicas through Raft before it answers, so a write survives the loss of a node; the Redis masters measured had no replicas and answer before replicating. Pipelined writes to one group go into one Raft entry (21,000 to 114,000 writes a second), and every write proposed in one round shares one append per follower, sent without waiting for a reply.

The chart is on the [Dovy-Cache page](https://dovy.cc/dovy-cache.html); the figures, the raw output and the scripts are in `bench/cache` and `bench/results/2026-12-16-cache-vs-redis-linux-x64.json`.

## Done when

Existing Redis clients run their own test suites against a three-node cluster that loses a node and keeps serving, and gains a node and rebalances onto it without stopping; simulated fault runs pass; the benchmarks against Redis are published.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
