# Replication and distribution

> Status: specified on 2026-12-10. The full-copy case runs: `db/replica` (`ReplicatedDatabase`) keeps the whole database on 3 or 5 nodes as one Raft group over the cluster runtime, and is tested with three nodes in one process (writes reach every replica, replicas refuse writes with 25006 and name the leader, concurrent transfers keep their total on every replica, and no acknowledged commit is lost when the leader's node goes). Raft logs are kept on disk under the database's `raft/` folder, and a replica that restarts at the same address keeps its copy, skips the entries it applied (each replica stores its applied index in the same commit as the entry's writes) and catches up. Read replicas run as Raft learners (`RaftPeer(id, node, learner = true)`): they apply every commit, never vote, lead or take a write (25006), and serve read-your-writes by waiting for the commit token the leader returned (`waitFor(token)`); `behind()` tells how many agreed entries they have not applied. The replication factor changes online from the leader: `addReplica(RaftPeer(id, node))` (the new node starts with `join = true` and catches up from the log), `removeReplica(id)`, and `promote(id)` for a read replica; the members' nodes are agreed like a commit first, then the membership changes by joint consensus. Still to come: seeding a new replica from table files once Raft logs are compacted, a factor per table (it needs ranges), ranges and balancing (D2). See the [roadmap](../../spec/roadmap.md).

How a commit is replicated: the transaction runs on the leader's copy as on one node; at commit the leader validates it (`Transaction.prepare`), proposes its writes to the group, and once a majority holds them every replica applies them in log order (`Database.applyWrites`). Commits pass one at a time through the leader's commit gate, so each is validated against every commit agreed before it, and a new leader first commits an empty entry of its term so it never validates against a state it has not caught up to.

Dovy-DB has **one** replication design, not a menu of topologies: the key space is split into ranges, each range is copied on as many nodes as its replication factor (3 by default, set per database and per table) and kept identical by its own Raft group, and ranges balance themselves across the nodes. Everything else is a consequence of the numbers.

## One design, every size

| Cluster | What it is | Like |
|---|---|---|
| 1 node | An ordinary database; nothing is replicated | SQLite, a single PostgreSQL |
| `nodes == factor` (3 or 5) | Every node holds a full copy of the whole database, kept in sync by consensus, with automatic failover | A PostgreSQL or MySQL primary with synchronous replicas and automatic failover |
| `nodes > factor` | Each node holds about `factor / nodes` of the data; ranges split by size and load and move to keep nodes even; a node that joins receives ranges, a node that leaves or dies has its ranges copied elsewhere | Cassandra's balancing, but with serializable transactions |

So "full copy" and "Cassandra-style" are not two modes to choose between: a three-node cluster with factor 3 is the full-copy case, and adding a fourth node turns it into the balanced case without any migration or configuration. Nobody declares shard keys or shard counts.

Each commit is acknowledged once a majority of its ranges' replicas has it on disk, so it survives the loss of any minority of nodes. Each range's leader serves current reads under its lease; transactions are serializable across ranges and nodes. Placement rules (`zones = 3`, `region = eu`) spread replicas over failure domains. A table written in key order (timestamps, sequences) can hash-prefix its keys so its writes spread over ranges instead of landing on one.

## The replication factor

As in Cassandra, the replication factor says how many copies of the data exist, and it is set at two levels:

- **Per database**: `create database shop with (replication = 3)`, or `Options(replication = 3)` when embedding a cluster member. Every table, collection and index inherits it.
- **Per table or collection**: `create table audit (...) with (replication = 5)`; `alter table audit set replication = 5` changes it **online**. Raising it adds replicas to the object's ranges (seeded from table files, then caught up from the log) before they count as voters; lowering it removes replicas once the others hold every commit. Reads and writes go on throughout.

An odd factor is advised, since a group of `f` voters survives `(f - 1) / 2` lost nodes and a fourth voter adds no tolerance over three. A factor larger than the number of nodes is refused, and the placement rules (zones, regions) say where the copies go. Read replicas are counted apart, per database or per table (`with (read_replicas = 2, region = us)`), since they never vote.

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

Done on one node and on each replica: `Database.changes(since = token, capacity = 1024)` gives a `ChangeFeed` whose `next()` returns each commit (`ChangeEvent`: commit token, wall-clock time, writes with values as written, decrypted) once, in commit order: first what the log still holds after the token, then each new commit. A reader that falls a channel's worth behind is dropped by the engine and starts again from the log after its last token, so a slow consumer never slows commits and never misses or repeats one. A token older than the log (segments are dropped after a flush unless an archive keeps them) fails with SQLSTATE 55000: start again from a backup. Tokens are per replica for now; one token for the whole group comes with ranges.

## Later, if needed

Delayed replicas (a copy kept an hour behind to undo mistakes; point-in-time restore from backups covers this today) and cascading replicas. Copying chosen tables, columns or a query's result into another database, such as the database of another service, is a feature of its own: [Replicating between databases](cross-database-replication.md). They fall out of the same log and are left for when someone needs them.

## What is guaranteed and tested

- An acknowledged commit survives the loss of any minority of each range's voters.
- No replica, voting or not, shows a state the database did not have: whole commits, in commit order.
- Reads through range leaders are linearizable: a leader answers only under its lease, or after a round a majority acknowledged, and only once it has applied every commit made before the read. An old leader cut off from the others stops answering when its lease ends.
- Encrypted databases ([security.md](security.md)) stay encrypted on every copy: log records travel sealed, and each node unwraps its data keys with its own master key.
- Simulation tests (crashes, partitions, disk faults, clock drift, replayable from a seed) check these; a failover test kills leaders under load; a balancing test grows a cluster from 3 to 6 nodes and back under load and checks that no commit is lost and data stays even.

## First cluster benchmarks

`dovy run --release db/bench -- cluster 2` runs three nodes in one process over loopback, every range on all three, against one node of the same engine with the same durability (Linux x64 cloud container, 2026-12-11):

| Workload | Size | Cluster of 3 | One node | Ratio |
|---|---|---|---|---|
| Commits in one range, from its leader (commits/s) | 1000 | 631 | 5914 | 0.10x |
| Commits across two ranges, two-phase (commits/s) | 1000 | 123 | | |
| Commits from 16 fibers (commits/s) | 1000 | 918 | 9507 | 0.09x |
| Point reads from a node that does not lead (reads/s) | 4000 | 9007 | 206527 | 0.04x |
| SQL group-by sum, folded on the leaders (queries/s) | 40000 | 10 | 18 | 0.55x |

A commit waits for the leader's and one follower's log syncs and two loopback round trips, so one writer is bound by latency; batching waiting proposals in the Raft service doubled the 16-fiber rate, and applies no longer sync on their own. Since then a leader sends its appends before syncing its own log (the followers write while it does), and each node applies the entries that arrive together in one local commit, which tripled the 16-fiber rate in development builds. What is left: pipelining appends instead of one round per ready batch, reads served by followers under the leader's lease, and parallel folding inside each leader.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
