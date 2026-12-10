# Replication and distribution

> Status: specified on 2026-12-10. Built on the cluster runtime and `cluster.consensus`; the parts land with Phase 4's replication and D2 rows of the [roadmap](../../spec/roadmap.md).

One mechanism, one log, several topologies. Every topology ships the same thing: the engine's commit log, and the engine's immutable table files to seed a new copy. A topology is a choice of **who may commit** and **who must have a commit before it is acknowledged**.

| Topology | Like | Writes | A commit is acknowledged when | Reads | Failover |
|---|---|---|---|---|---|
| **Distributed** (the default for a cluster) | Cassandra's balancing, CockroachDB, Spanner | Any node; each range's leader | A majority of the range's replicas has it | Any node, routed to the range | Automatic, per range |
| **Consensus group** (full copy on 3 or 5 nodes) | etcd, a PostgreSQL cluster under Patroni | The leader | A majority has it | Leader (current), followers (bounded staleness) | Automatic |
| **Read replicas** (streaming) | PostgreSQL streaming replicas, MySQL replicas | The primary | Chosen per primary, or per transaction: `local`, `remote_write`, `remote_apply` | Primary, or any replica at its lag | Manual promotion, or automatic with a consensus group behind the primary |
| **Delayed replica** | PostgreSQL `recovery_min_apply_delay`, MySQL `SOURCE_DELAY` | none | never waited for | At a fixed delay behind | Promotion to a chosen time, to undo a mistake |
| **Logical replication** (chosen tables, change stream) | PostgreSQL publications and subscriptions, MySQL binlog consumers, Debezium | The source | never waited for | The subscriber's own copy | none (the subscriber is a separate database) |

They combine: a distributed cluster or a consensus group can have read replicas in another region, which can have delayed replicas, and any of them can publish tables.

## Distributed: the default

A cluster starts with a replication factor (3 by default) and nothing else: no shard key, no shard count. The ordered key space is split into ranges, each replicated by its own Raft group on `factor` nodes. Ranges split when they grow past a size or take more than their share of load, merge when they shrink, and move to keep nodes even; a node that joins receives ranges, a node that leaves or dies has its ranges re-replicated elsewhere. Transactions are serializable across ranges. Placement rules (`zones = 3`, `region = eu`) spread replicas over failure domains. A table written in key order (timestamps, sequences) can hash-prefix its keys so writes spread over ranges.

## Consensus group: a full copy everywhere

A database small enough for one node can still survive the loss of nodes: it is one range covering the whole key space, one Raft group on 3 or 5 nodes. Commits wait for a majority, the leader serves current reads under its lease, followers serve reads at a staleness bound, and a lost leader is replaced in an election timeout (about a second). Growing into the distributed mode is splitting that range: nothing is migrated.

## Read replicas

A read replica is a full copy that follows a primary's log, as in PostgreSQL and MySQL. The primary is a single node or a consensus group (its leader streams); a replica can follow another replica (cascading), so a remote region gets one stream.

- **Seeding.** A new replica copies the primary's table files (or restores a backup) and then streams the log from that point; no dump and reload.
- **Acknowledgement**, per primary and overridable per transaction (`set commit_wait = ...`):
  - `local`: the primary's disk only (asynchronous replicas, the default).
  - `remote_write`: named replicas, or `any 1 of (a, b, c)`, have the record on disk.
  - `remote_apply`: they have applied it, so a read on them sees it.
- **Lag** is measured in commits, bytes and time, and exposed as metrics and in `dovy db status`; an alert fires past a threshold.
- **Consistent reads on a replica.** Every commit returns a commit token. A read with `at_least(token)` waits until the replica has applied it (read your own writes); `max_staleness(5s)` refuses to answer from a replica further behind.
- **Promotion.** `promote` turns a replica into a primary at the last commit it applied; with a consensus group as primary, a dead leader is replaced automatically and replicas follow the new one without rebuilding. A former primary that comes back is rewound to the promotion point from its own log, like `pg_rewind`, before it can follow.
- **Hot standby.** Replicas run read-only transactions at their applied snapshot, with the same isolation levels; long reads on a replica never block the primary.

## Delayed replicas

A replica with `delay = 1h` applies commits an hour after they were made. After a destructive mistake (`drop table`, a bad update), it is stopped and promoted at the commit just before, which is faster than restoring a backup and replaying the archive.

## Logical replication

A publication names tables, collections or other objects (or everything), optionally filtered by rows and columns. A subscriber, another Dovy-DB, applies the changes in commit order to its own objects, so it can have other indexes, other tables, and another schema version during an upgrade. The same stream is offered to programs as a change feed (`changes(since = token)`) with each change's commit token, for caches, search indexes and event pipelines. Conflicts on a subscriber that is also written to are reported per row, not resolved silently.

## What every topology guarantees

- A commit acknowledged under majority or `remote_*` acknowledgement survives the loss of the primary and of any minority of nodes.
- A replica never shows a state that the primary did not have: it applies whole commits in commit order.
- Encrypted databases ([security.md](security.md)) stay encrypted on every copy: log records travel sealed, and each copy unwraps its data keys with the master key given to it.
- The simulation tests (crashes, partitions, disk faults, clock drift, replayable from a seed) check these for each topology, and a failover test kills the primary of each topology under load.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
