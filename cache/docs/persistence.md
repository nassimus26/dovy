# Persistence

A cache can lose its data on a restart, and most do. When one must not, a Dovy-Cache cluster keeps every write in the Raft logs of its groups on disk, and a node, or the whole cluster, starts again from them.

## Keeping the logs on disk (works today)

Give each node a directory:

```sh
dovy-cache --port 7301 --node-id 1 --cluster 127.0.0.1:7401 --seeds 127.0.0.1:7401 --dir /var/lib/dovy-cache
```

In a program, `CacheOptions(logs = "/var/lib/dovy-cache")` does the same. Each group the node keeps has its log in `group-N` under that directory, written by `cluster.consensus`'s `FileLog`: checksummed records, a torn tail dropped after a crash, the same log Dovy-DB's replication runs on.

A write is acknowledged once a majority of its group's replicas has it in their logs. So even without `--dir` an acknowledged write survives the loss of a minority of nodes; the logs on disk add survival of a restart of every node.

## Restarting

A node that finds logs in its directory runs the groups it has logs of, and replays them into memory: each entry is applied again at the time it was first applied, so keys whose time to live passed while the node was down are gone when it is back. It then replays the metadata, and only once it has caught up with what the metadata's leader has committed does it act on it, opening the groups the layout now gives it and dropping the ones it no longer keeps. Groups that missed writes while the node was down get them from their leaders.

Three `dovy-cache` processes, holding 5,000 keys, were killed with `kill -9` and started again: every key was there (`cache/core/src/cluster_test.dovy` does the same in one process, with a slot moved before the restart).

## Not yet

- **Snapshots.** A group's log is not compacted yet: it grows with every write, and a restart replays it from the start. Compacting it into a snapshot of the group's keys (the `DUMP` payloads a slot move already sends) is next.
- **One node.** A server started without `--node-id` keeps its data in memory only.

## Why the Raft log and not an append-only file

Redis's append-only file is a second copy of every write, rewritten in the background to stay small. In a Dovy-Cache cluster every write is already in a Raft log, checksummed record by record and cut off cleanly at a torn tail after a crash; keeping that log on disk gives the cache its recovery with no second format to write.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
