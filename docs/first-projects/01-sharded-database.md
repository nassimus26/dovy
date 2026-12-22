# First project: a sharded multi-model database

[Back to the first projects](README.md)

A distributed database that stores relational tables, documents, vectors and geospatial data in one engine, spread over many nodes. It is a design for a project that starts **once the compiler is ready** (see the [readiness gates](README.md#when-each-project-starts)); nothing here is built yet, and nothing here changes the order of the [roadmap](../../spec/roadmap.md). Its purpose today is to show which features of Dovy such a system needs, when each arrives, and which gaps in the specification it exposed (now filled).

## 1. Why this project

A database is the hardest honest test of a systems language: it needs predictable memory, fast I/O, SIMD, lock-free structures, a network protocol, a distributed runtime and years of correctness under failure. Each of those is a chapter of the specification:

| What the database stresses | Where Dovy answers it |
|---|---|
| Memory without pauses, under a buffer cache of many gigabytes | Reference counting with moves and reuse, per-fiber cycle collection ([10](../../spec/10-memory.md)), `Arena` for query execution ([10.10](../../spec/10-memory.md#1010-allocation)) |
| Tens of thousands of concurrent connections and queries | Fibers, the scheduler and `io_uring` ([11](../../spec/11-concurrency.md), [27.10](../../spec/27-performance.md#2710-web-and-io)) |
| Latches and shard state without deadlocks | `shared class` with the compile-time lock proofs of [11.6](../../spec/11-concurrency.md#116-shared-class) |
| Vectorized query execution and vector distances | Auto-vectorization and `Simd<T, N>` ([27.5](../../spec/27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release)) |
| Shards, replicas and distributed queries | The cluster runtime of [chapter 29](../../spec/29-distributed-execution.md): `Remote<T>`, channels with backpressure, leases, `Replicated` |
| Correctness under crashes and partitions | Deterministic cluster simulation, `test.cluster` ([29.11](../../spec/29-distributed-execution.md#2911-observability-debugging-and-testing)) |

If Dovy can carry this, it can carry any service. That is why the [overview](README.md) makes it the flagship.

## 2. What the database is

The target is a complete product, not a toy, built in milestones (section 6).

- **Relational.** SQL with transactions at serializable isolation, secondary indexes, joins, aggregation and window functions. It speaks the **PostgreSQL wire protocol**, so existing drivers, tools and Dovy's own `sql` module ([17.2](../../spec/17-standard-library.md#172-modules)) connect unchanged.
- **Documents and key-value.** JSON documents with indexes on paths, and a plain key-value API for the fastest path.
- **Vectors.** Exact search by SIMD scan, approximate search with HNSW graphs and IVF with product quantization, distances in `f32`, `f16`, `bf16` and `i8`, and **filtered search** that combines a vector query with SQL predicates in one plan.
- **Geospatial.** Points, lines and polygons (GeoJSON and WKB), indexed by hierarchical cell ids on a sphere (S2-style) stored in the same ordered key space, plus an R-tree for polygon containment; distance, containment, intersection and k-nearest queries in SQL.
- **Graphs.** Nodes and edges with properties, stored as rows with adjacency indexes in both directions, traversed by pattern queries in SQL (the property-graph queries of SQL:2023) and by a traversal API, so a graph step joins relational and document data in the same plan.
- **Time series.** Append-mostly series in columnar chunks by time, compressed (delta-of-delta, Gorilla-style floats), with downsampling, retention by age and window aggregates, in the same key space and transactions as the rest.
- **Any mix.** Every model is stored in the same ordered key space under the same MVCC transactions, so one transaction may write a row, a document, an edge, a vector and a point, and one query may combine them.
- **Distribution.** Data split into ranges, each range replicated by Raft on three or five nodes, ranges split, merged and moved by load, and transactions across ranges. Reads from followers when a stale bound is acceptable.
- **Operations.** One static binary per node, no external coordinator, online schema changes, rolling upgrades checked by `dovy cluster check` ([29.8](../../spec/29-distributed-execution.md#298-code-identity-and-rolling-upgrades)), hot backups (2.2), metrics and traces through OpenTelemetry.

### 2.1 One core, models as modules, chosen at build time

The database is one core and a set of modules. The core is always in the binary: the storage engine, the write-ahead log, MVCC transactions, the catalog, the planner's framework and the executor. Each data model (relational, documents and key-value, vectors, geospatial, graphs, time series) is a module that adds its types, its indexes and its query operators to the core, and multi-node operation (the cluster runtime, Raft, sharding) is a module too. Because every model sits on the same transactions and key space, modules mix freely: a program that uses relational and vector data gets both in one transaction.

What is built follows what is used, through Dovy's rule that a program ships only what it reaches ([23.7](../../spec/23-targets-and-execution.md#237-what-a-program-ships)):

- **Embedded** in a Dovy program, the database is a package; the models and the cluster module the program imports and creates are compiled in, and the others are not. A single-node, relational-only application does not link the vector, graph or cluster code.
- **The server** is built with features in its manifest, `dovy build --features relational,documents,vector,cluster` (12.7), and its release packages come in a `full` build with every module and a few common subsets.
- **Extensions from third parties** (a new index or model) are libraries loaded at run time through the plugin boundary ([23.9](../../spec/23-targets-and-execution.md)). The first-party models are never loaded dynamically: compiled together with the core, they inline across the storage and model layers and share one transaction manager, which the performance targets depend on.

### 2.2 Hot backup

Backups never stop writes or reads. A backup is an MVCC snapshot at one timestamp: the immutable SSTables it needs are copied (or hard-linked, then uploaded) while the engine keeps running, and compaction keeps those files until the copy is done. The write-ahead log is archived continuously, so a database is restored to any point in time between backups. Backups after the first are incremental: only the SSTables made since the previous backup are copied. On a cluster, a backup is taken at one hybrid-logical-clock timestamp across every range, so it is consistent across nodes without pausing them. Targets are local disks and object storage (S3-compatible); every backup is verified by checksums, and `restore --verify` reads one back into a scratch node in the test suite.

- **Restore is one command:** `restore <backup> [--to-time T | --to-backup ID] [--into DIR | --cluster MANIFEST]` finds the base backup, the incrementals and the archived log it needs, checks them, and brings up a database (one node or a whole cluster, onto the same or a different number of nodes) at that point. A restore of a single table, collection or graph into a running database is the same command with `--only`.
- **Scheduled backups** are part of the server's configuration, not an external cron job: full and incremental schedules, retention (for example hourly incrementals for two days, daily fulls for a month), and alerts when a backup fails or falls behind. Each run is recorded in a catalog that `backups list` and the restore command read.

## 3. Architecture, mapped to Dovy

```text
client ──pgwire/HTTP/gRPC──▶ gateway fibers ──▶ planner ──▶ distributed executor
                                                              │ plan fragments via node.run,
                                                              │ row batches via cluster channels
                                                              ▼
            node ┌─────────────────────────────────────────────────────┐
                 │ range replicas (one Raft group each)                │
                 │   ├── MVCC layer (HLC timestamps, intents)          │
                 │   └── storage engine (LSM: memtable, WAL, SSTables) │
                 │ block cache · vector indexes · geo indexes          │
                 └─────────────────────────────────────────────────────┘
```

### 3.1 Nodes and membership

Each database process is a cluster node: it calls `cluster.join()` and uses the membership, transport and mutual TLS of [29.2](../../spec/29-distributed-execution.md#292-nodes-and-the-cluster). Nothing in the database reimplements gossip or connection handling. Node labels (`"storage"`, `"gateway"`, `"gpu"`) drive placement.

### 3.2 Ranges, replication and placement

The key space is ordered and split into **ranges** of about 512 MB. Each range is a Raft group with its replicas on different nodes, and its leader holds a **lease** so that it can serve consistent reads without a round of consensus.

- Raft groups are built on `cluster.consensus` ([29.9](../../spec/29-distributed-execution.md#299-agreement-leases-leaders-and-replicated-state)). A database needs **many thousands of groups per node** sharing heartbeats, a log stored in its own storage engine, snapshots that stream a range to a new replica, and membership changes. The specification today describes one replicated state per name, so this is gap [G6](README.md#g6-consensus-at-database-scale).
- A range replica is a `shared class` on its node. Its lock protects only in-memory state; the parking proof of 11.6 already forbids holding it across disk or network waits, which is exactly the discipline a database needs, enforced by the compiler instead of by review.
- Placement is by key range, not by hash, and ranges move with load. `cluster.sharded` ([29.5](../../spec/29-distributed-execution.md#295-remote-objects)) places by consistent hashing only, so the database needs a placement hook: gap [G7](README.md#g7-custom-placement-for-sharded-objects).
- Range lookups go through a replicated meta-range, cached on every gateway.

### 3.3 Storage engine

An **LSM tree** per node, shared by all its ranges: writes go to a write-ahead log and a memtable, which flushes into sorted, immutable SSTables that background fibers compact. It is chosen over a B+tree because it writes sequentially, compresses well and makes snapshots and range moves cheap (SSTables are shipped as files).

| Part | Dovy feature | Note |
|---|---|---|
| Write-ahead log | `fs` with group commit on a dedicated fiber | Needs positional writes, `fdatasync`, preallocation and direct I/O: gap [G2](README.md#g2-durable-file-io) |
| Memtable | `ConcurrentSortedMap` of `sync` ([28.4](../../spec/28-collections-and-streams.md#284-thread-safe-collections)), or an arena-backed skip list | Keys and values stored as `Bytes` slices, no per-entry objects |
| SSTable blocks | `Bytes` slices from aligned buffers; fixed-layout headers read in place | Reading a block header as a value without copying is gap [G3](README.md#g3-zero-copy-views-of-plain-data) |
| Block cache | Sharded LRU of `Bytes`, with a memory budget | Budgets and huge-page buffers are gap [G5](README.md#g5-memory-budgets-and-large-buffers) |
| Compaction | Background fibers at low priority, `compress` (zstd, LZ4) | Uses the preemption and work stealing of 11.1 so compaction never starves queries |
| Bloom and ribbon filters | Bit operations on `List<u64>`, `Simd` for probing | |

**Row and column tables.** Every relational table is declared `row` (the default) or `column` (`create table t (...) with (storage = column)`), and both live under the same transactions, snapshots, locks, backups and SQL:

- A **row table** keeps each row as one versioned key, `(table, primary key) -> encoded row`, which is best for point reads and writes (OLTP).
- A **column table** keeps each column as its own sequence of **column chunks** of up to 64 Ki rows: plain, dictionary, run-length, delta and bit-packed encodings chosen per chunk, with min, max and null count per chunk for pruning. New rows go to a small row-format **delta store** under MVCC and are moved into chunks by a background tuple mover; deletes and updates are a **delete vector** per chunk with the commit timestamp of each mark, so a snapshot sees exactly the rows that were live at its timestamp. Scans read only the columns a query names and skip chunks by their statistics, and the vectorized executor (3.5) works on the decoded chunk directly.
- `alter table t set storage = column` converts a table online, in the background, at one snapshot.

Index pages and other read-mostly structures want **optimistic reads**: read without a lock, then validate a version. Doing that safely in a language with no data races needs a primitive in `sync`: gap [G4](README.md#g4-optimistic-reads).

### 3.4 Transactions

- **MVCC** with hybrid logical clock timestamps; every key holds versions, old versions are removed by compaction after a garbage-collection window.
- **Serializable snapshot isolation.** Writes are provisional intents; a transaction across ranges commits by a parallel two-phase commit whose record lives in one range's Raft log.
- **Isolation levels.** `serializable` (the default, serializable snapshot isolation with read-write conflict detection), `repeatable read` (snapshot isolation: write-write conflicts only, so write skew is possible and documented), and `read committed` (a fresh snapshot per statement). Read-only transactions never block and never abort. Every level is checked by the isolation checker of section 4 against the anomalies it must forbid (dirty write, dirty read, lost update, read skew, and write skew at `serializable`).
- **Locking.** Optimistic by default; pessimistic where asked: `select ... for update`, `for no key update`, `for share` and `for key share` take **row locks** recorded in the row's intent, and `lock table ... in <mode>` takes **table locks** in the eight PostgreSQL modes with their conflict matrix. `nowait` fails at once, `skip locked` skips locked rows, and `lock_timeout` bounds every wait. Locks are held to commit or rollback, released by savepoint rollback when taken after the savepoint, and advisory locks (`pg_advisory_lock` and friends) are kept in the same lock table.
- **Deadlock detection.** Waiters form a wait-for graph; a waiter that has waited longer than `deadlock_timeout` (1 s) starts a cycle search, and the youngest transaction of a cycle is aborted with SQLSTATE `40P01`; across nodes, the graph is found by edge chasing through the transaction records. Serialization failures are `40001`; both are retried by `transact` and `@Transactional`.
- **Clock uncertainty.** Nodes measure their clock offset through the membership protocol; a node whose offset exceeds the configured bound leaves the cluster. This is library code over `time.Instant` and needs nothing new from the language.
- **Errors.** Every cross-node step returns `Result<_, RemoteError>` ([29.6](../../spec/29-distributed-execution.md#296-failure)). Retries are explicit and keyed: the transaction coordinator is `@Idempotent` only where the protocol makes it so, and the compiler shows every place where a lost reply must be handled.

### 3.5 Query engine

- **Parser and planner** written in Dovy: SQL to a logical plan, then a cost-based optimizer (join ordering, predicate push-down, index choice across B-tree-like ranges, vector and geo indexes).
- **Execution is vectorized**, on column batches of about 1,024 rows, with each operator a tight loop over `List<i64>`, `List<f64>`, `List<u8>` and so on, which Dovy keeps flat and free of reference counting ([27.4](../../spec/27-performance.md#274-checks-that-cost-nothing-in-hot-loops)). `--explain` and the `perf-hot-loop` lint keep those loops honest.
- **No code generation at run time.** Dovy ships no JIT ([23.1](../../spec/23-targets-and-execution.md#231-execution-model-no-virtual-machine)), so operators are specialized at compile time instead: generics are monomorphized per column type ([F16](../../spec/design-foundations.md)), and compile-time evaluation ([13](../../spec/13-annotations-and-comptime.md)) generates the operator variants for each type and null-handling case. This is how vectorized engines without a JIT already reach the speed of compiled ones.
- **Distributed plans.** A plan is cut into fragments placed near their ranges. Fragments run with `node.run` or `scope.spawn(on = ...)`, and batches flow between them on cluster channels, so backpressure, cancellation of the whole query when the client leaves, and deadlines all come from [29.4](../../spec/29-distributed-execution.md#294-remote-tasks) and [29.7](../../spec/29-distributed-execution.md#297-channels-across-machines) without database code.
- **Batch work** (index builds, backfills, analytics over a snapshot) uses `distributed()` pipelines ([29.10](../../spec/29-distributed-execution.md#2910-data-parallel-work-on-a-cluster)), which recompute lost partitions on their own.
- Each query runs inside an `Arena` for its plan and intermediate structures; only results leave it, through `arena.export`.

### 3.6 Vector search

- Vectors are stored in the same ranges, as fixed-size values in column batches.
- **Distances** (L2, inner product, cosine) are `Simd` loops with `fma`, on `f32`, on `f16` and `bf16` converted lane by lane, and on `i8` with the dot-product instructions of the CPU (VNNI, SDOT). Half-precision types came from gap [G1](README.md#g1-half-precision-and-8-bit-number-types).
- **HNSW** graphs are kept as flat adjacency arrays (`List<u32>` per level), never as objects that point at each other, so traversal does no reference counting and no cycle collection ever sees the graph.
- **IVF-PQ** for indexes that do not fit in memory, with codebooks trained by k-means over a sample; the training is a `distributed()` pipeline.
- **Filtered search** walks the graph with a bitmap of allowed rows from the SQL predicate, or switches to an exact scan when the filter is selective; the planner chooses.
- **GPU builds** of large indexes through `@Kernel` and `tensor` once the GPU backend exists (Phase 5); the engine runs without a GPU.

### 3.7 Geospatial

- Geometries in WKB, with cell coverings computed on insert. Cell ids are `u64` and become ordinary keys, so a region query is a set of range scans the rest of the engine already knows how to distribute.
- Exact predicates (orientation, containment) use robust floating-point with error bounds, falling back to exact arithmetic from `math` when the bound is not met.
- An R-tree per range for polygon-heavy tables.

### 3.8 Interfaces

- PostgreSQL wire protocol over `net` with TLS, one fiber per connection.
- HTTP/JSON and gRPC (`http`, `grpc` modules) for the document, vector and admin APIs.
- An embedded mode: the same engine as a Dovy package with no network, for tests and edge devices.

## 4. Testing and correctness

Correctness is the product, so the test plan is part of the design.

- **Deterministic simulation from the first commit.** Every component runs inside `test.cluster` ([29.11](../../spec/29-distributed-execution.md#2911-observability-debugging-and-testing)) with a seeded network, the virtual clock and injected faults; a failure prints its seed and replays exactly. A database also needs a **simulated disk** that tears writes, loses data written but not synced, returns read errors and fills up: gap [G8](README.md#g8-simulated-storage-in-tests).
- **Linearizability and isolation checkers** over recorded histories (in the manner of Knossos and Elle), run against the simulated cluster on every merge.
- **Transaction and lock tests.** For each isolation level, a test per anomaly showing it forbidden (or, where the level allows it, observed); row locks of every strength against each other and against writers, table-lock conflict matrices, `nowait`, `skip locked`, `lock_timeout`, savepoint release, advisory locks; deadlocks of two, three and many transactions, across tables and across nodes, each resolved by one abort; long randomized histories of concurrent transactions on fibers, with row and column tables mixed, checked by the isolation checker; row and column tables giving the same answers to the same generated queries.
- **Property tests** ([19](../../spec/19-testing.md)) for the storage engine against a model (`SortedMap`), for the SQL engine against SQLite on generated queries, and for vector search recall against exact search.
- **Benchmarks** as gates, like the language's own ([27.9](../../spec/27-performance.md#279-benchmark-gates)): YCSB, TPC-C, TPC-H, ANN-benchmarks recall and throughput, and a geo workload. They join the language's benchmark suite as real-world workloads.

## 5. Language, compiler and runtime features it needs

| Need | Spec | Roadmap phase | Needed by milestone |
|---|---|---|---|
| Fibers, scheduler, channels, `shared class` | [11](../../spec/11-concurrency.md) | 1 (done) | D1 |
| Lock proofs, preemption, work stealing | [11.1](../../spec/11-concurrency.md#111-fibers), [11.6](../../spec/11-concurrency.md#116-shared-class) | 1 (done) | D1 |
| Packages, `dovy test`, `dovy fmt` | [12](../../spec/12-modules-and-packages.md), [19](../../spec/19-testing.md) | 1 | D1 |
| Annotations and compile-time evaluation (operator specialization, `@Derive(Binary)`) | [13](../../spec/13-annotations-and-comptime.md) | 1 | D1 |
| C interop (zstd, LZ4, optional bindings) | [15.2](../../spec/15-interop.md#152-c) | 1 | D1 |
| `inout`, `Arena`, `use` | [3.4](../../spec/03-bindings-and-functions.md), [10.10](../../spec/10-memory.md#1010-allocation) | 1 | D1 |
| LLVM release builds, PGO, `--explain` | [27.3](../../spec/27-performance.md#273-the-release-backend) | 2 | D1 |
| `Simd<T, N>` | [27.5](../../spec/27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release) | 2 | D1 |
| `io_uring` networking, TLS, HTTP, gRPC | [17](../../spec/17-standard-library.md), [27.10](../../spec/27-performance.md#2710-web-and-io) | 2 | D1 |
| Durable file I/O, zero-copy views, optimistic reads, budgets, half floats | Gaps G1 to G5 | 2 | D1 |
| Cluster runtime: membership, `Remote<T>`, cluster channels, transfer checks, `test.cluster` | [29.2](../../spec/29-distributed-execution.md#292-nodes-and-the-cluster) to [29.8](../../spec/29-distributed-execution.md#298-code-identity-and-rolling-upgrades), [29.11](../../spec/29-distributed-execution.md#2911-observability-debugging-and-testing) | 4 | D2 |
| Simulated disk, custom placement | Gaps G7, G8 | 4 | D2 |
| `Replicated` at database scale, leases | [29.9](../../spec/29-distributed-execution.md#299-agreement-leases-leaders-and-replicated-state), gap G6 | 5 | D3 |
| Distributed pipelines | [29.10](../../spec/29-distributed-execution.md#2910-data-parallel-work-on-a-cluster) | 5 | D3 |
| `tensor`, `gpu`, `@Kernel` for GPU index builds | [27.6](../../spec/27-performance.md#276-tensors), [27.7](../../spec/27-performance.md#277-gpu-programming) | 4 | D3 (optional) |

## 6. Milestones

Each milestone ends in something usable, like the roadmap's phases. D1 and D2 are Dovy-DB, the first product of the Ecosystem and step 5.1 of the roadmap's Phase 5; D3 follows the phases it depends on.

| Milestone | Starts after | Delivers |
|---|---|---|
| **D1. One node** | Phase 3 (it is Phase 5) | The core and its modules (2.1); storage engine with WAL, MVCC and compaction; SQL subset over the PostgreSQL protocol; documents and key-value; graphs and time series; hot backup with point-in-time recovery (2.2); exact and HNSW vector search; geo cells; embedded mode; simulation tests and benchmarks for one node |
| **D2. Sharded and replicated** | Phase 5's cluster runtime and consensus | The cluster module: range sharding over many nodes, Raft per range on `cluster.consensus`, serializable transactions across ranges and nodes, distributed query execution, range moves, gateway nodes, hot backups consistent across nodes |
| **D3. Complete** | Phase 8, and Phase 5 for GPU builds | Follower reads, online schema changes, IVF-PQ and GPU index builds, distributed analytics |

The consensus work of D2 is the same work as the roadmap item "replicated state and leases", which moved into Phase 5 with the database: the database is its first and most demanding user, so building them together makes each piece count twice.

## 7. Risks

| Risk | Mitigation |
|---|---|
| Reference counting on hot paths of the storage engine | Keep data in `Bytes` slices and flat value arrays, never in object graphs; `--explain` and the `perf-hot-loop` lint as gates |
| Latency spikes from cycle collection | Index structures hold no class references (flat arrays), so the collector has nothing to scan there |
| Raft and transactions are notoriously hard to get right | Deterministic simulation with fault injection from day one, history checkers on every merge |
| Scope: a production database is a multi-year effort | Milestones that each end in a usable product, and the engine doubles as the reference workload of the cluster runtime |

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the documentation.
