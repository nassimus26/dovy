# Storage format

How Dovy-DB keeps data on disk, why it is built this way, what else was considered, and when the choice should be looked at again. The decision is recorded in [decisions.md](../../spec/decisions.md) ("Dovy-DB storage engine").

## The decision: a log-structured merge tree

Every data model writes ordinary versioned keys into one key space, and one engine per node stores that key space as an **LSM tree**: commits go to a write-ahead log and an in-memory sorted table (the memtable); a full memtable is written out as an immutable sorted file (a table, often called an SSTable); background compaction merges tables.

It was chosen in the database's design ([First projects, 3.3](../../docs/first-projects/01-sharded-database.md#33-storage-engine)) for four reasons, in order of weight:

1. **The cluster needs files it can ship.** Dovy-DB's second milestone shards the key space into ranges replicated by Raft. Moving a range or catching up a replica is cheapest when the data is in immutable sorted files that can be copied whole and checked by checksum; a B-tree's pages are changed in place and must be copied at one consistent moment or rebuilt row by row. The same property makes hot backups simple: a backup pins the current tables (they never change), copies them, and copies the log written since. Incremental backups and the shared-table object store come from the same fact.
2. **Writes are sequential.** A commit appends to one file and syncs it once (and concurrent commits share that sync); flushes and compactions write whole files from start to end. On SSDs, sequential writes keep the drive's own write amplification low and its lifetime long; on cloud volumes they get the full bandwidth that random page writes do not.
3. **MVCC fits it naturally.** Each key is stored with its commit timestamp, newest first, so a snapshot read is a seek to `(key, snapshot timestamp)`; old versions are dropped by compaction once no open snapshot can see them. A B-tree must keep old versions elsewhere (an undo log, as InnoDB and Oracle do) or in the heap with a vacuum process (as PostgreSQL does).
4. **It compresses.** Immutable blocks can be compressed whole (planned, see below), and column chunks are already encoded per column; pages that are rewritten in place compress poorly and fragment.

The costs, accepted knowingly:

- **Read amplification**: a point read may look in the memtable and in several tables. Bloom filters (10 bits per key, about 1% false positives) skip the tables that do not hold the key, and a block index finds the one block to read.
- **Space amplification** until compaction runs: overwritten and deleted keys stay in older tables for a while.
- **Write amplification from compaction**: each key is rewritten each time it is merged. Compaction is size-tiered (see below), so a key is rewritten about as many times as the database doubles in size.

## Alternatives considered

| Design | Used by | Why not, for Dovy-DB |
|---|---|---|
| B+tree with pages updated in place, a WAL and a buffer pool | PostgreSQL, InnoDB, SQL Server, SQLite | Best read latency and no compaction; but pages are not shippable files, MVCC needs a separate undo or vacuum mechanism, and random page writes cost more on SSDs and cloud disks. The strongest alternative; a B+tree would be the choice for a single-node OLTP database that never moves data between machines |
| Copy-on-write B-tree, no WAL | LMDB, BoltDB | Excellent reads and simple recovery, but one writer at a time, every commit rewrites the path from leaf to root (high write amplification for small transactions), and free-page reuse fragments the file |
| Hybrid: LSM for writes, B-tree-like read structures | WiredTiger (both), Bw-tree, TiKV's Titan for large values | More moving parts than a first version should carry; the LSM's interface (ordered keys, snapshots, files) leaves room to add a read-optimised layer later without changing any data model |
| Separate engines per model (a B-tree for rows, files for columns, a graph store) | Many multi-model products glued together | Loses the single transaction, backup and replication path that lets one transaction touch a table, a document and a vector index |

## On disk, today

A database directory holds:

| File | Content |
|---|---|
| `MANIFEST` | The next file id, the commit clock, the first log segment still needed, and the ids of the live tables. Replaced atomically: written to a staging name, synced, then renamed, then the directory synced |
| `LOCK` | Empty. An open database holds the system's lock on it (`File.tryLock`), so a second open, in the same program or another, fails with `55006`. The system gives the lock back when the program ends, even by a crash or `kill -9`; the file left behind means nothing |
| `wal-NNNNNN.log` | Log segments. A new one starts at each open, flush and `rotateLog` |
| `NNNNNN.sst` | Tables, immutable once written |

**Log records.** Each committed transaction is one record: its length (4 bytes) and CRC-32C (4 bytes), then the commit timestamp, wall-clock time (for point-in-time recovery) and its changes (key, and value or deletion). A commit returns after its record is written and `fdatasync` ended, in a fiber beside the engine; the records of commits that arrive while a sync is running wait in memory and share the next one (group commit, [how the log is synced](log-sync.md)).

