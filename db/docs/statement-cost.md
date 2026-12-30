# What a statement costs

One fiber runs the engine of a database, and every session asks it for what it needs. Each question is a round trip: the session's fiber sends a call, sleeps, and wakes with the answer. The engine's fiber answers all sessions in turn. So the number of round trips, more than anything else, decides how many short statements a server runs in a second. This page is the design, for those who change it.

## What a short statement asks

| Statement | Round trips |
|---|---|
| `select` by primary key or unique key, of a row read lately | 0 |
| The same of another row | 1 |
| `insert`, with or without `on conflict (key)`, of one row into a table with one key, prepared | 1 |
| `insert ... on conflict (key) do update` in any other table, of a row that is there | 6 at most |
| `insert` in any other table, of a new row with one unique key | 3 at most |

Tests hold the server to these figures (`db/sql/src/sql_test.dovy`). `Database.engineCalls()` counts the calls, so you can measure any other statement the same way.

These things keep the numbers low.

## The catalog is held in memory

To run a statement, the SQL layer must know the table, its constraints and its indexes, and whether the name is a view or a collection. It asks the catalog (`Catalog.find` and `Catalog.list`) several times for each statement. A database keeps what the catalog answered (`CatalogCache`), for all its sessions, with a version: the newest visible commit that changed the catalog.

- **A change drops what is held.** When such a commit becomes visible, the engine tells the cache its number before it answers anyone. A session that waited for the table's lock looks the table up after it gets the lock, so it finds the table as the change left it.
- **A read that a change overtook is not kept.** A session notes the version before it reads. If the version has moved when the answer comes, the cache refuses it.
- **Who uses it.** `ReadCommitted`, which sees the catalog as it is now, and `RepeatableRead` when nothing changed the catalog after its snapshot. A `Serializable` transaction reads the catalog itself, so that its commit checks those reads too. So does a transaction that changed the catalog, which must see its own changes.
- **When the disk fails** and the last commits are in doubt ([how the log is synced](log-sync.md)), nothing is held until the doubt is over.

On a [cluster](clusters.md#the-catalog-on-every-node), every node holds the catalog the same way, and each commit is checked against the catalog its ranges know.

## A transaction that only reads is not started in the engine

A `ReadCommitted` transaction reads what is committed at each read. The engine has nothing to keep for it until it writes. So `Store.beginTxn(ReadCommitted)` asks the engine nothing. The engine answers the reads of such a transaction as they come, and starts the transaction at its first write or savepoint. A transaction that never wrote ends without a call.

If a read comes while commits are in doubt, the engine does start the transaction. It must remember that read: the transaction may not write what it saw then.

`Database.begin` starts every transaction at once, because it gives its snapshot.

## A row is found by its key in one call

The entry of a primary key or unique key holds the id of the row, and the row is under that id. `Kv.kvThrough` reads both in one call. The engine only copies the bytes: the session decodes the row, evaluates the statement and writes the answer, so sessions do that work at the same time.

## A row read lately is found without a call

The engine keeps the values it was asked for in a map that sessions read themselves (`RowCache`, 64 MiB by default). A `ReadCommitted` transaction that has written nothing and holds no lock looks there first.

- **Only the engine writes it.** It keeps a value when that is what is committed now. When it shows a commit to readers, it first puts the commit's values in place of the old ones. So a session finds what the engine would have answered.
- **A commit of several rows is not seen by halves.** A counter is odd while values change. A session that reads two keys, a unique key's entry and its row, checks that the counter did not move in between, and asks the engine if it did.
- **When the last commits are in doubt**, nothing is held.

## How a read by key is done is worked out once

A prepared `select` with `=` on all the columns of a primary key or unique constraint, and nothing else in its condition, keeps its plan: the table, the key, the columns it gives (`db/sql/src/point.dovy`). The next runs make the key from the parameters and read. Outside a transaction such a read asks for no table lock: it reads the row, then looks whether the catalog changed meanwhile, and goes the ordinary way when it did. It asks for the lock as soon as any table is locked against readers. The plan is dropped when the catalog changes. A value of another type than its column's goes the ordinary way.

## An insert by key is one step of the engine

A prepared `insert` of one row that is a transaction of its own, alone or with `on conflict (key)`, keeps its plan too (`db/sql/src/upsert.dovy`). The session makes the values, takes the locks any insert takes, and hands the engine a step: look the key up, write the row or change the one that is there, commit. The next commit cannot come between the look and the write.

- **For which tables**: rows with one primary key or unique constraint and nothing else to keep in step, so no other index, no `check`, no foreign key either way, no generated or encrypted column.
- **For which changes**: `do nothing`, or `do update set` with constants, parameters, `excluded.column`, and `t.column + n` for a counter.
- **A row that another transaction holds** is not waited for in the engine, which serves everyone. The step gives up and the statement goes the ordinary way, which waits.

An `update` that leaves a key as it was takes no lock on the key, only on the row.

## Any other plain insert is one step too

An `insert` without `on conflict` that is a transaction of its own (`db/sql/src/insertion.dovy`) makes the values of its rows first: serial numbers, defaults, generated columns, `check` conditions, and what `returning` shows. Then one step of the engine looks its unique keys up, writes the rows with their keys and index entries, and commits. What it needs to know of the table is kept in the session until the catalog changes, so it need not be a prepared statement.

- **For which inserts**: at most 1,000 rows of constants, parameters and sums of them, into a table without foreign keys, encrypted columns or an extension's index.
- **Its keys are locked in one call before the step**, and until its answer: a transaction that waits for a key looks it up once the rows are visible. If another transaction holds one of the keys, the insert goes the ordinary way, which waits.

## The rows of any other insert travel together

An `insert` of many rows that goes the ordinary way makes all their values, then locks and looks up their unique keys in one call, then sends the rows to the engine without waiting for the answer while it prepares the next ones. An error is given by the next call, or by the commit.

## What is left

The commits of a server that writes wait for the disk, not for the engine: a write takes as long as the sync it shares. For reads, the two messages on the socket are most of the time. The [runs before and after](../../bench/results/2026-12-25-statement-cost-before-after-linux-arm64.md) have the figures.
