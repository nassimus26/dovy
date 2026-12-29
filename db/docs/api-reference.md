# API reference

The types and calls a Dovy program uses to work with Dovy-DB, package by package. Each entry names the page that explains it; the source under [db/](../../db) is the full reference, with a comment on every public declaration.

## dovydb (db/core): the engine

| Declaration | What it does |
|---|---|
| `Database.open(dir, options = Options())` | Opens or creates a database in a directory and recovers it after a crash. The engine runs on a fiber of its own; the `Database` is shared by every fiber of the program. A directory that is already open, here or in another program, is refused with `55006` |
| `Options(memtableBytes, maxTables, archive, encryption, blockCacheBytes, directLog, backgroundMerges, rowCacheBytes)` | The memtable size that starts a flush, the table count that starts a compaction, where log segments are archived for point-in-time recovery, encryption at rest, the block cache, direct I/O for the log, flushes and merges in the background and the cache of rows read lately ([Storage format](storage-format.md), [Security](security.md)) |
| `db.begin(isolation = Isolation.Serializable)` | Starts a `Transaction` ([Transactions](transactions.md)) |
| `db.transact(isolation, attempts = 50) { t -> ... }` | Runs a body in a transaction and runs it again on a conflict (`40001`) or a deadlock (`40P01`) |
| `Isolation.Serializable`, `RepeatableRead`, `ReadCommitted` | The three isolation levels |
| `t.get(key)`, `t.scan(low, high)`, `t.put(key, value)`, `t.delete(key)` | Reads and writes of the ordered key space, as `Bytes` |
| `t.lockRow(table, key, mode)`, `t.lockTable(table, mode)`, `t.lockAdvisory(key, shared)` | PostgreSQL's row, table and advisory locks; each takes `wait` (`LockWait.Block`, `NoWait`, `SkipLocked`) and a `limit` |
| `t.savepoint()`, `t.rollbackTo(mark)` | Savepoints |
| `t.commit()`, `t.rollback()` | Ends the transaction; `commit` returns the commit token |
| `db.changes(since = token)` | The change feed: every commit once, in commit order ([Replication](replication.md)) |
| `db.watchKeys(low, high)` | A watch of a key range ([Reactive API](reactive.md)) |
| `db.backup(to, base = null)`, `verifyBackup`, `restoreBackup`, `restoreObject`, `BackupSchedule` | Hot and incremental backups, verification, point-in-time recovery, one object restored ([Backup and restore](backup-and-restore.md)) |
| `uploadBackup`, `downloadBackup`, `storedBackups`, `DirectoryStore` | Backups kept off the machine through a `BackupStore` |
| `db.rotateDataKey()`, `db.rewrapKeys(master)` | Key rotation for an encrypted database ([Security](security.md)) |
| `db.flush()`, `db.rotateLog()`, `db.close()` | Writes the memtable to a table, starts a new log segment, closes |
| `Table`, `Column`, `ColumnType`, `Storage.Rows`, `Storage.Columns` | Row and column tables of the catalog ([Data models](data-models.md)) |
| `Bucket`, `createBucket` | Key-value buckets; `put(..., ttl)` for a value that expires |
| `Expiry` | When a table's rows expire ([guide](queues-expiry-counters.md#rows-that-expire)) |
| `Queue`, `Store.awaitJob` | The steps of a job queue, and the wait for a job ([guide](jobs.md)) |
| `Counters`, `Store.counters` | Counters that many clients raise at once ([guide](queues-expiry-counters.md#counters)) |
| `DbError(kind, detail, code)` | Every error, with its PostgreSQL SQLSTATE in `code` |

## dovydb_sql (db/sql): SQL

| Declaration | What it does |
|---|---|
| `Session(db)` | A SQL session over any `Store`: a `Database`, a `ReplicatedDatabase` or a `ClusterDatabase`. Its default isolation is `ReadCommitted`, as in PostgreSQL; `begin isolation level serializable` changes it for a block. `Session(db, role = "ana")` holds it to the rights of a role ([Users and their rights](user-rights.md)) |
| `s.execute(sql, params = [])` | Runs one statement and returns a `ResultSet` (`columns`, `types`, `rows`, `tag`) or a `SqlError` with its SQLSTATE ([SQL reference](sql-reference.md)) |
| `s.live(sql, params)` | A live query: its result, then each change as `Added`, `Changed` or `Removed` ([Reactive API](reactive.md)) |
| `s.liveAggregate(sql, params)` | A live grouped aggregate |
| `Datum` | A SQL value: `Datum.I`, `Datum.F`, `Datum.S`, `Datum.B`, `Datum.Null` |

## dovydb_server (db/server): PostgreSQL's protocol

| Declaration | What it does |
|---|---|
| `PgServer.start(db, host, port, users, tls, requireTls, extensions)` | Serves any `Store` over PostgreSQL's wire protocol, with TLS and SCRAM-SHA-256; `extensions` makes each session's (`{ [TextSearch(), Gis()] }`) ([Getting started](getting-started.md), [Security](security.md)) |
| `PgUser(name, password)` | A user; the server keeps only the password's salted keys |
| `server.close()` | Stops listening and closes the sessions |

## jobs (packages/jobs) and dovydb_jobs (db/jobs): background jobs

The [guide](jobs.md) explains them. `dovycache_jobs.backend(client)` is the same on [Dovy-Cache](../../cache/docs/jobs.md).

| Declaration | What it does |
|---|---|
| `@Job(queue, attempts, limit, backoff, priority)` | Makes a function of one argument a job |
| `dovydb_jobs.enqueue(tx, args, job, after, at, key, priority)` | Adds a job in the transaction `tx`; its id, or `null` when its `key` is queued |
| `dovydb_jobs.finishIn(tx)` | Ends the running job in `tx`, with the handler's own writes |
| `dovydb_jobs.backend(store)` | The queues of a `Database` or a `ClusterDatabase`, for `Workers` and `jobs.enqueue` |
| `jobs.enqueue(backend, args, job, ...)` | Adds a job in a transaction of its own |
| `jobs.Workers(backend, concurrency = 16, queues = [], lease = 30s, poll = 5s)` | The workers of a process: `run(grace)`, `stop()`, `report()`, `every(interval, args, job)`, `cron(expression, args, job, zone)` |
| `jobs.current()`, `jobs.fence()` | The job a handler runs, and its fence |
| `jobs.Abandon(reason)` | The error that makes a job dead at once |
| `Backend.counts`, `dead`, `revive`, `remove` | A queue's state, and its dead jobs |

## The data models

| Package | Entry points | Page |
|---|---|---|
| `db/documents` | `createCollection`, `collection`; `Collection` with `insert`, `find`, `update`, `delete`, indexes on paths, `live` | [Data models](data-models.md) |
| `db/keyspaces` | `createKeySpace`, `keySpace`; `KeySpace` with `get`, `put`, `putIfAbsent`, `compareAndSet`, `expire`, `delete`, `scan`, `find`, indexes, `setTtl` | [Data models](data-models.md#key-spaces) |
| `db/vectors` | `createVectorIndex(catalog, kv, name, VectorConfig)`, `vectorIndex`, `rebuildVectors`, `reembedVectors`; exact and HNSW search with filters, `watch` | [Data models](data-models.md) |
| `db/search` | `createSearchIndex(catalog, kv, name, SearchConfig)`, `searchIndex`; `SearchIndex` with `put`, `putAll`, `remove`, `get`, `search`, `searchText`, `count`, `highlight`, `facets`, `stats`, `fold`, `live`; `matchAll`, `matchAny`, `phrase`, `prefix`, `fuzzy`, `parseQuery`; `addLanguage`; `TextSearch()` for SQL | [Full-text search](full-text-search.md) |
| `db/hybrid` | `hybridSearch`, `fused`; `Hybrid()` for SQL | [Full-text search](full-text-search.md#with-vectors) |
| `db/geo` | Points by distance, box, polygon and nearest; shapes in an R-tree; `GeoIndex.live`; `Geometry` with `parseGeometry`, `toWkt`, `toWkb`, `toGeoJson`, `relation`, measures, `transformed`, `addSystem`; `Gis()` for SQL | [Geospatial data](geospatial.md) |
| `db/graph` | `createGraph`, `graph`; nodes, typed edges, traversals, shortest paths, `parsePattern`; `declareNode`, `declareEdge`, `renameLabel`, `renameEdgeType` | [Data models](data-models.md) |
| `db/timeseries` | `createTimeSeries`, `timeSeries`; buckets, downsampling, retention, `Rollup`, `maintain`, `TimeSeries.live` | [Data models](data-models.md) |
| `db/migrate` | `Embedded(db)` with `schema`, `check`, `diff`, `writeDiff`, `versions`, `command`; `Models().add<T>()`; `@Indexed`, `@KeySpace`, `@Vector`, `@GeoIndexed`, `@Node`, `@Edge`, `@Series`; `models(db)` in a code migration | [Changing a schema](data-models.md#changing-a-schema) |

## Replication and clusters

| Declaration | What it does | Page |
|---|---|---|
| `ReplicatedDatabase` (`db/replica`) | The whole database on 3 or 5 nodes as one Raft group; read replicas as learners; `addReplica`, `removeReplica`, `promote` | [Replication](replication.md) |
| `ClusterDatabase` (`db/cluster`) | The key space in ranges, a Raft group per range, serializable transactions across ranges and nodes; `begin`, `transact`, `rebalance`, `rebalanceOnMembership` | [Clusters](clusters.md) |
| `ClusterTransaction` | `get`, `scan`, `put`, `delete`, `commit`, `rollback`; always serializable | [Clusters](clusters.md) |
| `ClusterDatabase.backup`, `backupSince`, `restore`, `archiveNow` | Cluster backups consistent at one point, incremental, rolled forward from the archive | [Backup and restore](backup-and-restore.md) |
| `S3BackupStore` (`db/s3`) | Backups in S3 and the stores that speak its protocol | [Backup and restore](backup-and-restore.md) |

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