**Tables.** Entries `(key, commit timestamp) -> value or deletion` sorted by key, then newest timestamp first, in data blocks of about 4 KiB; each block ends with its CRC-32C. After the data blocks come an index block (the last key, offset and length of each data block), the Bloom filter (whole bytes, 7 probes), and a 40-byte footer with the index and filter positions and a magic number. A table is opened by reading the footer, then the index and filter, all checked.

**Compaction.** When there are more than `maxTables` tables (4 by default), the newest tables are merged into one (size-tiered).

- Small tables from recent flushes merge often. A big old table is rewritten only once the tables above it add up to its size.
- The merge streams a block of each table at a time, so it needs little memory.
- It keeps every version an open snapshot may still read, and drops a deletion only when no older table may hold its key. A flush applies the same rule.
- `Db.compact()` merges every table.
- The merge runs in its own fiber while writes go on (`Options(backgroundMerges = false)` runs it inside the flush). A crash in the middle of a merge leaves the old tables in place. Writes wait only when the tables reach three times `maxTables`.

**Flushes.** A full memtable is set aside, and its table is written in a fiber of its own too. New commits go to a new memtable and a new log segment. Reads look in the new memtable, then in the one set aside, then in the tables. The old log segment is removed only once the manifest names the new table, so a crash before that replays both segments. When the table cannot be written, the memtable set aside goes on serving reads, and the flush is tried again.

Leveled compaction is planned.

### Rows and their keys

A row is one entry, under `R/<table>/` and its number. There are two ways to number rows:

- **By the primary key**, in a table created with a primary key of one whole number column. The row is then the only entry of that key.
- **In turn**, in every other table: one without a primary key, one whose key has several columns or another type, one created with `spread`, and every table created before 0.6. Each primary key then has an entry of its own that names the row.

Unique constraints and indexes always have entries of their own. Tables of both forms work side by side, in one database and in one statement, and an older table keeps its form. To give an old table the new form, create a new one and let a program copy the rows.

A release before 0.6 does not know a table kept by its key, or one with `spread`: it answers that the relation is not a table, and does not read or change it.

**Column tables** are not a separate file format. A chunk of up to 65,536 rows is stored as keys of the same engine: per column, the encoded values (run lengths, a dictionary, bit packing from the minimum, or plain, whichever is smallest) and their statistics (minimum, maximum, null count). The row-format delta store and the delete marks are keys too, so column tables get snapshots, locks, recovery and backups from the engine unchanged, and a scan reads only the keys of the columns it names.

**Recovery.** Open reads the manifest, opens the tables it names, removes files it does not name (half-written tables, staging files a crash left), then replays the log segments in order. A record that is short or fails its checksum ends the newest segment (the write a crash cut short, never acknowledged): that tail is cut off before anything new is written. A bad record in a segment that later segments follow is damage, and opening fails with `XX001` rather than replaying around a gap. A block that fails its checksum is reported, never read as data. Tested in `db/core/src/crash_test.dovy`.

**Direct I/O for the log.** With `Options(directLog = true)` log segments are opened with direct I/O (`O_DIRECT`, or `F_NOCACHE` on macOS), so commits do not fill the page cache the tables' block cache already covers. Direct writes cover whole 4096-byte blocks: each record is written with the bytes of the block it starts in, padded with zeros to the end of its last block, and the segment keeps that partial block in memory to write again with the next record. Recovery stops at a record header of length 0 whose rest of the segment is all zeros: that is padding, not a torn write, so a padded segment that later segments follow is not damage. Where the file system refuses direct I/O (tmpfs on older kernels, some network file systems) the segment is written buffered, as by default.

## Measured, and what is next

A first benchmark against SQLite (WAL journal, `synchronous = full`, same machine, same Dovy program driving both: `db/bench`) shows durable commits at about 0.7x SQLite's rate with one writer and about 2.4 times its single-writer rate with 16 concurrent writers through group commit, but bulk loads, point reads and scans one to two orders of magnitude slower. Those numbers come from the engine's present simplicity, not from the LSM design: tables are read through whole-block decoding into lists without a block cache, scans materialise every row, the engine runs on one fiber, and compaction is full. The work to close the gap, in order: a block cache and in-place block reads, streaming iterators instead of lists, leveled compaction, block compression, and the vectorised column scan.

