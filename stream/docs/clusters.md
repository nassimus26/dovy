# Clusters

A Dovy-Stream cluster is a set of identical nodes running one binary. Each partition is a Raft group placed on some of them; partitions and replicas move by themselves when a node joins or is lost.

> **Status.** Replication works: each partition is a Raft group on its replicas, the metadata is a Raft group on every node, a lost leader is replaced by another replica, a restarted node catches up from its log, and replicas move by themselves when a node joins or is lost. Zones, leadership moved for balance, leaders balanced by load, and snapshots for a replica that falls behind a compacted log are planned. See [Status](status.md).

## Running a cluster

Each node runs the same command with its own id, its own cluster port, and the address of a node already running; it waits until `--nodes` nodes have joined, then serves:

```sh
dovy-stream --data /var/lib/ds1 --listen 0.0.0.0:9092 --node-id 1 --cluster 10.0.0.1:7000
dovy-stream --data /var/lib/ds2 --listen 0.0.0.0:9092 --node-id 2 --cluster 10.0.0.2:7000 --seeds 10.0.0.1:7000
dovy-stream --data /var/lib/ds3 --listen 0.0.0.0:9092 --node-id 3 --cluster 10.0.0.3:7000 --seeds 10.0.0.1:7000
```

A node added later to a running cluster starts the same way with `--join`, and `--nodes` counting it:

```sh
dovy-stream --data /var/lib/ds4 --listen 0.0.0.0:9092 --node-id 4 --cluster 10.0.0.4:7000 --seeds 10.0.0.1:7000 --nodes 4 --join
```

The node id is also the node's id in Kafka's metadata. Topics take their replication factor from the request (`--replication-factor 3`), or 3 (at most the nodes there are) when it is left out. Inside a Dovy program, `StreamServer.startCluster(db, cluster, id, peers, dir)` does the same on a cluster the program joined.

## What is replicated, and how

| What | Where | How |
|---|---|---|
| A partition's records | The partition's Raft group, on its replicas | A produce is proposed to the group by its leader; once a majority has the entry, every replica applies it to its own Dovy-DB, giving the batches the same offsets and making the same idempotence decisions. The leader answers the producer with what its apply decided |
| Retention and `DeleteRecords` | The partition's group | The leader decides the new start offset and proposes it; every replica applies it |
| Topics, their partitions' groups and replicas | The metadata group, on every node | Created and deleted through the group's leader, whichever node the client asked |
| Committed offsets, producer ids, brokers' addresses | The metadata group | The same |
| Consumer group memberships | The memory of the metadata group's leader, which coordinates every group | Members join again after a failover, as they do with Kafka |

An entry is applied only once a majority stored it, so everything a fetch can read is committed: the high watermark is the end of what the leader applied, and `acks=1` is acknowledged like `acks=all`. A node that keeps no replica of a partition learns its leader from the leaders themselves, which say every half second which groups they lead, so any node answers metadata for every partition.

## No separate controller

Kafka needs a controller quorum (KRaft, or ZooKeeper before it) to hold metadata. In Dovy-Stream, the cluster's metadata (topics, partitions, their placement and configuration) is itself a replicated state machine (`consensus.replicated`) on the cluster runtime, run by the same nodes. Membership comes from SWIM, so nodes find each other and notice failures without a coordinator.

## Placement

A topic's partitions are spread so that every node leads about the same number of them, and each partition's replicas are on different nodes, and on different zones when the nodes carry zone labels (`zones = 3`). Leaders are balanced by load, not only by count: a partition that takes more writes counts for more.

## Rebalancing

Every node watches the cluster's members (SWIM). The coordinating node, the live one with the smallest member id, makes the moves; any node can take over that role when it is lost.

