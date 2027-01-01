# Queues, expiry and counters

Job queues, caches, sessions and counters are hard on a database made for rows that live long. This page is about what Dovy-DB does for them in its engine, so that they need no second system, and about what each feature costs.

| Trouble in a database made for long-lived rows | What Dovy-DB does | State |
|---|---|---|
| Expired rows stay until a sweep job deletes them, and are read until then | Rows expire in the engine: never read once expired, reclaimed by merges | Works |
| Workers ask for jobs at an interval | A wait on a queue ends when a commit adds a job | Works |
| Every update of a job leaves a dead version, kept as long as any transaction is open | A queue keeps one version of a job; a finished one is removed in place | Works |
| Increments of one row queue on its lock | Increments are merged in memory and committed in groups | Works |

## Rows that expire

```sql
create table sessions (id text primary key, person text)
  with (expire_after = '30 min');          -- since the row was last written

create table offers (name text, until timestamptz)
  with (expire_at = until);                -- at the time the row holds
```

A row whose time has passed is gone for every read: `select`, `count(*)`, an index, `on conflict`, a join, a table scan on another node. No job deletes it, so no stalled job can leave it readable. Its index entries and unique keys carry the same time and go with it, so its key can be used again at once.

- `expire_after` takes a number of seconds or a text such as `'90 s'`, `'30 min'`, `'1 day 12 hours'`. Every write of the row starts its time again; to keep a session alive, `update` it.
- `expire_at` names a column: a timestamp (in UTC when it gives no offset) or a number of seconds since 1970. A row where it is null does not expire. A text that is no time is refused with 22007.
- `alter table t set (expire_after = ...)` applies to rows written from then on, and `reset (expire_after)` stops it for them. Rows already there keep the time they were written with until they are written again.

From Dovy, a table takes an `Expiry`, and a bucket's value takes a time to live:

```dovy
catalog.createTable(tx, "sessions", columns, expiry = Expiry.After((30min).nanos))?
bucket.put(tx, "session:42", bytes, ttl = 30min)?
```

**The space comes back** when the engine flushes and merges its tables, as for a deleted row: an expired one is dropped by the first merge that reaches it. Merges come with writes: under a steady load the space of expired rows stays in proportion to that of the live ones, and in a database that nothing writes to any more they stay on disk, unread, until it is written to again. A transaction left open delays this only for the rows that expired after it began.

**Which clock.** A read committed statement looks at the clock at each read. A repeatable read or serializable transaction keeps the time it began, so a row does not vanish between two of its reads.

**What it does not do:**

- No trigger, live query or change feed hears of an expiry: nothing is written when a row expires. A reader that keeps a copy must keep the time too.
- A full-text or spatial index of such a table keeps its entries for the rows that expired: no answer shows them, but they take space, count in the word statistics behind `_score`, and make `count(*)` and ranked `limit` read the rows found. Where rows expire fast, drop and create the index now and then.
- A foreign key cannot point at a table whose rows expire, since it promises that they stay (0A000). A table whose rows expire can point at others.
- Tables stored by column and tables that keep their history cannot expire (0A000).
- The time is stored in the clear, also in an encrypted table: merges read it without the key.

**On a cluster** the time travels with the row to every replica, through a failover, a range that moves, a backup and its restore. The leader of the row's range decides by its own clock, so nodes whose clocks differ by a second may disagree for a second, once, when the leader changes. Every `expireEvery` (1 minute) each leader removes what expired from its ranges through their logs, so every replica removes the same rows. That pass reads the expiring tables from end to end; raise `expireEvery` if they are large and space matters less than reads.

## Waits woken by a commit

A worker with nothing to do does not ask again and again. It waits, and the commit that adds a job ends the wait, once the job is on disk. So does the time of a delayed job, and the end of the lease of a worker that died. `dovyflow.Workers` does this by itself; from Dovy, any `Store` has it:

```dovy
let due = db.awaitJob("mail", 5s)?       // false when the time passed first
```

- A transaction that is rolled back wakes no one.
- Every worker process that waits on the queue is woken, and one of them gets the job. Within a process one fiber waits per queue, however many jobs run at once.
- A worker still looks for itself every `poll` (5 seconds): that is how long a lease taken by another worker after the wait began can go unnoticed.