Second run (2026-12-10, after a lock table indexed by resource, merged scans, one engine call per write, a shared 32 MiB block cache and bisection inside blocks):

| Workload (rows) | Dovy-DB | SQLite | Ratio |
|---|---|---|---|
| Durable commits, one writer (2000) | 6661/s | 12146/s | 0.5x |
| Durable commits, 16 fibers, group commit (2000) | 28029/s | | 2.3x SQLite's single writer |
| Bulk load, row table (100000) | 107520 rows/s | 972407 rows/s | 0.1x (was 0.01x) |
| Bulk load, column table (100000) | 75163 rows/s | 972407 rows/s | 0.08x |
| Point reads by key (50000) | 142355/s | 398214/s | 0.36x (was 0.04x) |
| Range scan and sum, row table (100000) | 6/s | 307/s | 0.02x |
| Range scan and sum, column table (100000) | 14/s | 307/s | 0.05x |
| SQL sum with a range, column table (100000) | 14/s (under 1/s before grouping by hash) | 323/s | 0.04x |

What is left is mostly above the engine: a scan still builds a list of every row and decodes each into values, and the SQL path evaluates row by row. Next: streaming scans, aggregates pushed into the column scan, and a batch call for many reads in one round trip to the engine.

Third run (2026-12-11, release build of main 19e6093: rows skip unused columns, integers read eight bytes at a time and packed columns unpacked through a bit buffer, flushed blocks kept in the block cache, table keys built in one buffer, and flushes that leave out deletions with nothing under them, which a column table's moved delta rows used to leave for every scan to step over):

| Workload (rows) | Dovy-DB | SQLite | Ratio |
|---|---|---|---|
| Durable commits, one writer (2000) | 6689/s | 13799/s | 0.5x |
| Durable commits, 16 fibers, group commit (2000) | 28932/s | | 2.1x SQLite's single writer |
| Bulk load, row table (100000) | 161535 rows/s | 1036137 rows/s | 0.16x |
| Bulk load, column table (100000) | 103600 rows/s | 1036137 rows/s | 0.1x |
| Point reads by key (50000) | 341124/s | 437403/s | 0.78x |
| Range scan and sum, row table (100000) | 24/s | 326/s | 0.07x |
| Range scan and sum, column table (100000) | 159/s | 326/s | 0.49x |
| SQL sum with a range, column table (100000) | 89/s | 326/s | 0.27x |

A point read now costs about 16,000 instructions, of which about 6,000 are the round trip to the engine's fiber and 3,800 the lookup itself. Row scans still pay for a list of entries per table and a reference count per value; streaming scans are the next step for them.

Fourth run (2026-12-11 evening, release build of main e806563: table scans and aggregates run inside the engine with rows streamed from the cached blocks, aggregates folded during the scan without building rows, and column chunks with no null filtered as plain integers):

| Workload (rows) | Dovy-DB | SQLite | Ratio |
|---|---|---|---|
| Durable commits, one writer (2000) | 7407/s | 12021/s | 0.62x |
| Durable commits, 16 fibers, group commit (2000) | 32441/s | | 2.7x SQLite's single writer |
| Bulk load, row table (100000) | 156829 rows/s | 1100591 rows/s | 0.14x |
| Bulk load, column table (100000) | 111493 rows/s | 1100591 rows/s | 0.10x |
| Point reads by key (50000) | 314089/s | 453796/s | 0.69x |
| Range scan and sum, row table (100000) | 29/s | 337/s | 0.09x |
| Range scan and sum, column table (100000) | 198/s | 337/s | 0.59x |
| SQL sum with a range, column table (100000) | 208/s | 337/s | 0.62x |

The SQL sum is now faster than the scan through the table API, since it folds as it scans while the scan still returns every row. Point reads vary by about 10% between runs on this machine. The gaps left are bulk loads (each row goes through the engine fiber) and row scans (each row's values are decoded and counted).

## When to revisit

- If point-read latency stays far behind a B-tree after the block cache and leveled compaction land, add a read-optimised layer (a B-tree index over the newest level) rather than replace the engine.
- If a deployment is single-node, read-heavy and never moves data, a B+tree engine could be offered as a second engine behind the same key-value interface (`Kv`), since no data model depends on the LSM directly.

## Encryption at rest

Encryption is decided in [decisions.md](../../spec/decisions.md) ("Dovy-DB encryption at rest") and specified in [Security](security.md): per database (every file), per table or collection, and per column or field, with envelope keys and rotation.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
