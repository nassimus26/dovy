# Clusters

A Dovy-Cache cluster spreads its keys over its nodes by hash slot, keeps each slot range on several nodes with Raft, and moves slots by itself when a node joins or is lost. Clients written for Redis Cluster connect unchanged: `redis-cli -c` and redis-py's `RedisCluster` were run against one while a node joined and another was killed, and kept every key.

## Starting a cluster

Each node gets an id, a port for clients and a port where it talks to the other nodes. The first nodes wait until `--nodes` of them are up, then agree on a layout:

```sh
dovy-cache --port 7301 --node-id 1 --cluster 127.0.0.1:7401 --seeds 127.0.0.1:7401 --nodes 3
dovy-cache --port 7302 --node-id 2 --cluster 127.0.0.1:7402 --seeds 127.0.0.1:7401 --nodes 3
dovy-cache --port 7303 --node-id 3 --cluster 127.0.0.1:7403 --seeds 127.0.0.1:7401 --nodes 3
redis-cli -c -p 7301 set user:{42}:name ada
```

A node added later says so with `--join`:

```sh
dovy-cache --port 7304 --node-id 4 --cluster 127.0.0.1:7404 --seeds 127.0.0.1:7401 --join
```

Other options: `--dir DIR`, where the node keeps its Raft logs so it restarts with its data ([Persistence](persistence.md)); `--replicas R`, on how many nodes each group is kept (3); `--groups G`, how many groups the slots start in (one per node); `--lost-after SECS`, how long a node may be missing before its replicas move (10).

In a program, `CacheServer.startCluster(on, id, peers, CacheOptions(...))` starts a node on a `cluster.join(...)` of the standard library; the nodes carry the labels `cacheLabels(id)`.

## Slots and groups

The key space is cut into 16,384 hash slots, as in Redis Cluster: a key's slot is the CRC16 of the key (or of its hash tag, the part between `{` and `}`) modulo 16,384. The slots are split among groups, and each group is a Raft group of `cluster.consensus` kept on `--replicas` nodes. A metadata group, kept on every node, records the layout: which group owns each slot, which nodes keep each group, and where each node takes clients.

A write goes to the leader of its slot's group, is agreed by a majority of the group's replicas, and is then applied on each of them at the same time and with the same random draws, so every replica ends in the same state. On a node, each group's keys live in a keyspace of their own, so a group's log only ever touches its own keys. Writes a client pipelines to one group, one after the other, go into the log as one entry and take one round of agreement between them, each still answered on its own; a write to another group, a read or anything else ends the run.

A node that is not the slot's leader answers `MOVED slot host:port`, and a command whose keys lie in several slots answers `CROSSSLOT`, as Redis Cluster does. `SELECT` other than 0 is refused.

**How many replicas.** Raft needs a majority of a group's replicas to agree, so a group survives the loss of a minority: keep three replicas (the default) to survive the loss of one node, five for two. A group of two replicas stops when one is lost.

## Failover

When a leader's node is lost, the group's other replicas elect a new leader within an election timeout, with every acknowledged write. Until then, clients get `TRYAGAIN` or `MOVED` to the old leader, and retry. There is no separate sentinel process.

## Moving slots

Slots move between groups online, while clients keep using them:

1. The keys of the slots leave through the old group's log, as one entry: from that point the old group writes those slots no more.
2. They enter the new group through its log.
3. The metadata hands the slots to the new group; clients now get `MOVED` to its leader.
4. The old group drops its copy through its log.

A write that meets a slot during its move waits until the move ends, then goes to the slot's new leader. Every step can run again, so a new metadata leader finishes a move its predecessor started, and nothing is lost or written twice. A whole slot moves at once, so `ASK` is not needed.

| Command | What it does |
|---|---|
| `CLUSTER MOVESLOTS group slot [slot ...]` | Moves the slots to the group (a number from `CLUSTER GROUPS`, or the shard's 40-digit name) |
| `CLUSTER MOVESLOTSRANGE group start end [start end ...]` | The same, by ranges |
| `CLUSTER REBALANCE` | Spreads the slots evenly over the groups |
| `CLUSTER GROUPS` | Each group, how many slots it owns, and its leader |

`CLUSTER INFO` shows `cluster_slots_migrating` while a move is under way.

## Rebalancing

The metadata group's leader watches the nodes that carry the cache's label and keeps the cluster in shape by itself:

- **A node joins.** It becomes a voter of the metadata, a new group is made with it as a replica, the slots spread evenly over the groups, and replicas move onto it until every node keeps about the same number.
- **A node is lost** for longer than `--lost-after`. Each group it kept gets a replica on a live node and lets the lost one go, so the replication factor comes back. A restart or a short cut moves nothing.
- **Leaders spread.** A node leading more than its share of the groups hands one to a replica, so writes spread over the nodes.

## Clients

`CLUSTER SLOTS`, `CLUSTER SHARDS`, `CLUSTER NODES`, `CLUSTER INFO`, `CLUSTER KEYSLOT`, `CLUSTER COUNTKEYSINSLOT`, `CLUSTER GETKEYSINSLOT`, `CLUSTER MYID`, `MOVED`, `CROSSSLOT`, `TRYAGAIN`, `CLUSTERDOWN`, `ASKING`, `READONLY` and `READWRITE` behave as in Redis Cluster, so cluster-aware clients route by slot as they do with Redis. `DBSIZE`, `KEYS`, `SCAN` and `RANDOMKEY` see the keys of every group a node keeps.

After `READONLY`, a node answers reads of every slot whose group it keeps a replica of, as a Redis replica does, so clients that read from replicas (redis-py's `read_from_replicas`, Lettuce's `ReadFrom.REPLICA`) spread their reads over the nodes. A replica may be a moment behind its leader; writes still get `MOVED` to the leader, and `READWRITE` sends reads back there too.

## Not yet

- Deterministic simulations of the cluster replayable from a seed, and Redis clients' own cluster test suites.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
