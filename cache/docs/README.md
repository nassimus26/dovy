# Dovy-Cache documentation

The documentation of Dovy-Cache, the distributed cache written in Dovy, step 5.2 of the [roadmap](../../spec/roadmap.md). The same pages are on the website at [dovy.cc/dovy-cache](https://dovy.cc/dovy-cache/index.html).

Dovy-Cache's server (`cache/server`, `cache/core`) passes most of Redis 7.4's own test suite as one node, and runs as a cluster on the cluster runtime and consensus that Dovy-DB uses: slots moved online, failover, nodes that join and nodes lost handled by the cluster itself. The cache inside one program, the standard library's `cache` package and `@Cached`, works too. Every page marks what is planned.

| Part | Covers | Status |
|---|---|---|
| [Overview](overview.md) | What Dovy-Cache is, the two forms it takes, how it relates to Dovy-DB | Written |
| [Getting started](getting-started.md) | A cache in a program today; the server and a Redis client tomorrow | Written |
| [Data types](data-types.md) | Strings, hashes, lists, sets, sorted sets, streams | Written (works on one node) |
| [Expiry and eviction](expiry-and-eviction.md) | Time to live, LRU and LFU under a memory budget | Written |
| [Transactions and scripts](transactions-and-scripts.md) | `MULTI`/`EXEC`, `WATCH`, scripts as Dovy functions | Written (works on one node) |
| [Clusters](clusters.md) | Hash slots, Raft per slot range, rebalancing, redirects, pub/sub | Written (works) |
| [Persistence](persistence.md) | The cluster's Raft logs on disk, restarts, `--appendfsync` | Written (works) |
| [Operations](operations.md) | Metrics for Prometheus, stopping a node, rolling upgrades, security | Written |
| [Caching in services](caching-in-services.md) | `@Cached`, `memoize`, a shared cache for services | Written |
| [Commands](commands.md) | The Redis commands it answers | Written (works on one node) |
| [API reference](api-reference.md) | The `cache` package | Written |
| [Status](status.md) | What is done and what is left | Written |

## Licence

This documentation is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read, share, translate and adapt it for non-commercial use, with attribution and under the same licence, and commercial use (a paid book, course or training built on it) needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). Dovy-Cache's code is licensed like the compiler, under the MIT License or the Apache License 2.0.
