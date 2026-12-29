# Operations

What there is to set, watch and plan for when Dovy-DB runs for real, on one node or a cluster. What is not built yet is listed at the end, so that nothing here promises more than the code does.

## Configuration

One node's engine takes `Options` when it opens (`Database.open(dir, options)`, and the same `options` on `ReplicatedDatabase.start` and `ClusterDatabase.start`):

| Option | Default | What it does |
|---|---|---|
| `memtableBytes` | 32 MiB | Writes kept in memory, and in the log, before they are written to a table file. More means fewer merges, and a longer replay when the database opens after a crash |
| `maxTables` | 4 | The number of table files that starts a compaction |
| `backgroundMerges` | on | Writes table files and merges them in fibers of their own, beside the commits. Commits wait only when the disk falls behind: when the memtable reaches twice `memtableBytes` while the last one is still being written, or the tables reach three times `maxTables` |
| `rowCacheBytes` | 64 MiB | Values read lately, kept where sessions find them without asking the engine ([What a statement costs](statement-cost.md)); 0 keeps none |
| `blockCacheBytes` | 32 MiB | Decoded table blocks kept in memory, shared by the database's tables |
| `archive` | none | A directory that receives every finished log segment, for point-in-time recovery ([Backup and restore](backup-and-restore.md)) |
| `encryption` | none | Encrypts the whole database at rest; tables, collections, columns and fields can also be encrypted on their own ([Security](security.md)) |

A replicated or clustered node also takes:

| Setting | Default | What it does |
|---|---|---|
| `RaftConfig.electionTicks` | 10 ticks of 20 ms | How long a follower waits for its leader before it stands for election (randomized up to twice this) |
| `RaftConfig.maxDriftPpm` | 500 | The assumed bound on the rate drift between nodes' clocks; leases end early by it |
| `commitTimeout` | 10 s | How long a commit waits for a majority before it fails with `08007`, its outcome unknown |
| `keepEntries`, `compactEvery` | 10,000 entries, 30 s | Applied log entries kept per range, and how often the logs are trimmed; a replica further behind copies the range from its leader |
| `resolveAfter` | 5 s | How old a transaction's intents must be before a range leader settles them from the anchor (cluster only) |
| `expireEvery` | 1 min | How often range leaders remove rows that expired (cluster only); readers stop seeing them at once either way |
| `splitAbove`, `splitLoad`, `splitEvery` | off, off, 10 s | Automatic splits of a range by rows or by requests a second (cluster only) |

## Durability

A commit is acknowledged once its log record is synced: on one node, by the node's write-ahead log (commits that arrive during a sync share the next one, and reads do not wait: [how the log is synced](log-sync.md)); on a replicated database or a cluster, by the Raft log on a majority of the range's replicas. The engine applies agreed entries without syncing them on its own, because the Raft log can replay them. The log keeps `keepEntries` entries past the last durable apply.

## Watching it

- **`db.stats(range)`** gives a range's rows, bytes and recent requests a second, from its leader. Use it to see hot or growing ranges before the automatic splits and `rebalance` act on them.
- **`ReplicatedDatabase` and `ClusterDatabase`** say whether this node leads (`isLeader()`, `leads(range)`) and how far it has applied (`applied(range)`). A read replica also reports how far it is behind its leader.
- **The change feed** (`Database.changes(since)`) streams every commit in order, with its writes and wall time, for audit trails, caches and copies into other systems.
- **Backups** report what they wrote and verify what they read back ([Backup and restore](backup-and-restore.md)). A scheduled backup (`BackupSchedule.start`) that fails calls its `alert` with the error.
- **Errors carry PostgreSQL SQLSTATE codes.** For example: `40001` (serialization; retry), `40P01` (deadlock victim; retry), `55P03` (lock not available), `55006` (the database directory is already open), `08006` (no reachable leader), `08007` (outcome unknown) and `XX001` (damaged data, reported and never read as data). Drivers and tools that understand PostgreSQL understand these.

## Capacity

- **Disk.** Plan for the data, plus the log kept for `keepEntries` entries per range, plus a level of table files being compacted. With an archive, the archive grows with every finished segment until retention removes it. Commits wait, or fail with `53100`, while the disk is full.
- **Restarts.** Run `dovy-db` under a supervisor, such as systemd with `Restart=on-failure`: it ends when its disk returns errors.
- **Memory.** Plan for the memtable (twice, while one is being written out), the block cache, the row cache and, on a cluster, the in-memory tail of each range's Raft log.
- **Nodes.** Each range needs a majority of its replicas. A factor of 3 survives one lost node per range, and 5 survives two. Readers can be added as read replicas without changing the majority.

## Not built yet

Metrics and traces exported to the observability stack of chapter 24, configuration from files and the environment with `dovydb` keys, a command-line tool for these operations, online changes of `Options`, incremental backups of a cluster, and direct I/O for the log.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