**On a cluster** the wait is held by the leader of the range the queue is in, which hears of every commit there, whichever node made it. It is asked again each second, so when a leader is lost, waiting workers find the new one within a few seconds, and a job added meanwhile is not missed: each new wait begins with a look.

## Queue storage

A job is written when it is added, when it is claimed and when it ends. In a table with versions, a million jobs leave millions of dead versions, and one long report keeps them all, since it might still read them. Workers then step over them at each claim.

A queue keeps one version of each job: the newest. A change replaces it in memory, and the end of a job removes it there, whatever transactions are open. A job that comes and goes between two flushes never reaches a table file. One that did leaves a deletion. When the deletions reach half the entries of an older file, the next merge takes that file in and drops both, whatever its size, so the space of finished jobs comes back as merges run. Claims remember where the head of the queue is, so they do not step over those deletions.

The price is that a queue has no past. A transaction of any isolation level sees the jobs as they are committed now, not as they were when it began. Its own changes to a queue are checked at commit like any other.

**On a cluster** each replica removes a finished job when it applies the commit that ended it, and keeps no mark of it. A transaction that lists a queue is therefore not refused when a job in the list ends before it commits; one that claims or ends a job is, when another did so first.

## Counters

A page's views, a quota, the stock of a product seen by thousands at once: one row that everyone updates, and each update waits for the one before to commit. A counter is not a row. An increment is added to a sum in memory, and one fiber commits the sums of all counters, one commit after the other. While a commit is on its way to the disk, the next gathers. Ten or ten thousand increments of a counter in that time cost one write, and nobody waits for a lock.

```dovy
let c = db.counters()
c.add("views:42")?                    // returns at once; on disk within about 50 ms
c.addExact("credits:ada", 10)?        // returns once it is on disk
c.addIn(tx, "orders", 1)?             // with the transaction's other writes, or not at all
let n = c.value("views:42")?
```

```sql
select counter_add('views:42', 1, false);   -- at once
select counter_add('credits:ada', 10);      -- on disk when it answers
select counter_get('views:42');
select name, value from counters('views:');  -- those whose names start so
```

| | Returns | A crash loses | Use it for |
|---|---|---|---|
| `add` | at once | what came in the last `window` (50 ms, set by the first `db.counters(window = ...)`) and the commit after it | Views, statistics |
| `addExact`, `counter_add` | when the commit that holds it is on disk | nothing it answered for | Credits, quotas |
| `addIn`, `counter_add` in a `begin` block or in another statement | with the transaction | nothing committed | What must agree with other rows |

- `value` and `counter_get` count every increment this process made before the call, and what the others have committed. A read is a look: a serializable transaction that reads a counter is not refused because it moved since. So do not decide by it alone what must never go below zero; for that, lock a row.
- `addIn` writes a small key of its own, so transactions on one counter never wait for each other. A later commit of the sums folds these into the total.
- `set(name, value)` replaces a counter; `close()` on the database commits what is still in memory.
- An error of `addExact` says that no commit was confirmed within `limit` (10 seconds): the increment may still be counted. The process keeps trying, and each batch carries a mark by which it is never counted twice.
- A counter holds 64 bits and stops at the ends of that range.

**On a cluster** each node keeps a total of its own for a counter, and the value is their sum, so nodes that count at once do not conflict. An increment is as safe as any commit there: a majority of the range's replicas has it. While a range has no leader, increments gather in memory, and are committed when it has one again.

## On a cluster

Each feature is replicated like the rest of the database: what a commit acknowledged survives the loss of a node, and moves with its range when ranges are rebalanced. What differs is said under each feature.

### On nodes of their own

The argument for a second system is that one can fail, or be overloaded, without the other. A cluster can give queues, counters and cache tables nodes of their own, and stay one database: the same SQL, the same transactions, one thing to back up and upgrade.

A node says its group when it joins, and then keeps only what is placed on that group:

```dovy
let node = cluster.join(ClusterConfig(name = "side-1", seeds = seeds, labels = databaseLabels(4, group = "side")))?
```

```dovy
db.keepOn(QUEUE_KEYS.bytes(), after(QUEUE_KEYS.bytes()), "side")?       // every queue
db.keepOn(COUNTER_KEYS.bytes(), after(COUNTER_KEYS.bytes()), "side")?   // every counter
```

