# Replicating between databases

> Status: `create replication` runs (package `dovydb_replicate`, 2026-12-16): whole tables, columns, computed columns, filters, joins and groups, to another Dovy-DB database in the same program or to a Dovy-DB or PostgreSQL server; exactly once through crashes of either side (a kill -9 loop in `dovydb_stress replicate`) and through backups restored on either side; rows that fail stop it or are quarantined (`on_row_error`); a slot held back past `max_retention` or `max_retained_size` is released and the replication marked `lost`. Publications and subscriptions run over PostgreSQL's logical replication protocol (`pgoutput`, the server started with `PgServer.start(db, replication = { Publisher() })`): a Dovy-DB subscriber runs its select at the source and may join several publications of one source, **PostgreSQL 16's own `CREATE SUBSCRIPTION`** copies and follows a Dovy-DB publication, and **Debezium's PostgreSQL connector** captures it (its snapshot, then each change), checked by `dovydb_stress pgsub` against a real PostgreSQL and `dovydb_stress debezium` against Debezium 3.7. A replication can also write a Dovy-Stream (or Kafka) topic, one record per key, each batch one Kafka transaction with its state (package `dovydb_replicate_stream`). `@Replicated` and `@Published` declare both sides on types, checked against each other at compile time, the owner naming the databases each publication goes to (`@Published(to = [...])`, [Sharing a table between services](sharing-tables-between-services.md)), keep the subscription equal to the type (`create or replace subscription`) and report its health against `maxLag`; `dovy db contracts pull` writes a source's contracts package. [Status](status.md) keeps the list.

A service that owns its database often needs data that another service owns: the billing service needs the customers of the accounts service, the search service needs the products of the catalogue service. With one database per service, the same table ends up copied into several databases, and each team writes its own copier: a job that polls for changes, a queue that loses an event when a consumer crashes, a nightly full copy. Dovy-DB does this once, inside the database: a **replication** keeps a table of another database equal to the result of a query over this one, continuously, without losing or repeating a change.

This is not the [replication between nodes](replication.md) of one database, which keeps identical copies of the same data for safety. Here the databases are separate, belong to different services, and the copy is usually not identical: it can be the whole table, a few of its columns, columns computed from others, rows that pass a filter, or a combination of several tables joined together, like a view kept in another database.

```sql
create replication customers_for_billing
  to 'postgresql://sync@billing-db:5432/billing'
  into customers (key id)
  as select c.id, c.name, lower(c.email) as email,
            a.city, a.country,
            c.credit_limit * 100 as credit_limit_cents
     from customers c
     left join addresses a on a.id = c.address_id
     where c.active;
```

From then on, the `customers` table of the billing database holds exactly the rows this query gives, and follows every commit of the accounts database: a renamed customer, a moved address, a customer no longer active (its row leaves the copy).

## What a replication is

A replication has four parts:

| Part | Is |
|---|---|
| A **source** | The database the replication is created in and reads from: a Dovy-DB database, embedded or served |
| A **query** | A `select` over the source's tables: the whole table (`select * from t`), a few columns, computed columns, a filter, joins of several tables, or groups with aggregates |
| A **key** | The columns of the query's result that name each of its rows (`key (id)`); every row of the result has a different key |
| A **target** | A table in another database: a Dovy-DB database, in this program or reached over PostgreSQL's protocol, or a PostgreSQL database. Other kinds of target (a Dovy-Stream topic, a Dovy-Cache, a program's own code) implement one trait |

Whatever the query, the guarantee is the same: after each commit on the target, the target table holds the result the query gave on the source at one of the source's commits, and the commits it shows only move forward.

## Kinds of copy

Every kind is the same mechanism with a different query, so a replication can start as a plain copy and become a transformation with `alter replication ... as select ...`.

**A whole table.** `as select * from products`, with the key the table's primary key. `create replication r to '...' into products` without `as` means exactly this.

**Some columns.** `as select id, name, price from products`: the other columns never leave the source, which is also how a service shares a table without its private columns.

**Computed columns.** Any expression the SQL dialect knows: `price * (1 + vat) as price_with_tax`, `lower(email) as email`, `case when stock > 0 then 'yes' else 'no' end as in_stock`, `first_name || ' ' || last_name as full_name`. Expressions are computed on the source, at the source commit the row belongs to.

**Some rows.** `where country = 'FR' and not deleted`: a row that stops matching leaves the copy, one that starts matching comes in.

**Combinations of tables.** `from orders o join customers c on c.id = o.customer_id left join addresses a on a.id = c.address_id`: a denormalized table, such as a read model for one screen. A change of any of the joined tables reaches every row of the copy it takes part in: renaming a customer updates each of their orders in the copy.

**Groups.** `select customer_id, count(*) as orders, sum(total) as spent from orders group by customer_id`, with the group columns as the key: a summary kept in another database, updated when any order of a group changes.

**Dovy code.** A program that embeds the replication can add a function that maps each row of the result to the row written, or drops it (`transform = { row -> ... }`). It must give the same output for the same row, since it can be called again for a row after a restart.

## How it stays correct

### Changes recomputed, not shipped

A replication does not send the source's changes to the target as they are, since one changed customer can change a hundred rows of a joined copy, and a column that is not copied changes nothing at all. For each source commit (or batch of them), it finds the **keys of the result that the commit can change**, computes the result's rows for those keys at that commit, and writes them to the target:

