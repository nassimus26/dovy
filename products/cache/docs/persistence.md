# Persistence

A cache can lose its data on a restart, and most do. When one must not, a Dovy-Cache cluster keeps every write in the Raft logs of its groups on disk, compacted into snapshots of their keys, and a node, or the whole cluster, starts again from them.

## Keeping the logs on disk (works today)

Give each node a directory:

```sh
dovy-cache --port 7301 --node-id 1 --cluster 127.0.0.1:7401 --seeds 127.0.0.1:7401 --dir /var/lib/dovy-cache
```

In a program, `CacheOptions(logs = "/var/lib/dovy-cache")` does the same. Each group the node keeps has its log in `group-N` under that directory, written by `cluster.consensus`'s `FileLog`: checksummed records, a torn tail dropped after a crash, the same log Dovy-DB's replication runs on.

A write is acknowledged once a majority of its group's replicas has it in their logs. So even without `--dir` an acknowledged write survives the loss of a minority of nodes; the logs on disk add survival of a restart of every node.

## Snapshots

A group's log does not grow for ever. Every 100,000 entries a group applies (`--snapshot-every N`, `CacheOptions(snapshotEvery = N)`, 0 for never), each replica copies the group's keys, as the `DUMP` payloads a slot move already sends, with their times to live and the slots the group is handing over, into a snapshot that replaces the log up to there. The copy is taken at the time of the last entry applied, so every replica's snapshot holds the same keys. While it is taken, the node's clients wait: the copy runs under the store's lock, as Redis's `SAVE` does, not in the background as `BGSAVE` does.

A replica that falls behind the compacted part of the log, or a node that joins and takes replicas, gets the snapshot from the group's leader instead of the entries it no longer has.

## Restarting

A node that finds logs in its directory runs the groups it has logs of. Each group loads its snapshot, then replays the entries kept after it: each entry is applied again at the time it was first applied, so keys whose time to live passed while the node was down are gone when it is back. The node then replays the metadata, and only once it has caught up with what the metadata's leader has committed does it act on it, opening the groups the layout now gives it and dropping the ones it no longer keeps. Groups that missed writes while the node was down get them from their leaders.

Three `dovy-cache` processes holding 400,000 keys, whose groups had each taken a snapshot, were killed with `kill -9` and started again: every key was there, five seconds later. `products/cache/core/src/cluster_test.dovy` does the same in one process, with a slot moved before a restart, with snapshots taken every 25 entries, and with a node joining after the logs were compacted.

## One node

A single server keeps its data on disk the same way, as a cluster of one:

```sh
dovy-cache --port 6379 --node-id 1 --cluster 127.0.0.1:7379 --nodes 1 --replicas 1 --dir /var/lib/dovy-cache
```

Every write is then synced to disk before it is acknowledged, like Redis's `appendfsync always`. Started without `--node-id`, a server keeps its data in memory only.

## When writes reach the disk

`--appendfsync` chooses, as Redis's option of that name does:

| Value | What it means |
|---|---|
| `always` (the default) | A write is synced to disk on a majority of its group's replicas before it is answered |
| `everysec` | A write is written at once and synced every second. A crash of the process, or of any minority of the nodes, loses nothing, since the other replicas hold the write; a power cut of every replica at once may lose the last second |
| `no` | Synced when the system flushes its buffers |

With `everysec` and `no`, a group's log is still synced whenever its term changes (its votes), and every log is synced when the node stops. `CacheOptions.fsync` is the same setting for a node started from a program.

## Not yet

- **Snapshots in the background.** The copy of a group's keys holds the store's lock while it is made.

## Why the Raft log and not an append-only file

Redis's append-only file is a second copy of every write, rewritten in the background to stay small. In a Dovy-Cache cluster every write is already in a Raft log, checksummed record by record and cut off cleanly at a torn tail after a crash; keeping that log on disk gives the cache its recovery with no second format to write.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
