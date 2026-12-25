# What a statement costs

One fiber runs the engine of a database, and every session asks it for what it needs. Each question is a round trip: the session's fiber sends a call, sleeps, and wakes with the answer. The engine's fiber answers all sessions in turn. So the number of round trips, more than anything else, decides how many short statements a server runs in a second. This page is the design, for those who change it.

## What a short statement asks

| Statement | Round trips |
|---|---|
| `select` by primary key or unique key, in its own transaction | 1 |
| The same in an open `ReadCommitted` transaction | 1 |
| `insert ... on conflict (key) do update` of a row that is there | 6 at most |
| `insert` of a new row with one unique key | 3 at most |

Tests hold the server to these figures (`db/sql/src/sql_test.dovy`). `Database.engineCalls()` counts the calls, so you can measure any other statement the same way.

Three things keep the numbers low.

## The catalog is held in memory

To run a statement, the SQL layer must know the table, its constraints and its indexes, and whether the name is a view or a collection. It asks the catalog (`Catalog.find` and `Catalog.list`) several times for each statement. A database keeps what the catalog answered (`CatalogCache`), for all its sessions, with a version: the newest visible commit that changed the catalog.

- **A change drops what is held.** When such a commit becomes visible, the engine tells the cache its number before it answers anyone. A session that waited for the table's lock looks the table up after it gets the lock, so it finds the table as the change left it.
- **A read that a change overtook is not kept.** A session notes the version before it reads. If the version has moved when the answer comes, the cache refuses it.
- **Who uses it.** `ReadCommitted`, which sees the catalog as it is now, and `RepeatableRead` when nothing changed the catalog after its snapshot. A `Serializable` transaction reads the catalog itself, so that its commit checks those reads too. So does a transaction that changed the catalog, which must see its own changes.
- **When the disk fails** and the last commits are in doubt ([how the log is synced](log-sync.md)), nothing is held until the doubt is over.

A cluster's transactions do not use it: they read the catalog where its range is.

## A transaction that only reads is not started in the engine

A `ReadCommitted` transaction reads what is committed at each read. The engine has nothing to keep for it until it writes. So `Store.beginTxn(ReadCommitted)` asks the engine nothing. The engine answers the reads of such a transaction as they come, and starts the transaction at its first write or savepoint. A transaction that never wrote ends without a call.

If a read comes while commits are in doubt, the engine does start the transaction. It must remember that read: the transaction may not write what it saw then.

`Database.begin` starts every transaction at once, because it gives its snapshot.

## A row is found by its key in one call

The entry of a primary key or unique key holds the id of the row, and the row is under that id. `Kv.kvThrough` reads both in one call. The engine only copies the bytes: the session decodes the row, evaluates the statement and writes the answer, so sessions do that work at the same time.

## What is left

The commits of a server that writes wait for the disk, not for the engine: a write takes as long as the sync it shares. For reads, the one round trip and the two messages on the socket are most of the time. The [runs before and after](../../bench/results/2026-12-25-statement-cost-before-after-linux-arm64.md) have the figures.
