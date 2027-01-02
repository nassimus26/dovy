# Transactions

Every read and write runs in a transaction. Transactions see a snapshot (multi-version concurrency control), so readers never wait for writers. A transaction that only read is never refused at commit.

## Isolation

`db.begin(isolation)` or `begin isolation level ...` in SQL. The default is `Serializable`.

| Level | What a transaction sees | When its commit is refused |
|---|---|---|
| `Serializable` | One snapshot for the whole transaction | When a later commit changed anything it read, scanned or wrote: the result is as if transactions ran one at a time |
| `RepeatableRead` | One snapshot for the whole transaction | When a later commit wrote a key it wrote (snapshot isolation; write skew is possible) |
| `ReadCommitted` | Each read sees what is committed, and durable, when it runs | Never |

Under `Serializable` and `RepeatableRead`, writing a row that another transaction changed after the snapshot fails at once with `40001`, as PostgreSQL does.

A refused transaction should be run again. `db.transact` does that, up to `attempts` times:

```kotlin dovy
let total = db.transact { t ->
    let n = (t.get(key)? ?? Bytes.empty()).count
    t.put(key, value)?
    Ok(n)
}?
```

The isolation levels are checked by a history checker in the tests (`history_test.dovy`), which builds the dependency graph of many concurrent transactions and looks for the cycles each level forbids.

## Locks

Locks follow PostgreSQL's modes and conflict tables, so code written for it behaves the same:

- Row locks: `KeyShare`, `Share`, `NoKeyUpdate`, `Update` (`select ... for key share | share | no key update | update`). `put` takes `NoKeyUpdate` on the row it writes and `delete` takes `Update`.
- Table locks: `AccessShare` up to `AccessExclusive` (`lock table t in share mode`).
- Advisory locks: `t.lockAdvisory(key, shared)`.

Each lock call says what to do when the lock is held: `LockWait.Block` (wait, optionally up to `limit`), `NoWait` (fail with `55P03`) or `SkipLocked` (return false; `select ... for update skip locked` skips the row). A wait that runs past `limit` fails with `55P03` too.

Deadlocks are found when a wait starts, by a search for a cycle in the wait graph. The youngest transaction in the cycle is refused with `40P01`.

## Savepoints

`let m = t.savepoint()` and `t.rollbackTo(m)` undo the writes and release the locks taken since the mark. In SQL: `savepoint s`, `rollback to s`, `release s`.

## Durability

A commit returns once its log record is on disk. Commits that arrive while the log is being synced share the next sync (group commit), so throughput grows with the number of concurrent writers. Reads do not wait for syncs: a transaction sees the commits that are durable, so nothing it read can be undone by a crash. [How the log is synced](log-sync.md) has the details.

After a crash, the database opens with every acknowledged commit and no part of one that was cut short: each log record carries its length and checksum, and recovery stops at the first record a crash tore, then cuts it off before writing anything new. Damage found anywhere else (a log segment that later segments follow, a table block whose checksum fails) is reported as corruption (`XX001`) instead of being skipped or read as data. These cases are tested by cutting the log at every kind of byte offset, adding noise after the cut, and flipping bits in tables (`products/db/core/src/crash_test.dovy`).

## Errors

| SQLSTATE | Meaning | What to do |
|---|---|---|
| `40001` | Serialization failure | Run the transaction again |
| `40P01` | Deadlock, this transaction was chosen | Run it again |
| `55P03` | Lock not available (`nowait`, or the wait timed out) | Retry later or skip |
| `42P01` | No such object | |
| `42P07` | The object already exists | |
| `42704` | Its data model is not linked into the program | Import the model's package and add it to the catalog |

`DbError.code` gives the SQLSTATE; the PostgreSQL server sends it to clients unchanged.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
