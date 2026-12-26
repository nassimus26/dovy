# Building

Dovy-DB is a set of packages. A program depends on the ones it uses and links nothing else: an embedded key-value store needs the engine alone, and only a program that serves PostgreSQL clients links the server and its TLS. How the repository builds its modules apart from the language is in [Building by module](../../docs/03-building-by-module.md).

## The packages

| Package | Directory | What it is | Depends on |
|---|---|---|---|
| `dovydb` | `db/core` | The engine: write-ahead log, LSM tables, MVCC, isolation levels, locks, catalog, backups, encryption, change feed; key-value use | nothing else |
| `dovydb_documents` | `db/documents` | The document model: collections, Mongo-style filters and updates, path indexes | `dovydb` |
| `dovydb_sql` | `db/sql` | The relational model: a SQL subset with joins, secondary indexes, documents through SQL, and table functions for the other models | `dovydb`, `dovydb_documents` |
| `dovydb_vectors`, `dovydb_geo`, `dovydb_graph`, `dovydb_timeseries` | `db/vectors`, `db/geo`, `db/graph`, `db/timeseries` | Vector search, geospatial search, graphs and time series | `dovydb` |
| `dovydb_keyspaces` | `db/keyspaces` | Key spaces of JSON values, with a time to live and secondary indexes | `dovydb`, `dovydb_documents` |
| `dovydb_search` | `db/search` | Full-text search, in Dovy and in SQL | `dovydb` |
| `dovydb_hybrid` | `db/hybrid` | One ranking from text and vectors | `dovydb`, `dovydb_search`, `dovydb_vectors` |
| `dovydb_migrate` | `db/migrate` | Schema versioning of the tables and of every model | `dovydb_sql`, the model packages, `migrate` (`db-drivers`) |
| `dovydb_server` | `db/server` | The PostgreSQL wire protocol, with TLS and SCRAM-SHA-256 passwords | `dovydb`, `dovydb_sql`, `dovydb_documents` |
| `dovydb_replica` | `db/replica` | The whole database replicated on 3 or 5 nodes by Raft, with read replicas | `dovydb` |
| `dovydb_cluster` | `db/cluster` | Ranges replicated by Raft across a cluster, transactions across ranges, SQL on the cluster | `dovydb` |
| `dovydb_s3` | `db/s3` | Backups to S3 and compatible object stores | `dovydb` |

The cluster runtime and Raft come from the standard library (`cluster`, `cluster.consensus`), so the replicated and clustered packages add no third-party code.

## Depending on it

From another project, name the packages by the repository and their directory:

```toml
[dependencies]
dovydb     = { git = "github.com/nassimus26/dovy", dir = "db/core", version = "0.1" }
dovydb_sql = { git = "github.com/nassimus26/dovy", dir = "db/sql", version = "0.1" }
```

Until the first versions are tagged (`db/core/v0.1.0` and so on), depend on a commit, or on a local checkout with `{ path = "../dovy/db/core" }`.

## In this repository

The packages are the `db` group of the workspace:

```sh
dovy build --group db          # every Dovy-DB package
dovy test --group db           # their tests
dovy test -p dovydb_cluster    # one package
dovy run --release db/bench    # the one-node benchmarks; `-- cluster` for the cluster ones
./build.sh db                  # the language core and the db module, as CI does
```

The tests of `db/core` cover isolation (with a history checker), locks and deadlocks, crashes at any byte of the log, damaged files, backups and encryption. Those of `db/replica` and `db/cluster` run several nodes in one process over loopback or over the simulated network and disks.

## A server binary

A program that serves the database is a few lines over `dovydb_server` (see [Getting started](getting-started.md)). A prebuilt `dovydb` server with the models chosen by `--features`, and a `full` build of it, come with the command-line tool listed in [Operations](operations.md#not-built-yet).

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
