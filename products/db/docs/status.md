# Status

Dovy-DB, step 5.1 of the [roadmap](../../../spec/roadmap.md), is done (checked on 2026-12-18). Everything marked done below is on `main` with its tests passing; everything else is marked planned, and no page of this documentation describes a planned feature as if it worked.

## Done

| Area | What works | Page |
|---|---|---|
| Storage | Write-ahead log with group commit and checksums, MVCC over an LSM tree, compaction, block cache, direct I/O for the log, crash recovery tested at every byte offset | [Storage format](storage-format.md) |
| Transactions | ACID transactions over every data model; serializable, repeatable read and read committed on one node; PostgreSQL's row, table and advisory locks with `nowait`, `skip locked` and lock timeouts; deadlock detection; savepoints | [Transactions](transactions.md) |
| Distributed transactions | Serializable transactions across ranges and nodes, by two-phase commit over Raft-replicated ranges; intents of a lost coordinator resolved once | [Clusters](clusters.md) |
| Data models | Row and column tables, documents, key-value, vectors (exact and HNSW), full text, geospatial data, graphs, time series, mixed in one transaction and one SQL statement | [Data models](data-models.md) |
| Full-text search | Inverted indexes kept with the rows, English and French, trigrams, phrases, prefixes, misspelt words, BM25, highlights, facets, live queries; PostgreSQL's `tsvector`, `tsquery` and `gin` in SQL; hybrid ranking with vectors; sharded on a cluster | [Full-text search](full-text-search.md) |
| Geospatial data | Every kind of geometry in two dimensions, WKT, WKB and GeoJSON, `geometry` and `geography` columns, over 70 of PostGIS's functions, reference systems, a spatial index; no overlays (`ST_Union`, `ST_Intersection`), heights or spheroid | [Geospatial data](geospatial.md) |
| SQL and the wire protocol | A SQL subset with joins, aggregates, indexes, constraints and locking clauses; `alter table ... add column` without rewriting the rows; PostgreSQL's wire protocol with TLS and SCRAM-SHA-256 | [SQL reference](sql-reference.md) |
| Replication | The full-copy case on 3 or 5 nodes, read replicas as Raft learners, online changes of the replication factor, the change feed | [Replication](replication.md) |
| Clusters | Ranges with a Raft group each, automatic splits by size and load, rebalancing as nodes join or are lost, gateway nodes, distributed joins and aggregates | [Clusters](clusters.md) |
| Backups | Hot, incremental and scheduled backups, point-in-time recovery, one object restored, backups in S3, cluster backups consistent at one point | [Backup and restore](backup-and-restore.md) |
| History | Every version of a row table's rows kept by the engine through flushes and merges, with each commit's time and writer; `for system_time all` and `as of`; `@History` in the ORM reads it | [History](history.md) |
| Queues, expiry, counters | Rows that expire, waits woken by a commit, queues that keep nothing of a finished job, counters without a hot row, and nodes set apart for them in a cluster; the `dovyflow` package on top | [Background jobs](../../flow/flow/docs/jobs.md), [Queues, expiry and counters](queues-expiry-counters.md) |
| Users and rights | Roles and groups, `grant` and `revoke` on tables, views, sequences, queues and counters, owners; checked on every way to read or change data | [Users and their rights](user-rights.md) |
| Encryption at rest | Per database, per table or collection, per column or field; key rotation, blind indexes, crypto-erase | [Security](security.md) |
| Reactive | Key, row, graph and vector watches; live SQL, live documents, live aggregates, live top-n, live geo regions and time-series windows, on one database and over a cluster; `LISTEN`/`NOTIFY` and `SUBSCRIBE` over the wire protocol | [Reactive API](reactive.md) |
| Fault and stress tests | Crash and disk-fault tests on one node; partitions, leader loss and restarts on replicated databases and clusters; deterministic simulations replayable from a seed; the `products/db/stress` campaign: bank invariants, an isolation checker, lock storms, SQL and pgbench over the wire, a kill -9 loop, cluster chaos with node joins, crashes, losses, partitions, a power cut of every node and crashes during splits and moves, with an integrity pass and a progress watchdog on every run | [Testing](testing.md) |

## Beyond step 5.1

| Item | Status |
|---|---|
| Replicating between databases: tables, columns, computed columns, joins and groups kept equal in another database, exactly once ([page](cross-database-replication.md)) | `create replication` runs, to Dovy-DB and PostgreSQL targets, through crashes and restores of either side; publications and subscriptions run between Dovy-DB databases over `pgoutput`; Dovy-Broker (and Kafka) topics as targets, written transactionally; `@Replicated` and `@Published` checked at compile time, the owner naming the databases each version goes to (`to`, listed in `[subscribers]`, served only to an authenticated role, revoked at the next batch; [Sharing a table between services](sharing-tables-between-services.md)), `dovy doc --data` drawing the whole system, their subscriptions replaced when the type changes and their lag checked against `maxLag`; joins of publications; retention limits; `dovy db contracts pull`; PostgreSQL 16's own `CREATE SUBSCRIPTION` copies and follows a publication (`dovydb_stress pgsub`), and Debezium's PostgreSQL connector captures it (`dovydb_stress debezium`) |
| A prebuilt server binary that chooses its data models with `--features` | Planned ([Building](building.md)) |
| Metrics and traces export | Planned ([Operations](operations.md)) |
| Reference pages for configuration keys, command-line tools and every error code | Planned; the [SQL reference](sql-reference.md) and [API reference](api-reference.md) are written |

## Measured

Full-text search is measured against PostgreSQL and Elasticsearch in [bench/search](../../../bench/search/README.md).

The first benchmarks are in the [storage guide](storage-format.md) and the [replication guide](replication.md): with 16 concurrent writers, durable commits run at 2.4 times SQLite's rate on the same machine, thanks to group commit. Point reads, bulk loads and scans are still slower than SQLite's today; the figures are published as they are.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
