# Clusters

A Dovy-Stream cluster is a set of identical nodes running one binary. Each partition is a Raft group placed on some of them; partitions and replicas move by themselves when a node joins or is lost.

> **Planned.** The broker and its cluster are specified and not built yet. What they run on, the cluster runtime, Raft consensus (`cluster.consensus`, with thousands of groups per node) and `cluster.rebalancing`, is built and already carries Dovy-DB's clusters.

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
