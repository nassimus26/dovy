# Dovy-DB's speed for 0.6.0

`dovy-db.bundle`: ref `lead06` = 729697710, 17 commits on the 0.6.0 sum 1c41e5aba. Only files under db/. Not on GitHub.

Speed against PostgreSQL 17, with where it is still behind: figures.md. The measured build also needs the runtime bundle and answer-together.patch.

`answer-together.patch`: one line in the server that uses `TcpStream.__answer`; only once the runtime's bundle (runtime-on-1c41e5aba) is joined.

The two runtime commits of the older package are left out. The one that starts a thread for each core the program may use (sched_getaffinity in sys.rs) and the one for the log's date (fs.rs) are not in 1c41e5aba; both are in 0.6.0/runtime/runtime-on-1c41e5aba.bundle.

## Each short way, and when it falls back

| Short way | Falls back to the ordinary way when |
|---|---|
| Rows found in memory by number (`RowRun`, memtable.dovy) | the key isn't `R/`, `U/`... with eight bytes at its end, there are over 32 such kinds, or an id lies over 256 beyond the last: those keys are in the hash map as before |
| `rowsNear`, `rowsAlong` (db.dovy) | the transaction wrote something, is serializable, commits are in doubt, or an object is encrypted (`isPlain`); per row when it isn't in memory, was written after the snapshot or can expire |
| Pages and spans read without entries (`valuesOf`) | the rows named don't lie in the order of the entries: `areNamed` checks each row's value, else the entries are read |
| Pages, spans and joins of rows kept by their key (`IndexDef.own`, `rowsIn`) | the span has ids on both sides of zero, except "the greatest n" when all n are at or above zero; counts; over 4,000 rows |
| Reads by an index held in memory (`HeldSpan`, rows.dovy; `keepSpan`, database.dovy) | see below |
| Joins in one step (`pairsOf`) | more than one join, sealed columns, types of extensions, over 4,000 pairs |
| Many rows with `on conflict` in one step (`upsert`) | see below |

### `HeldSpan`

The engine keeps the ids of the rows with one value in an index, once it is asked twice for that value, for up to 32 rows. Only values that are committed and safe on disk are kept (`owed <= visible`, no doubt, nothing encrypted). A commit drops the span of every entry it writes or deletes, while `turn` is odd, before anyone hears of it; a change of the catalog drops all. A reader looks at `turn` before and after: when it moved, or anything is missing, it asks the engine. A span without rows is never kept. Readers in a transaction that wrote or locked something, repeatable read and serializable always ask the engine.

`keepRun` does the same for a few rows side by side in a table kept by its key; the ids without a row are held as such, and a commit that writes one replaces it.

### `upsert` without the key's lock

- No row has the key: the lock of the key is taken (`kvHoldRow("", key.lock)`), as before.
- A row has it: the locks of that row are taken instead, the statement's and the row's. Who removes the row or changes its key holds these too, so the key can't go to someone else meanwhile.
- When a lock isn't free, or the row is gone after the lock, the whole step is taken back and the statement runs the ordinary way.
- It is left to the ordinary way from the start with: other unique keys, checks, foreign keys, generated columns, sealed columns, blind indexes, defaults not given, `returning`, a filter, sums above 1,000,000,000, or a statement that names a key twice.

A value left in the log changes nothing here: a commit gets the whole value, the place in the log (`Slot.stored`, `ValueRef`) goes beside it, and the memory table holds the whole value until the flush. So `upsert`, `rowsNear` and `rowsAlong` never see a place instead of a value. The flush now writes the place in `MemVersions.entryOf`, on the fiber that writes the table: only for the version that came with it, and not for a value that expires.

## Joined by hand, please look

- `Db.write`: writes go to the log in the order they came; with a feed or messages, by key, since `placeMessages` counts on that
- `Db.flushable`, `MemVersions`, `installFlush`: the values left in the log together with the flush that sorts beside the writes
- `MemTable.set` with a place in the log, and `RowRun`

## Tested, on Linux

- all packages of db/: core 198, sql 176, server 25, cluster 114, stress 29 and the others pass, 0 failed (sql, core and the server again after the last commit; the others ran on it too)
- against PostgreSQL 17, statement by statement: pgfuzz, kindfuzz, txfuzz, infuzz, spanfuzz (now also pages by the key, with ids below zero), keyfuzz, formfuzz: 0 different
- races: race_in, race_all, race_up and the new race_span.py (reads by an index, counts, joins and spans beside writers that move, delete and add rows in pairs; four seeds): no half commit, every client sees its own commit at once
- hard stops: killin 5 rounds, killup 4: nothing lost, no half statement

Not tested: Windows, Macs; killboth and tear beside 0.5.6 on this sum.
