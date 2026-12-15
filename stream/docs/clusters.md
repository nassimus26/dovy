# Clusters

A Dovy-Stream cluster is a set of identical nodes running one binary. Each partition is a Raft group placed on some of them; partitions and replicas move by themselves when a node joins or is lost.

> **Status.** Replication works: each partition is a Raft group on its replicas, the metadata is a Raft group on every node, a lost leader is replaced by another replica, and a restarted node catches up from its log. Moving replicas when a node joins or is lost, zones, leaders balanced by load, and snapshots for a replica that falls behind a compacted log are planned. See [Status](status.md).

## Running a cluster

Each node runs the same command with its own id, its own cluster port, and the address of a node already running; it waits until `--nodes` nodes have joined, then serves:

```sh
dovy-stream --data /var/lib/ds1 --listen 0.0.0.0:9092 --node-id 1 --cluster 10.0.0.1:7000
dovy-stream --data /var/lib/ds2 --listen 0.0.0.0:9092 --node-id 2 --cluster 10.0.0.2:7000 --seeds 10.0.0.1:7000
dovy-stream --data /var/lib/ds3 --listen 0.0.0.0:9092 --node-id 3 --cluster 10.0.0.3:7000 --seeds 10.0.0.1:7000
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

- **A node joins.** The coordinating node moves partition replicas onto it, through Raft membership changes (the new replica joins as a learner, catches up from the log or from tiered storage, then becomes a voter), and moves leadership onto it, until the load is even.
- **A node is lost** for longer than a grace period. Each partition it held gets a new replica on a live node, so its replication factor comes back. A restart or a short cut moves nothing.
- **Clients follow.** Producers and consumers learn the new leaders from metadata, as they do in Kafka; a request sent to a node that no longer leads a partition gets `NOT_LEADER_OR_FOLLOWER` and is retried at the new leader.

Consumer groups are rebalanced when the partitions they read move, without losing committed offsets.

## Failures

| Failure | What happens |
|---|---|
| A leader's node is lost | The partition's replicas elect a new leader within the election timeout; no acknowledged record is lost |
| A minority of a partition's replicas is lost | The partition keeps serving; the lost replicas are replaced after the grace period |
| A majority of a partition's replicas is lost | The partition stops taking writes rather than lose acknowledged records, and resumes when a majority is back |
| A network partition | Only the side with a majority of a partition's replicas can elect its leader; an old leader cut off stops serving when its lease ends |

## Tested like the database

The cluster is tested in deterministic simulations replayable from a seed, with lost, delayed and reordered messages, partitions, crashes, restarts and disk faults, and by Kafka clients' own test suites against a three-node cluster that loses a node and keeps serving, then gains one and rebalances onto it.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
