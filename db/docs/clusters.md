# Clusters

A Dovy-DB cluster keeps one database on several nodes. Its keys are cut into ranges. Each range is replicated by its own Raft group on as many nodes as its replication factor asks, and transactions are serializable across ranges and nodes. The design and its reasons are in [Replication](replication.md); this part is about running one.

## Starting nodes

Every node runs the same program. It joins the cluster runtime (chapter 29 of the specification), then opens its copy with the same peers and the same first layout:

```kotlin dovy
import cluster
import cluster.{ClusterConfig}
import cluster.consensus.{RaftPeer, RaftConfig}
import dovydb_cluster.{ClusterDatabase, Layout}

let on = cluster.join(ClusterConfig(name = "db-1", seeds = ["10.0.0.1:7700"]))?
let peers = [RaftPeer(1, node1), RaftPeer(2, node2), RaftPeer(3, node3)]
// Four ranges, cut at "k", "k2" and "t", each on 3 of the nodes.
let layout = Layout.spread(["k".bytes(), "k2".bytes(), "t".bytes()], [1, 2, 3], factor = 3)
let db = ClusterDatabase.start("/var/lib/dovydb", on, 1, peers, layout)?
```

- **`Layout.spread(splits, nodes, factor)`** cuts the key space at `splits` and places each range on `factor` nodes, starting each range one node further along so the copies spread evenly. With as many nodes as the factor, every node holds everything: the full-copy case of [Replication](replication.md).
- **The first layout matters only once.** After the first start, each node reads its ranges from its own logs, and the layout others learn comes from the ranges' agreed entries (splits, moves, replica changes), newest generation first.
- **A node with no ranges is a gateway.** It takes transactions and SQL sessions and sends each read and each commit to the ranges' leaders.

`start` also takes the knobs for log compaction (`keepEntries`, `compactEvery`), for automatic splits (`splitAbove` rows, `splitLoad` requests a second, looked at every `splitEvery`); a busy range is split at the middle of the keys its leader was asked for, or, when more than half of them name one key, just before and just after that key, so the hot key has a range of its own that `rebalance(by: Balance.Load)` can move, for intent resolution (`resolveAfter`) and for the time a commit waits for a majority (`commitTimeout`).

**`spreadLeads`** (on in the `dovy-db` server) has a node hand the lead of a range to a replica that serves fewer requests, one range at a time. Only the leader of a range works for its reads and prepares its commits, so without it one node of three may do the work of all.

## What nodes bring

A cluster keeps the data and goes on answering when a machine is lost. It does not make inserts faster: each one is copied to three nodes, and takes them together about 7 times the processor time it takes one node by itself ([measured](../../bench/results/2026-12-29-dovy-db-vs-postgres-linux-x64.md) on one computer).

## Keys that grow

A table whose primary key is one whole number column keeps its rows in the order of that key. Other tables keep their rows in the order they were inserted, and each key in the order of its values. A table that only grows, or a key that is a counter or a time, is then always written at its end: in one range, on one leader, however many nodes there are. Splitting that range does not help, since the next key goes after the last one again. As long as that leader keeps up, this costs nothing. When it does not, keys at random (`uuid`, or a number at random) share the work: on five small nodes [measured on one computer](../../bench/results/2026-12-29-dovy-db-vs-postgres-linux-x64.md), 1,826 inserts a second against 1,097 with growing keys.

If the keys must grow, a table can be made with `spread`:

```sql
create table events (id bigserial primary key, at timestamptz, body text) with (spread = 16);
```

- **What it does**: rows go to 16 parts in turn, apart from their primary key, and each entry of a primary key, unique constraint or index to the part a checksum of its value gives. Each part has an end of its own, and busy parts are split onto ranges that different nodes lead.
- **What it costs**: nothing for a read by key, which finds its part from the value. An insert writes its row and its keys in parts that may be in different ranges, and is then a two-phase commit: on five small nodes [measured on one computer](../../bench/results/2026-12-29-dovy-db-vs-postgres-linux-x64.md), a spread table took 687 inserts a second where one that was not took 1,097. Measure before you choose it. Rows read without `order by` come part after part, not in the order they were inserted.
- **How many**: a few times the number of nodes, 64 at most. It is chosen when the table is created and stays. Only row tables can be spread.
- **When to leave it out**: on one node it brings nothing, and on a cluster nothing as long as one leader keeps up.

