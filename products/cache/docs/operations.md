# Operations

Running Dovy-Cache in production: what it exposes to monitoring, how a node stops, and how a cluster is upgraded without stopping.

## Metrics for Prometheus

```sh
dovy-cache --port 6379 --metrics-port 9121 ...
```

`--metrics-port` serves `/metrics` in Prometheus's text format. The figures are read when Prometheus scrapes them, so they cost nothing between scrapes, and a scrape is not counted as a command. Names follow the Redis exporter's, under `dovy_cache_`:

| Metric | What it is |
|---|---|
| `dovy_cache_up` | 1 while the node answers |
| Every numeric field of `INFO` | `dovy_cache_connected_clients`, `dovy_cache_used_memory`, `dovy_cache_blocked_clients`...; the ones that only go up are counters ending in `_total` (`dovy_cache_keyspace_hits_total`, `dovy_cache_evicted_keys_total`, `dovy_cache_total_commands_processed_total`...) |
| `dovy_cache_commands_total{cmd}`, `dovy_cache_commands_duration_seconds_total{cmd}`, `dovy_cache_commands_failed_calls_total{cmd}`, `dovy_cache_commands_rejected_calls_total{cmd}` | `INFO commandstats`, command by command |
| `dovy_cache_errors_total{err}` | `INFO errorstats`, by the error's first word |
| `dovy_cache_db_keys{db}`, `dovy_cache_db_keys_expiring{db}` | Keys of each database, and those with a time to live |
| `dovy_cache_cluster_state` | 1 when every slot is assigned and every group has a leader |
| `dovy_cache_cluster_nodes`, `_groups`, `_groups_led`, `_groups_without_leader`, `_slots_led`, `_slots_moving` | The layout as this node sees it |
| `dovy_cache_cluster_group_leader{group}` | The node leading each group (0 when none is known) |
| `dovy_cache_cluster_group_keys{group}` | Keys of each group this node keeps a replica of |

Alerts worth having: `dovy_cache_cluster_state == 0`, `dovy_cache_cluster_groups_without_leader > 0` for more than a few seconds, `dovy_cache_cluster_slots_moving > 0` for long, and memory near `maxmemory`. `INFO`, `SLOWLOG`, `MONITOR`, `CLIENT LIST` and keyspace notifications work as in Redis for looking closer.

## Stopping a node

`SIGTERM` or Ctrl-C stops a node in order: it stops serving metrics, then, in a cluster, hands every group it leads (and the metadata, if it leads it) to a live replica and waits until it leads none, at most 5 seconds; then it closes its connections and its logs, syncing what is not yet on disk. Clients get `MOVED` to the new leaders at once instead of waiting out an election. `CacheServer.shutdown()` does the same from a program; `CacheServer.close()` stops at once.

`kill -9` or a crash loses nothing either: the other replicas hold every acknowledged write and elect new leaders within about a second.

## Upgrading a cluster

Restart the nodes one at a time, each with the new binary, the same `--node-id`, `--cluster` address and `--dir`, waiting for `cluster_state:ok` (or `dovy_cache_cluster_groups_without_leader == 0`) before the next. Give each node the other nodes' cluster addresses in `--seeds`, so a node finds the cluster again whichever node it is.

`products/cache/tests/rolling_restart.py` does this against three `dovy-cache` processes while a redis-py cluster client writes without pause: on 2026-12-17, two rounds over the three nodes kept every one of 32,290 acknowledged writes, and the client saw no error.

```sh
python3 products/cache/tests/rolling_restart.py --bin ./dovy-cache --fsync everysec --rounds 2
```

Nodes of two releases serve side by side during such an upgrade. `products/cache/tests/rolling_restart.py --old-bin OLD --bin NEW` starts the cluster on one build and brings each node back on the other while a redis-py client writes, and checks between nodes that every acknowledged write reads back through the mixed cluster. From 0.2.0 to the current build, 12,509 writes kept with no client error; back from the current build to 0.2.0, 16,935 kept. What this release added to the cluster's messages (the metadata's entries for replica-only nodes, and the `cache.learners` request) is only sent once a replica-only node joins: add replica-only nodes, and use `--sentinel-master`, after every node runs this release.

## Security

- `--requirepass` and `ACL SETUSER` for users and their rights; `ACL LOG` records refusals.
- TLS 1.3 for clients with `--tls-port`, `--tls-cert-file` and `--tls-key-file`.
- Bind client ports to private addresses (`--bind`); the cluster port (`--cluster`) carries the nodes' own traffic and belongs on a private network, as Redis Cluster's bus does.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
