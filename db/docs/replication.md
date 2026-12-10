# Replication and distribution

> Status: specified on 2026-12-10. Built on the cluster runtime and `cluster.consensus`; it lands with Phase 4's replication and D2 rows of the [roadmap](../../spec/roadmap.md).

Dovy-DB has **one** replication design, not a menu of topologies: the key space is split into ranges, each range is copied on `factor` nodes (3 by default) and kept identical by its own Raft group, and ranges balance themselves across the nodes. Everything else is a consequence of the numbers.

## One design, every size

| Cluster | What it is | Like |
|---|---|---|
| 1 node | An ordinary database; nothing is replicated | SQLite, a single PostgreSQL |
| `nodes == factor` (3 or 5) | Every node holds a full copy of the whole database, kept in sync by consensus, with automatic failover | A PostgreSQL or MySQL primary with synchronous replicas and automatic failover |
| `nodes > factor` | Each node holds about `factor / nodes` of the data; ranges split by size and load and move to keep nodes even; a node that joins receives ranges, a node that leaves or dies has its ranges copied elsewhere | Cassandra's balancing, but with serializable transactions |

So "full copy" and "Cassandra-style" are not two modes to choose between: a three-node cluster with factor 3 is the full-copy case, and adding a fourth node turns it into the balanced case without any migration or configuration. Nobody declares shard keys or shard counts.

Each commit is acknowledged once a majority of its ranges' replicas has it on disk, so it survives the loss of any minority of nodes. Each range's leader serves current reads under its lease; transactions are serializable across ranges and nodes. Placement rules (`zones = 3`, `region = eu`) spread replicas over failure domains. A table written in key order (timestamps, sequences) can hash-prefix its keys so its writes spread over ranges instead of landing on one.

## Why this design

- **One mechanism.** A primary with streaming replicas, a consensus group and a sharded cluster are usually three protocols with three failover stories. Here they are one, tested once, and growing from one to the next is a number change.
- **No lost commits on failover.** Asynchronous replicas lose the commits they had not received when the primary dies. Majority acknowledgement does not, and it costs one round trip to the nearest majority, which group commit amortises.
- **Balance without eventual consistency.** Cassandra balances data automatically but gives up transactions; ordered ranges replicated by Raft balance the same way, keep range scans on few nodes, and keep serializable transactions.

## Read replicas

The one addition: a **read replica** is a non-voting member (a Raft learner) of every range, or of the ranges of chosen tables. It receives the same log, never counts toward acknowledgement (so a slow or distant replica never slows commits), and serves read-only transactions. It is how reads scale out and how another region gets a nearby copy.

- **Read your own writes:** every commit returns a commit token; a read with `at_least(token)` waits until the replica has applied it.
- **Bounded staleness:** `max_staleness(5s)` answers from the replica only if it is at most that far behind, otherwise from the leader.
- **Lag** is exposed as metrics and in `dovy db status`, with an alert past a threshold.
- A read replica can be **promoted** to a voting member, for example to move a region's majority.

## Change feed

`changes(since = token)` streams every committed change, with its commit token, in commit order, for caches, search indexes and event pipelines. It reads the same log the replicas do.

## Later, if needed

Delayed replicas (a copy kept an hour behind to undo mistakes; point-in-time restore from backups covers this today), logical replication of chosen tables into another database (the change feed is its building block), and cascading replicas. They fall out of the same log and are left for when someone needs them.

## What is guaranteed and tested

- An acknowledged commit survives the loss of any minority of each range's voters.
- No replica, voting or not, shows a state the database did not have: whole commits, in commit order.
- Encrypted databases ([security.md](security.md)) stay encrypted on every copy: log records travel sealed, and each node unwraps its data keys with its own master key.
- Simulation tests (crashes, partitions, disk faults, clock drift, replayable from a seed) check these; a failover test kills leaders under load; a balancing test grows a cluster from 3 to 6 nodes and back under load and checks that no commit is lost and data stays even.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
