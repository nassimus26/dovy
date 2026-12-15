# Clusters

A Dovy-Cache cluster spreads its keys over its nodes by hash slot, keeps each slot range on several nodes with Raft, and moves slots by itself when a node joins or is lost. Clients written for Redis Cluster connect unchanged.

> **Planned.** The cluster is specified and not built yet. What it runs on, the cluster runtime, Raft consensus and `cluster.rebalancing`, is built and already carries Dovy-DB's clusters.

## Slots

The key space is cut into 16,384 hash slots, as in Redis Cluster: a key's slot is the CRC16 of the key (or of its hash tag, the part between `{` and `}`) modulo 16,384. Slots are grouped into ranges, and each range is owned by one Raft group.

## Replication with Raft

Each slot range has a leader and followers, as many as the replication factor asks (three by default). A write is acknowledged once a majority of the range's replicas has it, so it survives the loss of any minority. Reads go to the leader under its lease, so they are never stale; `READONLY` lets a client read from followers when it accepts slightly stale data, as in Redis Cluster.

When a leader's node is lost, the range's followers elect a new leader within an election timeout, and clients that asked the old one are redirected. There is no separate sentinel process.

## Rebalancing

The cluster watches its members with `cluster.rebalancing` of the standard library, the same watch Dovy-DB uses:

- **A node joins.** The coordinating node moves slot ranges onto it until every node holds about the same share.
- **A node is lost** for longer than a grace period. Each range it held is re-replicated on the live nodes, so the replication factor comes back. A restart or a short cut moves nothing.
- **A slot moves** key by key while the cluster serves. A client asking the old owner for a key that already moved gets `ASK` and asks the new owner once; once the whole slot has moved, clients get `MOVED` and update their slot map. Nothing is lost and nothing is served twice.

## Clients

`CLUSTER SLOTS`, `CLUSTER SHARDS`, `CLUSTER NODES`, `MOVED`, `ASK`, `ASKING` and `READONLY` behave as in Redis Cluster, so cluster-aware clients route by slot as they do with Redis.

## Tested like the database

The cluster's tests run in deterministic simulations replayable from a seed: lost and delayed messages, partitions, crashes, restarts and disk faults, with a node lost and a node added under load. Existing Redis clients' cluster test suites run against a three-node cluster that loses a node and keeps serving.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
