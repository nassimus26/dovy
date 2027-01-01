# Overview

Dovy-DB is a transactional, multi-model database written in Dovy. It is one storage engine and one transaction manager, `products/db/core`, with each data model built on top as a package of its own. A program links only the models it uses.

| Package | What it adds |
|---|---|
| `products/db/core` | The storage engine: a write-ahead log with group commit, MVCC over an LSM tree, compaction, serializable snapshot isolation, PostgreSQL's row, table and advisory locks with deadlock detection, the catalog, row and column tables, key-value buckets, hot backups and point-in-time recovery |
| `products/db/sql` | A SQL subset over tables, with secondary indexes, joins, aggregates, transaction blocks and savepoints, PostgreSQL's locking clauses and error codes; collections of documents and the other models' table functions in the same statements |
| `products/db/server` | The PostgreSQL wire protocol (simple and extended queries, text and binary formats, pipelines), TLS and SCRAM-SHA-256 passwords |
| `products/db/documents` | JSON documents in collections, with MongoDB-style filters and updates and indexes on paths |
| `products/db/keyspaces` | JSON values under keys, with a time to live and secondary indexes |
| `products/db/vectors` | Vector indexes: exact search and HNSW, with filters |
| `products/db/search` | Full-text search: analyzers for English, French and parts of words, phrases, prefixes and misspelt words, BM25, highlights and facets, with PostgreSQL's text-search types and functions in SQL |
| `products/db/hybrid` | One ranking from a text search and a vector search |
| `products/db/geo` | Points on the Earth (distances, boxes, polygons, nearest), and geometries of every kind with PostGIS's column types and functions, reference systems and a spatial index in SQL |
| `products/db/graph` | Nodes and directed, typed edges, declared node and edge types, traversals, shortest paths and patterns |
| `products/db/timeseries` | Compressed time series with aggregation, downsampling and retention |
| `products/db/migrate` | Versioned migrations of the tables and of every model, in one history, written from your types and checked at startup |
| `products/db/s3` | Backups kept in S3 and the object stores that speak its protocol |

Every model keeps its data as keys of the same ordered key space. That is why one transaction can write rows, documents, vectors and edges together and commit them atomically, why a backup holds all of them, and why the isolation levels of [Transactions](transactions.md) apply to all of them the same way.

The database runs two ways:

- **Embedded.** A Dovy program opens a directory with `Database.open` and calls the engine directly. It needs no server, no socket and no serialization. See [Getting started](getting-started.md).
- **As a server.** `PgServer.start` serves the same database to any PostgreSQL client: drivers in any language, `psql`, and tools built on them.

Both run on one node or on a cluster. A cluster cuts the key space into ranges, replicates each range with Raft (the standard library's `cluster.consensus`) and keeps every transaction serializable, even when it spans ranges on several nodes: see [Clusters](clusters.md) and [Replication](replication.md). What is done and what is left is on the [Status](status.md) page.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