```sql
alter table sessions set node_group = 'side';   -- a table and its indexes; '' brings them back
```

The ranges move while they are in use. From then on repairs, rebalancing and draining place them only on nodes of `side`, and place nothing else there. Give the group three nodes, so that it survives the loss of one.

| When | Still works | Fails |
|---|---|---|
| All nodes of `side` are down | Every other table | Queues, counters and the tables kept there: an error, after the time a call may take. A transaction that adds a job |
| All other nodes are down | Queues and counters, from Dovy and from SQL | Every table, also those on `side`: a statement reads the list of tables, which is with the others |

A transaction that adds a job and writes a row needs both groups: that is the price of having both or neither. If the row must be saved even when the queue cannot be reached, or the two must not share even their software, keep the queue in [Dovy-Cache](../../flow/flow/docs/on-dovy-cache.md).

## When to use Dovy-Cache instead

A database and a cache in one process fail together. When a cache or a queue must keep working while the database is down, or must not take its memory and disk, run [Dovy-Cache](../../cache/docs/README.md) beside it: the `dovyflow` package has the same API on both.

## Measured

Against PostgreSQL 17.11 and Redis 8.12.2, each server on 4 CPUs of one machine, on 24 December 2026. The [results](../../../bench/results/2026-12-24-jobs-vs-postgres-redis-linux-arm64.md) have every number, the settings and what a crash may lose in each case.

![One counter raised by 64 clients: Dovy-DB over SQL 27,912 increments a second and 219,209 windowed, PostgreSQL 7,404, Redis 225,809](../../../site/img/jobs/counter.svg)

![Size after a million jobs: Dovy-DB 15 MiB, 166 with a transaction open all along; PostgreSQL 357 and 363](../../../site/img/jobs/queue-size.svg)

Counters and the size of a queue are where the engine's work shows. A transaction left open made PostgreSQL's queue three times slower, and Dovy-DB's no slower.

![Jobs taken and ended a second: Dovy-DB over SQL 10,664, PostgreSQL 34,313, Redis 72,543](../../../site/img/jobs/queue-done.svg)

![Cache operations a second: Dovy-DB over SQL 10,375 and in the program 66,130, PostgreSQL 190,739, Redis 189,742, Dovy-Cache 166,702](../../../site/img/jobs/cache.svg)

PostgreSQL's queue is three times faster than Dovy-DB's, and its cache in an unlogged table 18 times faster than an expiring table over SQL. These runs came before the log got [a fiber of its own](log-sync.md): until then reads waited for each sync. That change [doubled the cache over SQL](../../../bench/results/2026-12-24-log-sync-before-after-linux-arm64.md) and made the queue no faster. The next day a `select` by key came down to [one round trip to the engine](statement-cost.md), which [doubled the cache over SQL again](../../../bench/results/2026-12-25-statement-cost-before-after-linux-arm64.md), in runs of before and after.

**Since 0.5.7** both are faster than PostgreSQL, but for the time a job takes to reach its worker. On another machine, 2 cores a server, PostgreSQL 17 tuned ([every number](../../../bench/results/2026-12-30-dovy-db-0.5.7-vs-postgres-linux-x64.md)):

| | Dovy-DB 0.5.7 | PostgreSQL | Dovy-DB 0.5.6 |
|---|---|---|---|
| Jobs taken and ended a second | 16,354 | 13,931 | 10,448 |
| Jobs added a second | 25,276 | 22,816 | 19,013 |
| From an added job to its worker, median | 1.6 ms | 1.2 ms | 1.5 ms |
| Cache operations a second, each write on disk | 49,791 | 38,084 | 14,398 |
| Cache operations a second, not waiting for the disk | 65,788 | 44,464 | 17,348 |
| One counter raised by 64 clients, a second | 29,377 | 2,112 | 19,739 |

The same machine does not run both tables: compare the columns, not this table with the figures above.

The table's counter is `counter_add`. The same counter kept as a row, `update counters set n = n + 1 where name = 'hits'` from 64 clients, does about 23,700 increments a second in Dovy-DB, where those that wait share a sync, and 2,300 in PostgreSQL. `counter_add` does 28,600, takes no lock and stays the better way for a row that many clients raise.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like Dovy's specification and documentation.
