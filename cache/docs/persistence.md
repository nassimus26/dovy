# Persistence

A cache can lose its data on a restart, and most do. When one must not, Dovy-Cache keeps its writes on Dovy-DB's write-ahead log.

> **Planned.** Persistence is specified for the server and not built yet.

## Modes

| Mode | What survives a restart | Cost |
|---|---|---|
| `none` (default) | Nothing; the cache starts empty | None |
| `snapshot` | The data as of the last snapshot, taken every `snapshot-every` | A background copy; writes after the snapshot are lost |
| `log` | Every acknowledged write | Each write is appended to the log; writes that arrive together share one sync (group commit), as in Dovy-DB |

In a cluster, a write is acknowledged once a majority of its range's replicas has it, so even with `none` an acknowledged write survives the loss of a minority of nodes; persistence adds survival of a restart of the whole cluster.

## Why Dovy-DB's log and not an append-only file

Redis's append-only file is rewritten in the background to stay small. Dovy-DB's log is already checksummed record by record, cut off cleanly at a torn tail after a crash, and compacted by snapshots; it is tested by crashing at every byte offset. Reusing it gives the cache the same recovery guarantees with none of the code written twice.

## Restarting

A node that restarts with `log` or `snapshot` loads its last snapshot, replays the log after it and rejoins its Raft groups, which send it the writes it missed. Keys whose time to live passed while it was down are dropped as they load.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