1. The commit's writes, read from the source's [change feed](replication.md#change-feed), give the rows it inserted, updated or deleted in the tables the query reads.
2. For each such row, the query restricted to that row (its table's primary key equal to the row's) gives the keys it contributed to before the commit and the keys it contributes to after. Their union is the set of keys the commit can change.
3. The query restricted to those keys, at the commit, gives their new rows. A key the query no longer gives is deleted from the target.
4. The rows, the deletions and the source commit token are written to the target in one transaction.

Reading the source as it was before the commit and at the commit is a snapshot read at a past commit token; the source keeps those versions for as long as a replication needs them (see [retention](#retention-on-the-source)). Changes to tables the query does not read are skipped at step 1, and changes to columns it does not use give rows equal to those already written, so the target writes nothing for them.

Because the target receives the result's rows and never increments or deltas, writing them twice gives the same table. That is what makes recovery simple: whatever was or was not done before a crash, redoing a commit is harmless.

### Exactly once, in order

The target stores, in a table of its own (`dovy_replication`), each replication's name and the source commit token it has applied, and that row is written **in the same transaction** as the data. So the target's data and its token always agree: either a batch is there with its token or neither is. After a crash of the source, the target or the program running the replication, the replication reads the target's token and goes on from the next source commit. No commit is lost (the source kept everything after that token) and none is applied twice (the token moved with the data).

Source commits are applied in commit order. Several commits can go into one target transaction (a batch, up to `batch_commits` commits or `batch_rows` rows), and then the target goes from the state of one source commit to that of a later one, never to a state the source did not have. Two replications into the same target database are independent: each has its own token, and a transaction on the target sees each of them at its own point.

### Retention on the source

Each replication holds a **slot** on the source, a durable mark of the oldest commit token it still needs. The source keeps the log segments and row versions after the oldest slot's token: compaction does not drop them and a flush does not delete those segments. The slot moves forward after each batch the target has committed.

A replication that stops (its target is down, it is paused, it failed) holds the slot back, and the source keeps growing. `max_retention` (default `7 days`) and `max_retained_size` (default 10 % of the database's size, at least 1 GiB) bound it: past either, the slot is released, the replication's state becomes `lost`, and it must be rebuilt (`refresh replication r`), which backfills the target again. Both are measured on what the slot really keeps: the size of the log segments after its token, and the age of the oldest of them. The source checks them about once a second, marks the replication `lost` first and then drops the slot, so a crash between the two never leaves a replication that believes it still holds its place. The status view shows how much each slot holds back.

### Backfill

A new replication first copies the result the query gives at one source commit, the **backfill**, then follows the commits after it. The slot is taken first, so nothing committed during the backfill is missed. The rows are written in key order in batches, each with its progress (the backfill token and the last key written) in `dovy_replication`, so a backfill that is stopped goes on from its last batch instead of starting again. While it runs, the target holds part of the result, and the replication's state is `backfilling`; with `backfill = 'atomic'`, the whole result is written in one target transaction instead, so the target goes from empty to complete.

`initial = 'truncate'` (the default for a table the replication creates) empties the target table first; `initial = 'merge'` keeps its rows and deletes the keys the result does not have at the end of the backfill.

### Schema changes

A source commit that changes the catalog entry of a table the query reads (a constraint, its storage, its columns, the table dropped or created again) stops the replication at that commit, which then plans the query again against the source's schema at that commit:

- **The query still runs and gives the same columns** (a column it does not read was added, a constraint changed, the table moved between row and column storage): the replication **resyncs**: it computes the whole result at that commit and writes only the rows that differ from the target's, in one target transaction with the token. It goes on as before.
- **The result gains columns** (a `select *` over a table that gained a column): with `on_schema_change = 'evolve'` (the default), the target table gains the same columns (`alter table ... add column`, where the target supports it), then the replication resyncs. A target that cannot add columns is created again under the same name and filled in one transaction. With `on_schema_change = 'stop'`, the replication stops with state `failed` so that someone decides.
- **The query no longer runs** (a column or table it reads was dropped or renamed): the replication stops with state `failed` and the error; its slot keeps the commits after it. `alter replication r as select ...` with a query that runs again resyncs the target and goes on from there.

Changing a replication's query (`alter replication ... as select ...`) is handled the same way, at the commit that changes it: same columns, a resync; other columns, the target evolves or is created again.

The target table is the replication's: when the replication creates it (`create_target = true`, the default when it does not exist), its columns are those of the query's result and its primary key the replication's key. When it already exists, its columns must have the result's names and compatible types, and the key columns must be its primary key or a unique constraint, which the replication checks at creation and after each schema change.

## When things fail

Nothing is ever skipped silently. Every failure either waits and tries again on its own, or stops the replication at the exact source commit it could not apply, says why, and goes on from that commit once the cause is fixed. The table below is each case, what the replication does, and what an operator does.

| What fails | What happens | What to do |
|---|---|---|
| **The program running the replication crashes** (or the source's server, or the target's) | Nothing is half applied: each batch and its token commit together on the target. At restart the replication reads the target's token and goes on from the next source commit; the source's slot kept them | Nothing |
| **The target is down or unreachable** (a network partition, a restart, a full disk) | State `retrying`, with the error; tried again with exponential backoff, from 100 ms up to `retry_max` (1 minute). The source keeps the commits after the target's token in the slot, and `lag_ms` and `retained_bytes` grow | Nothing, if it comes back. Alert on `lag_ms` or `retained_bytes` |
| **The target stays down past the retention limits** (`max_retention`, 7 days, or `max_retained_size`) | The source releases the slot so that it does not fill its disk; state `lost`. The target keeps its last consistent state, at its token, read-only for the replication | `refresh replication r` once the target is back: a new backfill, then streaming |
| **The source is down** | The target keeps its rows, at its token. The replication waits for the source (it runs where the source is, and a subscriber tries again with backoff) | Nothing |
| **A partition between subscriber and source** | The subscriber shows `retrying` and its lag; when the link comes back it asks for the batches after its token. A batch the source sent but the subscriber did not commit is sent again and written once, since the token moves with the rows | Nothing |
| **A row the target refuses** (a constraint of the target, a value too long, a type it cannot hold) or **a row the query or transform cannot compute** (a division by zero, a failed conversion, a transform that fails) or **a key given twice** | With `on_row_error = 'stop'` (the default): the whole batch is undone and the replication stops at that commit with state `failed`, naming the key, the commit and the error. With `on_row_error = 'quarantine'`: the batch is applied without the rows that failed, and each one is written, in the same target transaction, to the table `dovy_replication_rejects` (replication, key, source token, the row as computed when it could be, the error, when); the other keys go on. A later change of a quarantined key tries it again, and a success removes its reject row | `stop`: fix the cause (the target's constraint, the query with `alter replication ... as`, the source's data), then `alter replication r resume`. `quarantine`: read `dovy_replication_rejects`, fix, then `alter replication r retry rejects` recomputes those keys at the current commit |
| **The source's schema changes under a replication** (a column or table its query reads is dropped or renamed) | The replication stops at that commit with state `failed` and the error; the slot keeps everything after it | `alter replication r as select ...` with a query that runs: the target is resynced at that commit and it goes on |
| **The owner changes a publication** | A new query with the same columns and types: subscribers see nothing. A change of columns or types is refused for that version: the owner must publish a new version, so no subscriber is broken by a change it did not ask for. Dropping a version that has subscribers needs `drop publication p version n force`, after which those subscriptions are `failed` with a message naming the version | Subscribers move to the new version (`alter subscription s publication p version 2`, or the version in `@Replicated`), which resyncs their copy |
| **The owner stops publishing to a database** (removed from `to`, or `revoke`) | Its stream ends before the next batch, within a second when idle, with "may not subscribe"; the subscription is `failed`, its copy stays as it was, and its slot on the source is dropped. A role that is not granted, or not authenticated, is refused the same way when it starts | Granted again: `alter subscription s resume`, which refills the copy |
| **The target is restored from an old backup** | The target's `dovy_replication` row comes back with the token of the backup, older than the token the replication had reached. At start the replication sees that the target is behind its slot's last confirmed token. If the source still holds the commits after the target's token (the slot keeps a margin of `restore_margin`, 1 day by default, after each confirmed token), it simply applies them again from there: writing rows, not deltas, makes that safe. If it no longer does, it **reconciles**: it computes the whole result at the source's current commit, writes every row that differs from the target's and deletes every key the target holds that the result does not, in one transaction, then follows the source as before. A target restored to before the replication existed has no row in `dovy_replication` and is backfilled with `initial = 'merge'` | Nothing: it heals itself. `dovy_replications` shows `reconciling` while it runs |
| **The source is restored from an old backup**, or to a point in time | Every Dovy-DB database has a **history id**, a random number made when it is created and made again by every restore and every point-in-time recovery, like PostgreSQL's timelines. The target stores the source's history id beside the token, and each batch carries it. A batch from another history, or a target token newer than the source's newest commit, means the source went back in time: the copy may hold rows the source has lost and miss rows it has again. The replication **reconciles** at the source's current commit as above (rows the source no longer has are deleted, rows that differ are written again), records the new history id, and follows the restored source from there. A subscriber over the wire sees the same through the history id the source sends when the subscription starts | Nothing. The rows that disappear are the ones the source lost: the copy never holds data its source does not have. With `on_source_restore = 'stop'`, it stops with state `failed` instead, for a team that wants to look first |
| **The subscriber's own schema drifts** (someone alters or drops the target table by hand) | The next batch fails on the target; state `failed` | `refresh` refills it, `alter ... set (create_target = true)` makes it again |
| **A slow target** | Batches grow up to `batch_commits` and `batch_rows`, so a slow target takes fewer, larger transactions and catches up; the source is never slowed, since the replication reads its log and never holds its locks | Alert on `lag_ms` |

The states, and how each is left:

| State | Means | Leaves it |
|---|---|---|
| `backfilling` | Writing the first copy, resumable by batch | By itself |
| `streaming` | Following commits | |
| `retrying` | An error that may pass; tried again with backoff | By itself, when the cause passes |
| `reconciling` | A restore of either side was found; the copy is being made equal to the source's current result | By itself |
| `paused` | `alter replication r pause` | `alter replication r resume` |
| `failed` | An error that trying again cannot fix; stopped at one commit, slot kept | `alter ... resume`, `alter ... as select`, `refresh` |
| `lost` | The source released the slot (retention limits) | `refresh` |

Every change of state, and every row quarantined, is also an event on the source's log stream and in the program's metrics (`dovy_replication_state`, `dovy_replication_lag_ms`, `dovy_replication_rejects`), so an alert can follow it without polling the view.

## Watching lag

Every replication of a source is a row of the view `dovy_replications`:

| Column | Is |
|---|---|
| `name`, `target`, `target_table` | What it is |
| `state` | `backfilling`, `streaming`, `reconciling`, `retrying`, `paused`, `failed` or `lost` |
| `applied_token` | The last source commit token the target holds |
| `source_token` | The source's newest commit token |
| `behind_commits` | Source commits after `applied_token` |
| `lag_ms` | How long ago, in milliseconds, the oldest source commit not yet applied was made (0 when none is waiting) |
| `rows_written`, `batches` | Rows written to the target and target transactions, since the replication was created |
| `retained_bytes` | The log and versions its slot holds back on the source |
| `last_error`, `last_error_at` | The last error, kept after a retry succeeds |
| `rejects` | Rows held in the target's `dovy_replication_rejects` (`on_row_error = 'quarantine'`) |

```sql
select name, state, lag_ms, behind_commits from dovy_replications where lag_ms > 5000;
```

The same figures come from `Replications.status()` in a program, and a replication's `lag_ms` and `behind_commits` are exported as metrics where the server exports metrics ([Operations](operations.md)). The target's own `dovy_replication` table holds each replication's token and the source wall-clock time of that commit, so the target's side can tell how fresh its copy is without asking the source.

## SQL

```sql
create replication [if not exists] name
  to 'url' | local database_name
  into target_table [(key column, ...)]
  [as select ...]
  [with (option = value, ...)]

alter replication name as select ...
alter replication name set (option = value, ...)
alter replication name pause | resume | retry rejects
refresh replication name
drop replication name [keep slot]

select * from dovy_replications

create [or replace] publication name version n (key column, ...) [to role, ...] as select ...
alter publication name version n [to role, ...] as select ...
drop publication name version n
grant subscribe on publication name [version n] to role, ...
revoke subscribe on publication name [version n] from role, ...
select * from dovy_publications

create subscription [if not exists] name from 'url' publication name version n
  into target_table [(key column, ...)] [as select ... from publication ...]
  [with (option = value, ...)]
alter subscription name as select ... | set (...) | pause | resume
refresh subscription name
drop subscription name
select * from dovy_subscriptions
```

`to` names the target: a URL as PostgreSQL's drivers take it (`postgresql://user@host:port/database?sslmode=require`) for a Dovy-DB server or a PostgreSQL server, or `local name` for a Dovy-DB database the same program opened. Passwords are never stored in the catalog: the URL names a user, and the password comes from `password_from` (`env:NAME` or `file:PATH`, read by the program running the replication).

`drop replication` releases the slot and leaves the target table and its rows in place; its row in the target's `dovy_replication` is removed if the target can be reached.

| Option | Default | Means |
|---|---|---|
| `create_target` | `true` | Create the target table when it does not exist |
| `initial` | `truncate` for a created table, else `merge` | What the backfill does with the target's rows |
| `backfill` | `batched` | `batched` (resumable, the target fills in batches) or `atomic` (one transaction) |
| `on_schema_change` | `evolve` | `evolve` or `stop` |
| `batch_commits`, `batch_rows` | `1000`, `10000` | The most source commits and rows in one target transaction |
| `max_delay` | `0 ms` | How long to wait for more commits before writing a batch; a longer delay makes fewer, larger target transactions |
| `max_retention`, `max_retained_size` | `7 days`, 10 % of the database | How far behind the slot may hold the source |
| `retry_max` | `1 min` | The longest wait between two attempts |
| `restore_margin` | `1 day` | How far behind its last confirmed token a slot keeps the source's commits, so a target restored from a backup that recent replays them instead of reconciling |
| `on_source_restore` | `reconcile` | `reconcile` or `stop` when the source's history id changes |
| `on_row_error` | `stop` | `stop` (the batch is undone and the replication stops at its commit) or `quarantine` (rows that fail go to `dovy_replication_rejects`, the others go on) |
| `password_from` | none | Where the target's password comes from |

What the query may hold: one or more tables of the source (row or column storage), each with a primary key; inner and left joins on equalities; any expression; a filter; `group by` with `count`, `sum`, `avg`, `min` and `max`; `distinct`. It may not use `order by`, `limit`, `offset`, locking clauses or table functions (a vector search's result is not a set of rows a change can be traced to). The key must be columns of the result, and the query must give each key once; a query that gives a key twice stops the replication at that commit.

## Between services: publications and subscriptions

A query over the source's tables needs someone who knows them. Between teams that is usually nobody: the billing service does not know the accounts service's schema, and must not depend on it, since the accounts team changes its tables when it likes. So between services, the data crosses through a **contract**: the owner publishes what it offers under a name and a version, and the consumer subscribes to that name, knowing nothing else of the other database.

**The owner publishes.** A publication is a named, versioned, keyed result that the owning service promises to keep giving, whatever it does to its tables:

```sql
-- in the accounts database
create or replace publication customers version 1 (key id) to billing, shipping as
  select c.id, c.name, c.email, a.city, a.country, c.active
  from customers c left join addresses a on a.id = c.address_id;
```

`to` names the databases that may subscribe to this version: each connects as that role and must prove it (the server authenticates it by SCRAM-SHA-256; one that authenticates nobody serves only what is granted to `public`). `create or replace` runs at every start of the owner: it creates the version, takes a new query behind the same columns, and sets exactly the roles of `to`, revoking the others. `grant subscribe on publication customers [version 1] to billing` and `revoke ... from billing` change the roles one at a time.

Its columns, their types and its key are the contract. The query behind it is the owner's business: when the accounts team splits `customers` into two tables, it changes the publication's query (`alter publication customers version 1 as select ...`), and as long as the columns and types stay the same, no subscriber notices; a changed query whose columns differ is refused for that version. A change of the contract is a new version (`create publication customers version 2 ...`), published beside the old one until no subscriber uses it (`dovy_publications` shows each version's subscribers). Only the publications a role was granted are visible to it: a subscriber never reads the owner's tables. A role removed from a version is cut off before its next batch (within a second when nothing changes), and its slot is dropped.

**The consumer discovers and subscribes.** A subscriber needs only the source's address and the publication's name. The source lists what it offers to a role:

```sql
-- over a connection to the accounts database, as billing
select name, version, key, columns from dovy_publications;
--  customers | 1 | {id} | id bigint, name text, email text, city text, country text, active boolean
```

and the consumer subscribes from its own database, taking the publication as it is or keeping only what it needs, with columns computed from it:

```sql
-- in the billing database
create subscription billing_customers
  from 'postgresql://billing@accounts-db:5432/accounts'
  publication customers version 1
  into customers (key id)
  as select id, name, lower(email) as email, city
     from customers where active
  with (password_from = 'env:ACCOUNTS_SYNC_PASSWORD');
```

The `select` names only the publication and its columns. The consumer's database asks the source to run it: the source composes the subscription's query with the publications' queries into one query over its own tables, and runs it as a replication like those above, with its slot, its recomputation by key and its guarantees. The rows travel to the subscriber over the wire protocol in batches, each with its source commit token, and the subscriber writes each batch and the token in one transaction of its own database, so the token that says how far it got is kept by the side that owns the copy. After a crash of either side, the subscriber asks for the batches after its token. `dovy_subscriptions` on the consumer's side shows each subscription's state and lag, as `dovy_replications` does on the source's.

**Joining publications.** A subscription may list several publications of the same source and join them in its `select`:

```sql
create subscription billing_contracts
  from 'postgresql://billing@accounts-db:5432/accounts'
  publication customers version 1, contracts version 2
  into customer_contracts (key contract_id)
  as select k.id as contract_id, c.name, k.plan, k.renews_on
     from customers c join contracts k on k.customer_id = c.id
     where c.active;
```

Each publication is followed on its own into a hidden table of the subscriber's database (`dovy_sub_<subscription>_<publication>`), with its own slot, token and guarantees, and the join is kept by a replication inside the subscriber, from those tables to the target. A change on either side reaches the target by key, as for a join in `create replication`; the `select` may read only the publications it lists, and needs a key. The hidden tables cost the space of the publications' rows; they are dropped with the subscription.

**Changing a subscription.** `create or replace subscription` with the same definition does nothing; with another `select` or options it replaces the subscription: a change of the `select` alone refills the target from the publication, a change of publication or target rebuilds it. `alter subscription s as select ...` does the same for the `select` only. That is how a consumer's program keeps its subscription equal to its code (below).

`create replication` stays for what one team owns on both sides (a read model in another database of the same service, a copy into PostgreSQL for a reporting tool): it reads the source's tables directly. Publications and subscriptions are for everything that crosses between services.

## On the wire

Subscriptions travel over **PostgreSQL's logical replication protocol**, on the PostgreSQL wire protocol Dovy-DB already serves: a connection opened with `replication=database`, `START_REPLICATION SLOT name LOGICAL token (proto_version '4', publication_names 'customers_v1')`, and the `pgoutput` messages in CopyData (`Begin`, `Relation`, `Insert`, `Update`, `Delete`, `Commit`), with the subscriber's standby status updates telling the source which token it has flushed. One protocol, already spoken by many tools, so:

- **A PostgreSQL database subscribes to a Dovy-DB publication with its own `CREATE SUBSCRIPTION ... PUBLICATION customers_v1`**, and keeps its copy with PostgreSQL's own apply workers and replication origins (which store the token in the same transaction as the rows, as Dovy-DB's subscriber does). This works with PostgreSQL 16 today (below).
- **Debezium's PostgreSQL connector** captures a Dovy-DB publication as it captures a PostgreSQL table, and so carries it to Kafka, search indexes and data warehouses without code of ours (below).
- **A Dovy-DB subscriber** uses the same protocol, with one option more, `dovy_query`, which carries its own `select` over the publication so the source sends only the rows and columns it keeps.

Each publication version is seen as a relation of schema `public` named like the PostgreSQL publication, `customers_v1`, so it never takes the name of one of the owner's tables; its key is the replica identity.

**PostgreSQL as a subscriber.** The PostgreSQL side creates the table `customers_v1` with the publication's columns, and subscribes:

```sql
-- in a PostgreSQL 16 database
create table customers_v1 (id bigint primary key, name text, email text, city text, active boolean);
create subscription customers_from_accounts
  connection 'host=accounts-db port=5432 user=billing password=... dbname=accounts'
  publication customers_v1;
```

PostgreSQL creates the slot on the Dovy-DB server, copies the publication's rows (its table synchronisation worker, with `COPY ... TO STDOUT` read at the slot's snapshot), then applies each batch with its own apply worker; `alter subscription ... disable` and `enable` stop and resume it from its replication origin, with no change lost. To answer PostgreSQL's questions, the Dovy-DB server answers the catalog queries a subscriber sends on its replication connection (`pg_publication`, `pg_get_publication_tables`, `pg_class`, `pg_attribute`, the row filter and column list) from the publications the role may read. `dovydb_stress pgsub --pg-port 5432` runs thousands of random inserts, updates and deletes on a publication with a filter and a computed column while a real PostgreSQL subscribes, and checks that PostgreSQL's copy ends equal to the publication.

**Debezium.** Debezium's PostgreSQL connector (3.7, `plugin.name = pgoutput`) connects to the Dovy-DB server as the subscribing role, with the publication it may read and a slot of its own:

```properties
connector.class=io.debezium.connector.postgresql.PostgresConnector
database.hostname=accounts-db
database.port=5432
database.user=billing
database.password=...
database.dbname=accounts
topic.prefix=accounts
plugin.name=pgoutput
publication.name=customers_v1
publication.autocreate.mode=disabled
slot.name=billing_customers
table.include.list=public.customers_v1
```

It creates the slot, which exports a snapshot (`CREATE_REPLICATION_SLOT` returns its name, `dovy-<token>`); reads the publication's rows at that snapshot (`SET TRANSACTION SNAPSHOT`, then its `select` of `public.customers_v1`) as its initial snapshot; then streams each change as a create, update or delete event, a tombstone after each delete, and stores its offset, which it confirms to the server so the slot moves on. Stopped and started again, it goes on from its offset. The server answers what the connector asks of PostgreSQL's catalog besides (the roles, `wal_level`, the types, `pg_replication_slots`, the current position, pgjdbc's table, column and key metadata) from the publications the role may read; no table of the owner is ever shown. One behaviour comes from Debezium itself, not from Dovy-DB, and is the same against PostgreSQL: a connector stopped before it stored the end of its snapshot takes a whole new snapshot, and a consumer that keeps a copy should start it over from the new snapshot's first event (`"snapshot": "first"`), since a snapshot does not name the keys that went away. `dovydb_stress debezium` runs Debezium against a publication with a filter and a computed column during thousands of random changes, kills it and starts it again between rounds, and checks that the copy rebuilt from its events ends equal to the publication.

How Dovy-DB's model maps onto it: a publication version is a PostgreSQL publication named `<name>_v<version>`, its key the replica identity; a commit token is the LSN (the token itself, as a 64-bit position, so it only grows); a batch is one `Begin` ... `Commit`, holding the rows the recomputation found, sent as `Insert` for a new key, `Update` for a changed row and `Delete` for a key that left; a slot is a PostgreSQL logical replication slot (`pg_create_logical_replication_slot`, `pg_replication_slots` list them). A Dovy-DB source sends results, so a subscriber never sees a source table's own rows, only the publication's.

For one source and many consumers, or consumers that want to read again from the start, a replication's target can also be **a Dovy-Stream topic**, or a topic of any Kafka cluster (Kafka's protocol): `to 'dovy-stream://broker:9092' into topic customers_v1 as select ...` (or `kafka://`). Each key of the result is one record of the topic, keyed by the key's columns as JSON (the value alone for a one-column key, an array for several), its value the row as a JSON object; a key that leaves the result is a tombstone. The topic is created compacted (`with (partitions = n)` for more than one partition), so it always holds the whole current result, and any Kafka consumer can rebuild a copy from it. What the replication holds (its token, phase, columns and quarantined rows) is kept in the compacted topic `dovy_replication_state`, and each batch is **one Kafka transaction** holding both its records and its state: a `read_committed` consumer sees a batch whole or not at all, and a replication restarted after a crash goes on from the state of the last committed transaction, so no change is lost and none appears twice. The producer's `transactional.id` is `dovy-replication-<name>`, so a second program running the same replication fences the first. The topic target is in a package of its own, `dovydb_replicate_stream`, so that only programs that use it link librdkafka:

```dovy
import dovydb_replicate.{Replications}
import dovydb_replicate_stream.{streamTargets}

let running = Replications.start(db, kinds = streamTargets())?
```

## Declared in Dovy: `@Replicated` and `@Published`

Both sides can declare their part in their own code instead of in SQL, on the types they read and write, and the compiler checks one against the other.

The **owner** declares each publication version on the type that describes it: its fields are the publication's columns, `@Id` its key, and its rows those of `query`, or of the type's `@Table` when there is no query (then checked against the owner's migrations, when it has some):

```dovy
@Published("customers", version = 1, to = ["billing", "shipping"])
@Table("accounts")
value CustomerV1(@Id id: Int, name: String, email: String, city: String?, active: Bool)
```

`to` names the databases that may copy it; each is listed in the owner's configuration, `[subscribers.billing]` with the password it authenticates with, and the build fails on a name that is not ([Sharing a table between services](sharing-tables-between-services.md) walks through the three steps).

The owner ships these types as a package of its own, its **contracts** (`accounts-contracts`), versioned like any package. A consumer depends on a version of it, as a typed API client depends on an API's description: the compiler needs the publication's contract, never the source's schema.

When the owner ships no such package, the consumer pulls one from a running source: `dovy db contracts pull accounts --url postgresql://billing@accounts-db:5432/accounts --password-env ACCOUNTS_SYNC_PASSWORD` asks the source which publications the role may subscribe to (`dovy_publications`, over the PostgreSQL protocol) and writes `contracts/accounts`, a package `accounts_contracts` with one `@Published` type per publication version (`CustomersV1`, `CustomersV2`...), its columns and key as the source states them. Pull again to update it; `dovy db contracts check accounts` fails when the source no longer offers a version the package holds, which suits a CI step.

The **consumer** declares its copy on the row type it reads: its fields are the columns kept, `@Id` is the key, and a field computed from the publication's columns says how with `@Computed`:

```dovy
import accounts_contracts.{CustomerV1}

@Table("customers")
@Replicated(from = "accounts", publication = "customers", version = 1, filter = "active", maxLag = 5s)
value BillingCustomer(
    @Id id: Int,
    name: String,
    @Computed("lower(email)") email: String,
    city: String?,
)

@Repository
trait BillingCustomers : sql.Repository<BillingCustomer, Int> {
    fun findById(id: Int): Result<BillingCustomer?>
    fun findByCity(city: String): Result<List<BillingCustomer>>
}
```

What the compiler checks, so a mistake is an error in the editor and not a failed subscription in production:

- **The publication exists**: some `@Published` type of the program or its packages declares it, at that version. Otherwise: "`BillingCustomer` copies the publication `customers` version 2 of `accounts`, which no `@Published("customers", version = 2)` type of this program declares: depend on the package of `accounts`'s contracts".
- **Every column read is offered.** Each field is a column of the publication (`placedAt` and `placed_at` are the same column), and every column named in `@Computed` or in `filter` is one, with the nearest name suggested when it is not.
- **The types agree.** A field has the type of its column, and a column that may be null needs a nullable field.
- **The key is the publication's.** The `@Id` fields are the publication's key, so each row of the copy is one row of the publication.
- **Read-only rows.** The rows of a `@Replicated` type are written by its subscription only: its repositories extend `sql.Repository<T, K>`, which reads, and not `Crud`, and an `@Query` that inserts, updates or deletes is a compile error. Reading and derived queries work as for any table.

Each type gets functions that write its SQL: `customerV1Publication()` gives the owner's `create or replace publication customers version 1 (key id) to billing, shipping as select id, name, email, city, active from accounts` (and `customerV1Subscribers()` the list of `to`), and `billingCustomerSubscription(url, options)` the consumer's `create or replace subscription customers_from_accounts from '<url>' publication customers version 1 into customers (key id) as select id, name, lower(email) as email, city from customers where active with (<options>)`. The program runs it at startup, with the URL of `from` in its configuration ([24.3](../../spec/24-conveniences.md), `db.accounts.url`):

```dovy
session.execute(billingCustomerSubscription(config.db.accounts.url, "password_from = 'env:ACCOUNTS_SYNC_PASSWORD'"))?
```

Since it is `create or replace`, a program whose type changed (a field more, another `@Computed`, another `filter`) replaces its subscription at its next start, and the target is refilled from the publication; an unchanged type changes nothing. `billingCustomerReplication()` describes the copy (`ReplicatedTable`: the subscription's name, the table and `maxLag`), and `replicationHealth(db, billingCustomerReplication())` is an error while the subscription is not streaming or while its lag passes `maxLag`, for the service's `/ready` endpoint or its own alerts:

```dovy
match replicationHealth(db, billingCustomerReplication()) {
    Ok(_) -> {}
    Err(e) -> printError("customers copy: ${e.message}")
}
```

## Two examples, end to end

### A simple table: products for the shop

The catalogue service owns `products`. The shop service shows them and must never write them.

In the **catalogue** service, the owner publishes the columns it offers, under a version:

```sql
-- catalogue database (owner)
create table products (
  id bigint primary key, sku text not null, name text not null,
  price_cents bigint not null, stock int not null, supplier_cost_cents bigint
);

create or replace publication products version 1 (key id) to shop as
  select id, sku, name, price_cents, stock from products;   -- the supplier's cost stays private
```

or, in the catalogue's Dovy code:

```dovy
@Published("products", version = 1, to = ["shop"])
@Table("products")
value ProductV1(@Id id: Int, sku: String, name: String, priceCents: Int, stock: Int)
```

In the **shop** service, the consumer depends on the catalogue's contracts package (where `ProductV1` is), then subscribes, keeping every column:

```sql
-- shop database (consumer)
create subscription products_from_catalogue
  from 'postgresql://shop@catalogue-db:5432/catalogue'
  publication products version 1
  into products
  with (password_from = 'env:CATALOGUE_SYNC_PASSWORD');
```

or declares it on the type it reads, which the compiler checks against `ProductV1`:

```dovy
@Table("products")
@Replicated(from = "catalogue", publication = "products", version = 1, maxLag = 2s)
value Product(@Id id: Int, sku: String, name: String, priceCents: Int, stock: Int)

@Repository
trait Products : sql.Repository<Product, Int> {
    fun findBySku(sku: String): Result<Product?>
}
```

What happens: the subscription backfills `products` in the shop database, then each commit of the catalogue that changes a product reaches it, in order, once. `update products set stock = 0 where id = 7` on the catalogue becomes one `Update` of row 7 in the shop; a change of `supplier_cost_cents` sends nothing, since no published column changed. A repository of `Product` that extends `sql.Crud` does not compile: those rows belong to the subscription.

### A combination of tables: the shipping view of orders

The orders service owns `orders`, `order_lines`, `customers` and `addresses`. The shipping service needs one row per order to ship: who, where, how many items, how heavy, and nothing else.

In the **orders** service, the owner publishes what shipping may see, one row per order, already joined:

```sql
-- orders database (owner)
create or replace publication shippable_orders version 1 (key order_id) to shipping as
  select o.id as order_id, o.status, o.placed_at,
         c.id as customer_id, c.first_name, c.last_name, c.phone,
         a.street, a.postcode, a.city, a.country,
         count(l.id) as items, sum(l.quantity * l.weight_grams) as weight_grams
  from orders o
  join customers c on c.id = o.customer_id
  left join addresses a on a.id = o.shipping_address_id
  join order_lines l on l.order_id = o.id
  group by o.id, o.status, o.placed_at, c.id, c.first_name, c.last_name, c.phone,
           a.street, a.postcode, a.city, a.country;
```

In the **shipping** service, the consumer keeps only what it ships, computes its own columns, and names them its way:

```sql
-- shipping database (consumer)
create subscription to_ship
  from 'postgresql://shipping@orders-db:5432/orders'
  publication shippable_orders version 1
  into parcels (key order_id)
  as select order_id,
            first_name || ' ' || last_name as recipient,
            phone,
            street || ', ' || postcode || ' ' || city as address,
            upper(country) as country,
            items,
            weight_grams / 1000.0 as weight_kg,
            case when weight_grams > 30000 then 'freight' else 'parcel' end as service
     from shippable_orders
     where status = 'paid' and country is not null
  with (password_from = 'env:ORDERS_SYNC_PASSWORD', on_row_error = 'quarantine');
```

or, in the shipping service's Dovy code:

```dovy
@Table("parcels")
@Replicated(
    from = "orders", publication = "shippable_orders", version = 1,
    filter = "status = 'paid' and country is not null", maxLag = 5s,
)
value Parcel(
    @Id orderId: Int,
    @Computed("first_name || ' ' || last_name") recipient: String,
    phone: String?,
    @Computed("street || ', ' || postcode || ' ' || city") address: String,
    @Computed("upper(country)") country: String,
    items: Int,
    @Computed("weight_grams / 1000.0") weightKg: f64,
    @Computed("case when weight_grams > 30000 then 'freight' else 'parcel' end") service: String,
)
```

What happens, change by change:

| On the orders side | In `parcels`, on the shipping side |
|---|---|
| An order is paid (`status` becomes `paid`) | Its row appears |
| A line is added to a paid order | `items` and `weight_kg` change, and `service` with them past 30 kg |
| A customer changes their phone | The row of each of their paid orders changes, in the same batch |
| An address is corrected | Each paid order shipped there changes |
| An order is shipped (`status` becomes `shipped`) or cancelled | Its row leaves `parcels` |
| A customer's e-mail changes | Nothing: the e-mail is not published |
| The orders team moves `phone` to a `contacts` table and changes the publication's query, with the same columns | Nothing: the contract did not change |
| An order with a 300-character street meets a `varchar(200)` column in `parcels` | With `quarantine`, that order goes to `dovy_replication_rejects` with the error, and every other order goes on |

The compiler checks, in the shipping service, that `shippable_orders` version 1 has `first_name`, `weight_grams` and every other column named, that `weight_grams / 1000.0` fits an `f64` and `items` an `Int`, that `phone` may be null (so the field is `String?`), and that `order_id` is the publication's key.

## In a program

A program that embeds Dovy-DB runs the replications of its databases with `Replications`, which reads their definitions from the catalog, runs each on a fiber of its own and keeps going until it is closed:

```dovy
import dovydb.*
import dovydb_sql.*
import dovydb_replicate.*

fun main(): Result<Unit> {
    let accounts = Database.open("data/accounts")?
    let session = Session(accounts)
    session.execute("""
        create replication if not exists customers_for_billing
          to 'postgresql://sync@billing-db:5432/billing'
          into customers (key id)
          as select id, name, lower(email) as email from customers where active
          with (password_from = 'env:BILLING_DB_PASSWORD')
        """)?
    let running = Replications.start(accounts)?
    // ... serve the program ...
    for s in running.status() {
        print("${s.name}: ${s.state}, ${s.lagMs} ms behind")
    }
    running.close()
    return Ok(())
}
```

`Replication(name, source, query, key, target)` with a `ReplicationTarget` runs one replication without SQL, and takes the `transform` function. The targets that come with the package are `DatabaseTarget(db)` (a Dovy-DB database in the same program) and `SqlTarget(url)` (a Dovy-DB or PostgreSQL server, through the `postgres` driver); any other implements `ReplicationTarget`: read the token it holds for a replication, and write a batch of rows, deletions and the new token at once.

## What it is not

- **Not two-way.** A target table is written by its replication only; a write to it from its own service is overwritten when the source changes that key. A service that must change shared data asks the owner's service to change it.
- **Not distributed transactions.** The target follows the source a short time behind, consistently; a transaction on the target never waits for the source, and the source never waits for the target.
- **Not a message queue.** It keeps a table equal to a query. To react to each event, follow the source's [change feed](reactive.md) or publish to Dovy-Stream.

## Later

- Replications over a cluster source: one token for the whole cluster comes with cluster-wide change feeds, as for live queries.
- Targets other than tables and topics: a Dovy-Cache (keys kept equal to the result), a search index.
- Sources other than Dovy-DB: PostgreSQL's logical replication and MySQL's binary log read through the drivers.
