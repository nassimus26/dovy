# Replicating between databases

> Status: specified on 2026-12-16, being built: first `create replication` (the engine every other form runs on), then publications and subscriptions, then `@Replicated` and `@Published`. This page describes the design; [Status](status.md) says which parts run.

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

A replication that stops (its target is down, it is paused, it failed) holds the slot back, and the source keeps growing. `max_retention` (default `7 days`) and `max_retained_size` (default 10 % of the database's size, at least 1 GiB) bound it: past either, the slot is released, the replication's state becomes `lost`, and it must be rebuilt (`refresh replication r`), which backfills the target again. The status view shows how much each slot holds back.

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

### Failures

A target that cannot be reached, refuses a login or fails a transaction is tried again with exponential backoff (from 100 ms up to `retry_max`, default 1 minute), and the state shows `retrying` with the last error. Nothing is skipped: the replication stays at the commit it could not apply. An error that retrying cannot fix (a key given twice by the query, a type the target refuses, a constraint of the target violated) stops it with state `failed`, the source commit token and the error; `alter replication r resume` tries again once the cause is fixed.

## Watching lag

Every replication of a source is a row of the view `dovy_replications`:

| Column | Is |
|---|---|
| `name`, `target`, `target_table` | What it is |
| `state` | `backfilling`, `streaming`, `retrying`, `paused`, `failed` or `lost` |
| `applied_token` | The last source commit token the target holds |
| `source_token` | The source's newest commit token |
| `behind_commits` | Source commits after `applied_token` |
| `lag_ms` | How long ago, in milliseconds, the oldest source commit not yet applied was made (0 when none is waiting) |
| `rows_written`, `batches` | Rows written to the target and target transactions, since the replication was created |
| `retained_bytes` | The log and versions its slot holds back on the source |
| `last_error`, `last_error_at` | The last error, kept after a retry succeeds |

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
alter replication name pause | resume
refresh replication name
drop replication name [keep slot]

select * from dovy_replications

create publication name version n (key column, ...) as select ...
alter publication name version n as select ...
drop publication name version n
grant subscribe on publication name to role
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
| `password_from` | none | Where the target's password comes from |

What the query may hold: one or more tables of the source (row or column storage), each with a primary key; inner and left joins on equalities; any expression; a filter; `group by` with `count`, `sum`, `avg`, `min` and `max`; `distinct`. It may not use `order by`, `limit`, `offset`, locking clauses or table functions (a vector search's result is not a set of rows a change can be traced to). The key must be columns of the result, and the query must give each key once; a query that gives a key twice stops the replication at that commit.

## Between services: publications and subscriptions

A query over the source's tables needs someone who knows them. Between teams that is usually nobody: the billing service does not know the accounts service's schema, and must not depend on it, since the accounts team changes its tables when it likes. So between services, the data crosses through a **contract**: the owner publishes what it offers under a name and a version, and the consumer subscribes to that name, knowing nothing else of the other database.

**The owner publishes.** A publication is a named, versioned, keyed result that the owning service promises to keep giving, whatever it does to its tables:

```sql
-- in the accounts database
create publication customers version 1 (key id) as
  select c.id, c.name, c.email, a.city, a.country, c.active
  from customers c left join addresses a on a.id = c.address_id;

grant subscribe on publication customers to billing_sync;
```

Its columns, their types and its key are the contract. The query behind it is the owner's business: when the accounts team splits `customers` into two tables, it changes the publication's query (`alter publication customers version 1 as select ...`), and as long as the columns and types stay the same, no subscriber notices; a changed query whose columns differ is refused for that version. A change of the contract is a new version (`create publication customers version 2 ...`), published beside the old one until no subscriber uses it (`dovy_publications` shows each version's subscribers). Only the publications a role was granted are visible to it: a subscriber never reads the owner's tables.

**The consumer discovers and subscribes.** A subscriber needs only the source's address and the publication's name. The source lists what it offers to a role:

```sql
-- over a connection to the accounts database, as billing_sync
select name, version, key, columns from dovy_publications;
--  customers | 1 | {id} | id bigint, name text, email text, city text, country text, active boolean
```

and the consumer subscribes from its own database, taking the publication as it is or keeping only what it needs, with columns computed from it:

```sql
-- in the billing database
create subscription billing_customers
  from 'postgresql://billing_sync@accounts-db:5432/accounts'
  publication customers version 1
  into customers (key id)
  as select id, name, lower(email) as email, city
     from customers where active
  with (password_from = 'env:ACCOUNTS_SYNC_PASSWORD');
```

The `select` names only the publication and its columns; several publications of the same source can be joined in it (`from customers c join contracts k on k.customer_id = c.id`). The consumer's database asks the source to run it: the source composes the subscription's query with the publications' queries into one query over its own tables, and runs it as a replication like those above, with its slot, its recomputation by key and its guarantees. The rows travel to the subscriber over the wire protocol in batches, each with its source commit token, and the subscriber writes each batch and the token in one transaction of its own database, so the token that says how far it got is kept by the side that owns the copy. After a crash of either side, the subscriber asks for the batches after its token. `dovy_subscriptions` on the consumer's side shows each subscription's state and lag, as `dovy_replications` does on the source's.

`create replication` stays for what one team owns on both sides (a read model in another database of the same service, a copy into PostgreSQL for a reporting tool): it reads the source's tables directly. Publications and subscriptions are for everything that crosses between services.

## Declared in Dovy: `@Replicated`

The consuming service can declare its subscription in its own code instead of in SQL: the row type it reads is the definition. Its fields are the columns kept, `@Id` is the key, and a field computed from the publication's columns says how with `@Computed`:

```dovy
@Table("customers")
@Replicated(from = "accounts", publication = "customers", version = 1, where = "active", maxLag = 5s)
value BillingCustomer(
    @Id id: Int,
    name: String,
    @Computed("lower(email)") email: String,
    city: String?,
)

@Repository
trait BillingCustomers : sql.Crud<BillingCustomer, Int> {
    fun findByCity(city: String): Result<List<BillingCustomer>>
}
```

`from` names a database of the program's configuration ([24.3](../../spec/24-conveniences.md), `db.accounts.url`). The compiler needs the publication's contract, not the source's schema, and gets it the way a typed API client gets an API's description: `dovy db contracts pull accounts` asks the source for the publications the program's role may subscribe to and writes them to `contracts/accounts.toml` in the project (names, versions, keys, columns and types), which is committed like a lock file. An owning service can also ship its contracts as a package of its own, so consumers depend on a version of it. `dovy db contracts check` tells whether the running source still offers every version the program uses.

What the compiler checks, so a mistake is an error in the editor and not a failed subscription in production:

- **The publication exists** in the contract, at that version, and every column named in `@Computed`, `where`, `query` or a field is one of its columns.
- **The fields against the result.** Each field must be a column of the result with a type that holds it (a nullable field for a nullable column), and `@Id` must be the publication's key or columns that keep it unique.
- **Read-only rows.** The rows of a `@Replicated` type are written by its subscription only, so `insert`, `update`, `save` and `delete` of its repository, and SQL in `@Query` that writes its table, are compile errors. Reading, derived queries and relations work as for any table.

At startup, the program creates its subscription, or changes it when the type changed (`create subscription if not exists`, then `alter subscription ... as select ...`, which resyncs the copy). Its health check (24.7) reports it down while its lag passes `maxLag`, and `replicationOf<BillingCustomer>()` gives its status. The owner's side declares a publication the same way, on the type that describes it: `@Published("customers", version = 1)` on a value whose fields are the publication's columns, with its query, checked against the owner's own schema.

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
- Targets other than tables: a Dovy-Stream topic (one record per changed key), a Dovy-Cache (keys kept equal to the result), a search index.
- Sources other than Dovy-DB: PostgreSQL's logical replication and MySQL's binary log read through the drivers.