## Transactions and SQL

`db.begin()` gives a `ClusterTransaction` with `get`, `scan`, `put`, `delete`, `commit` and `rollback`. `db.transact { t -> ... }` runs a body and retries it on `40001`. Every cluster transaction is serializable:

- Reads go to the range's leader. The leader answers under its lease, or after a round a majority acknowledged, and only once it has applied every commit made before the read.
- A commit in one range is one Raft entry. Across ranges it is a two-phase commit: prepares to every range, then decisions, with the first written range as the anchor that holds the outcome.
- A transaction that cannot commit because another got in the way fails with `40001`. Cluster transactions never wait on locks: `for update` and table locks are accepted and change nothing, because commit-time validation already gives the same guarantee.

SQL runs on a cluster unchanged: `Session(db)` takes any `Store`, and `PgServer.start(db, ...)` serves the PostgreSQL wire protocol from any node. Aggregates are folded on the range leaders where the rows are, and joins run where the rows are. A statement with one join of two tables on equal columns of one type is repartitioned: every node that holds ranges takes a share of the join values (a CRC-32C of the value's encoding, modulo the number of nodes), asks each range's leader of both tables for the rows of its share only, and joins them by hash; the node that asked gets back only the joined rows, and every span the shares read counts for the transaction's serializable check. Joins of other shapes push the key set of one side down to the other's ranges, then join by hash on the node that asked.

A sequence, and so a `serial` or identity column, gives its numbers apart from the transaction that asks, as PostgreSQL does: inserts from every node never wait for each other or fail over a number, and a transaction that rolls back leaves a gap. Each node takes them in blocks, so rows inserted on two nodes are not numbered in the order they came.

## Growing, shrinking and balancing

| Call | What it does |
|---|---|
| `db.addNode(peer)` | Makes a new node known to this one; ranges can then be placed on it |
| `db.rebalance(by = Balance.Size)` | Moves ranges from the fullest nodes to the emptiest, by bytes (`Balance.Size`), by requests served (`Balance.Load`) or by count (`Balance.Ranges`); gives the number of moves |
| `db.drain(node)` | Marks the node as leaving and moves every range off it; ranges are never placed on a leaving node |
| `db.move(range, from, to)` | Moves one replica: the new node copies the range from its leader, then joins its group by joint consensus |
| `db.addReplica(range, to)`, `db.removeReplica(range, from)` | Changes one range's replicas |
| `db.replicate(start, end, factor)` | Sets the replication factor of a span of keys; SQL `alter table t set replicas = 5` does this for a table |
| `db.keepOn(start, end, group, factor)` | Keeps a span of keys on the nodes of one group, and nothing else there; SQL `alter table t set node_group = 'side'` ([why and how](queues-expiry-counters.md#on-nodes-of-their-own)) |
| `db.split(range, at)` | Splits a range at a key; the halves keep their rows and their versions |
| `db.stats(range)` | Rows, bytes and recent load of a range, from its leader |

### By themselves, as nodes join and are lost

Each node joins the cluster with `labels = databaseLabels(id)` (the label `dovydb` and its Raft id, and its group if it has one) and calls `db.rebalanceOnMembership(grace, every, by)`. Then nobody calls the steps above by hand:

- **A node joins.** Every node learns its address (`addNode`), and the coordinating node, the live database node with the smallest id, rebalances by `by` (`Balance.Ranges` by default), so the new node takes its share of the ranges.
- **A node is lost** for `grace` (10 seconds by default) without coming back. The coordinating node drains it: each range it held gets a new replica on the live node holding the fewest ranges and drops the lost one, so every range has its replication factor again. A node that restarts, or is cut off for less than `grace`, moves nothing. A node cut off or frozen for more than about a second can stay excluded by the others after it returns: restart it to bring it back.

To restart every node, stop and start one after the other, each once the one before serves again. To replace nodes, also one at a time: start the new node with `--join` and an id no node had, stop the old one, and wait until its copies are made again, which takes `--lost-after` plus the time to copy its data. Stopping the next node sooner can leave a range without a majority; it serves again once that node is started again.

A range keeps serving while it is repaired as long as a majority of its replicas is alive, so a range that must survive a lost node needs three replicas. Until the members' views agree, two nodes may both coordinate; a move already made does nothing, so the work is safe to run twice. The watch is `cluster.rebalancing` of the standard library (29.6), which Dovy-Cache and Dovy-Stream use for their shards and partitions too. Tested by a node that joins under writes and takes its share, then a node lost under writes whose ranges come back to three replicas on the others, with every acknowledged commit on every live node.

A node told about a split or a move after a client used the old layout answers `MOVED`. The client learns the new layout and the transaction fails with `40001`, so `transact` runs it again.

## The catalog on every node

Each node holds the descriptions of the tables, the rights and the roles in memory, so a statement asks no other node for them. A change made on one node is told to the others before the statement that made it answers.

- **A change of the catalog** (`create`, `alter`, `drop`, `grant`...) is a commit on every range, which gives the catalog a new number there. It needs a majority of every range, not only of the ranges of its table.
- **Any other commit** says the number it worked with. A range that knows another one refuses it, and the statement runs again with the new catalog (in a transaction block, it fails with `40001`). A node that could not be told of a change writes nothing by the old catalog; it finds out within a second.

## What a read costs

A statement that only reads goes through no log. One key, or a scan inside one range, is one call to the leader of its range. A statement that made several calls then asks each range once whether what it read still holds, and runs again when it does not: what it answers was all true at one moment.

## Failures

- **A replica's node is lost.** Its ranges keep a majority as long as fewer than half of each range's replicas are gone, and with `rebalanceOnMembership` their lost replicas are made again on the live nodes. A range that lost its leader elects another within an election timeout. Clients follow the new leader by the hints in each answer.
- **A coordinator is lost between prepare and decision.** The prepared ranges keep its intents. After `resolveAfter`, each range's leader looks up the outcome on the anchor. If the anchor has no decision yet, the leader aborts the transaction there first, so the outcome is decided exactly once.
- **No majority answers in time.** A commit fails with `08007`: its outcome is unknown, and it may still apply. A leader cut off from the others stops answering reads when its lease ends.
- **A replica falls behind the trimmed log.** The leader sends a snapshot marker, and the replica copies the range from it.
- **A node freezes or is cut off, then answers again.** It comes back by itself and catches up from its log, whether it was away for a moment or lost for long enough to be drained; in that case it is given ranges again. A node you drained stays drained, and one whose id another node took meanwhile stays out.
- **A node's disk is full.** The node waits, the others go on, and it catches up once there is room.
- **A node's disk returns errors.** The node ends with a message and exit code 1, and the others go on. Let a supervisor start it again: it reads what the disk really holds and takes the rest from the others. In a program of yours, `db.failure()` waits for this and says why.
- **A node restarts.** It reopens its Raft logs and its engine, skips the entries it had applied, and catches up. A node that comes back under a new address joins as a new member.

These cases are tested on real clusters over loopback, with partitions and crashes injected, and over the simulated network and disks of chapter 29.11 ([What is guaranteed and tested](replication.md#what-is-guaranteed-and-tested)).

## Upgrades

Update a cluster one node after the other: stop a node, start it with the new version on the same data and the same address, wait until it answers, then take the next one. Old and new nodes serve together meanwhile.

- **From 0.5 to 0.6:** the new nodes write only what the older ones read. Within a few seconds after the last node was updated, the cluster turns on what is new in 0.6 by itself: the catalog on every node, and [rows kept by their primary key](storage-format.md#rows-and-their-keys) in tables created from then on. All its nodes must be up for that. Until then, `create table ... with (spread = n)` is refused with `0A000`.
- **Going back:** a node can return to 0.5 as long as one node of the cluster still runs it. Once all of them run 0.6, none can go back, and a node of 0.5 can no longer join.

A node refuses a call that its version cannot read as `Incompatible`, instead of misreading it.

Tested by three nodes of 0.5.4 under load, replaced one at a time, with tables made, changed and dropped on nodes of both versions at each step: no acknowledged row was lost ([testing](testing.md)).

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