- **A node joins.** It becomes a voter of the metadata group, and the coordinating node moves replicas onto it from the nodes keeping the most, one at a time, until no two nodes differ by more than one replica. A move adds the new replica first: the metadata records it, the new node opens the partition's group empty and replays the group's whole log, which rebuilds the partition with the same offsets and producer state, then the group's leader makes it a voter. Then the old replica goes: the leader removes its vote, the metadata records it, and the old node drops the group and deletes its copy. The partition serves producers and consumers throughout. *Planned:* moving leadership onto the new node, and a snapshot from tiered storage in place of the whole log.
- **A node is lost** for longer than a grace period (`--reassign-after`, 30 seconds by default). Each partition it held gets a new replica on the live node keeping the fewest, and the lost one is removed, so the replication factor comes back. A restart or a short cut within the grace moves nothing; a node that comes back later catches up the metadata, drops what it no longer keeps, and gets replicas again from the rebalancing.
- **A partition with no leader does not move.** Changing a Raft group's voters needs its leader, so a partition that lost a majority of its replicas keeps them until enough are back. With two replicas, losing either one stops the partition; three replicas keep serving through the loss of one, which is why 3 is the default.
- **Clients follow.** Producers and consumers learn the new leaders from metadata, as they do in Kafka; a request sent to a node that no longer leads a partition gets `NOT_LEADER_OR_FOLLOWER` and is retried at the new leader.
- **A move that stops halfway is finished later.** A move changes the metadata and the group's voters one after the other, and a node can be lost or a call time out between the two. Every topic records its replication factor, and every 5 seconds the coordinating node takes out the replicas a partition has beyond it (a lost node's first) and drains the lost nodes again, while each partition's leader brings its group's voters in line with the replicas the metadata gives it. A live replica never goes while another replica of the partition is on a lost node, and a node taken out keeps its copy until the group's final configuration has committed, so a group is never left without a majority of live voters.

Committed offsets live in the metadata, so consumer groups keep them when the partitions they read move.

## Failures

| Failure | What happens |
|---|---|
| A leader's node is lost | The partition's replicas elect a new leader within the election timeout; no acknowledged record is lost |
| A minority of a partition's replicas is lost | The partition keeps serving; the lost replicas are replaced after the grace period, on nodes that do not keep the partition yet |
| A majority of a partition's replicas is lost | The partition stops taking writes rather than lose acknowledged records, and resumes when a majority is back |
| A network partition | Only the side with a majority of a partition's replicas can elect its leader; an old leader cut off stops serving when its lease ends |

## Tested like the database

Today the cluster is tested by `stream/broker/src/cluster_test.dovy` (a fourth node joining and receiving replicas with their whole logs; a node lost for good, its replicas moved to the three left) and by four `dovy-stream` processes driven by Kafka 4.4's tools: one killed with `kill -9` under load, its replicas moved within the grace, all 60,000 records still read, then the node restarted and given replicas again.

It is also tested by deterministic simulations replayable from a seed (`stream/broker/src/sim_test.dovy`). Three brokers run in one process on `cluster.simulate`: a network that loses 2% of messages and delays and reorders the rest, and a simulated disk per node that tears unsynced writes on a crash. Under `deterministic(seed)` they share a virtual clock, so a minute of cluster time passes in about a second. Two producers write 120 numbered values into three partitions. Meanwhile one node is cut off and healed, then crashed, and a new node joins in its place. The test then checks that the replicas moved to the new node, that every replica ends with the same log, and that every acknowledged value is read back once, at the offset its producer was told. A value whose produce failed may be there or not, but only once. The same seed replays the same run to the millisecond in the same process. Across processes it does too, given the same `DOVY_HASH_SEED`, which fixes the order of hashed collections. The test runs six seeds, and a sweep of 36 more runs passed. The seeds found four bugs before this was written, all fixed:

- a move left halfway by a timeout;
- a live replica taken out while another replica was on a lost node;
- a voter change reported done before its final configuration committed;
- a Raft leader probing a returning node from what that node held before it left.

*Planned:* Kafka clients' own test suites against a three-node cluster that loses a node and keeps serving, then gains one and rebalances onto it.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
