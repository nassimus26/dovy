# Dovy DB documentation

The documentation of the database written in Dovy, the first product of the Dovy ecosystem (Phase 5 of the [roadmap](../../spec/roadmap.md)). Its design, the reasons behind it and the features of Dovy it relies on are in [the design](../../docs/first-projects/01-sharded-database.md); this folder is the database's own documentation, for the people who run it and build on it. It grows with the code: each part is written when that part of the database is built. The same pages are on the website at [dovy.cc/dovy-db](https://dovy.cc/dovy-db/index.html).

| Part | Covers | Status |
|---|---|---|
| Overview | What the database is: one core, data models as modules (relational, documents and key-value, vectors, full text, geospatial, graphs, time series, in any mix), one node or a cluster | [Written](overview.md) |
| Getting started | Embedding it in a Dovy program; running the server; connecting with PostgreSQL drivers and `psql` | [Written](getting-started.md) |
| Building | Choosing the packages: what an embedding program depends on, building and testing them in this repository; how the repository builds Dovy-DB apart from the language: [Building by module](../../docs/03-building-by-module.md) | [Written](building.md); a prebuilt server with `--features` planned |
| Data models | Each model's types, indexes and queries, and mixing them in one transaction | [Written](data-models.md) |
| Full-text search | Analyzers, the query language, BM25, highlights and facets; PostgreSQL's `tsvector` and `tsquery`; hybrid search with vectors | [Written](full-text-search.md) |
| Geospatial data | `geometry` and `geography` columns, PostGIS's functions, reference systems, the spatial index, and what is left out | [Written](geospatial.md) |
| Transactions | Isolation, snapshots, conflicts and retries | [Written](transactions.md) |
| Backup and restore | Hot backups, incremental backups, point-in-time recovery, scheduled backups and retention, one-command restore, verification | [Written](backup-and-restore.md); cluster backups come with clustering |
| Storage format | How data is kept on disk and why: the LSM decision, alternatives, file formats, recovery, measured performance | [Written](storage-format.md) |
| How the log is synced | The sync beside the engine: what is hidden until it is durable, what each reader sees, flushes, backups and failed syncs | [Written](log-sync.md) |
| What a statement costs | The round trips to the engine: the catalog held in memory, transactions that only read, a row found by its key | [Written](statement-cost.md) |
| History | Keeping every version of a table's rows: `alter table ... set history = on`, `for system_time all` and `as of`, and `@History` in the ORM | [Written](history.md) |
| Security | Encryption at rest per database, table or collection, column or field; keys and rotation | [Specified](security.md), being built |
| Users and rights | Users who may only read, or change, some tables; groups, owners, what each right allows | [Guide](user-rights.md) |
| Replication | One design: Raft-replicated ranges that balance themselves (full copies when nodes equal the factor), read replicas, change feed | [Written](replication.md) |
| Sharing a table between services | Who decides what: the owner lists the databases it shares with and names them in `@Published(to = [...])`, each consumer names the source and its own table in `@Replicated`; enforced on the wire, revocable, drawn by `dovy doc --data` | [Runs](sharing-tables-between-services.md)
| Replicating between databases | Keeping a table of another database (another service's, PostgreSQL) equal to a query over this one: whole tables, some columns, computed columns, joins and groups, exactly once and in order, with backfill, schema changes and lag | [Specified](cross-database-replication.md), being built |
| Reactive API | Watches of keys and rows, live queries and live SQL: changes pushed to readers as they commit | [Written](reactive.md); aggregates, the other models and the wire protocol planned |
| Topics | Messages sent and read in the same transactions as rows and documents, served by stream nodes, and what a commit waits for | [Guide](topics.md) |
| Other products in a transaction | PostgreSQL, MySQL, Dovy-Broker or your own product saved in the same transaction as Dovy-DB | [Guide](join-guide.md), [protocol](join-protocol.md) |
| Background jobs, with Dovy-Flow | Work done later, once: added in a transaction, held by a lease, retried, scheduled | [Guide](../../packages/flow/docs/jobs.md) |
| Queues, expiry and counters | What the engine does for job queues, caches, sessions and counters, and what each costs | [Guide](queues-expiry-counters.md) |
| Clusters | Nodes, ranges, replication, rebalancing, failures, rolling upgrades | [Written](clusters.md) |
| Operations | Configuration, monitoring, metrics and traces, capacity | [Written](operations.md); metrics and traces export planned |
| Reference | SQL dialect, wire protocols, configuration keys, command-line tools, error codes | [SQL reference](sql-reference.md) and [API reference](api-reference.md) written; the rest planned |
| Testing | The five things the database must never do (break ACID, lose data, corrupt data, freeze, deadlock), the scenarios that try to make each happen, their checkers and results | [Written](testing.md) |
| Status | What is done and what is left | [Written](status.md) |

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read it and share it unchanged for non-commercial use, with attribution, and language models may learn from it; no book, article or other publication may be based on it, written by a person or generated by a model, and commercial use needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). The database's code, under `db/` outside this folder, is licensed like the compiler, under the MIT License or the Apache License 2.0.
