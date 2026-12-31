# SQL reference

Dovy-DB speaks a subset of PostgreSQL's SQL, through `Session(db).execute(sql, params)` when embedded and through the PostgreSQL wire protocol when run as a server. Unquoted names are case-insensitive; `"Quoted"` names keep their case. Parameters are written `$1`, `$2`, ...

## Statements

```sql
create table t (c type [column constraint ...], ... [, table constraint ...])
  [with (storage = rows | columns [, expire_after = 'time' | expire_at = c] [, fillfactor = n, ...])]
alter table t set storage = rows | columns
alter table t set history = on | off
alter table t set (expire_after = 'time' | expire_at = c) | reset (expire_after)
set dovy.changed_by = 'name' | reset dovy.changed_by
alter table t add [column] [if not exists] c type [column constraint ...]
  | add table-constraint | drop constraint c
  | alter [column] c set not null | drop not null | set default e | drop default, ...
create [unique] index [if not exists] i on t (c, ...)
create index [if not exists] i on t using gin | search | gist (c | (e), ...)
  [with (option = value, ...)]
create extension [if not exists] name
create table if not exists t (...)
drop table | view | sequence | index [if exists] name
drop table [if exists] t, u, ... [cascade | restrict]
truncate [table] t, u, ...
vacuum ... | analyze ... | checkpoint
drop index i
create sequence s [start [with] n] [increment [by] n]
drop sequence s
create [materialized] view v as select ...
drop [materialized] view v
refresh materialized view v
create replication [if not exists] r to 'url' | local db into t [(key c, ...)]
  [as select ...] [with (option = value, ...)]
alter replication r as select ... | set (option = value, ...) | pause | resume
refresh replication r
drop replication r [keep slot]

insert into t [(c, ...)] values (e, ...), ...
  [on conflict [(c, ...)] do nothing | do update set c = e, ... [where e]]
  [returning * | e [as name], ...]
update t set c = e, ... [where e] [returning ...]
delete from t [where e] [returning ...]

select [distinct] items
  from t [for system_time all | for system_time as of e] [a]
    [[left] join u [b] on e] ... [cross join u [b]] ...
  [where e] [group by e, ...] [having e]
  [order by e [asc | desc], ...] [limit n] [offset n]
  [for update | for no key update | for share | for key share [nowait | skip locked]]

begin [isolation level serializable | repeatable read | read committed]
commit
rollback
savepoint s
rollback to [savepoint] s
release [savepoint] s
lock table t in <mode> mode [nowait]
set constraints all | c, ... deferred | immediate
set [session | local] name = | to value
set transaction isolation level <level>
set session characteristics as transaction isolation level <level>
create | alter role | user | group r [with] [no]superuser | [no]login | [no]replication | password 'p' | null | in role r, ...
drop role | user | group [if exists] r, ...
grant right, ... on [table | sequence | queue | counter] o, ... | all tables | sequences in schema public
  | all queues | counters | schema public to r | public, ...        -- revoke ... from
grant r, ... to r, ...                                               -- revoke ... from
alter table | view | sequence o owner to r
set [local] role r | none
reset name | all
show name | all | transaction isolation level

copy t [(c, ...)] from stdin [with (format text | csv, delimiter 'c', null 's', header)]
```

`from` and `join` also take a table function: `from vector_search('v', '[1, 0]', 5) v`. The functions are listed in [Data models](data-models.md#mixing-models-in-sql); those of job queues, `queue_add`, `queue_claim` and the others, in [Background jobs](../../packages/flow/docs/jobs.md#from-sql). `counter_add`, `counter_get` and `counters` are in [Counters](queues-expiry-counters.md#counters). `alter table t set node_group = 'g'` keeps a table on a group of a cluster's nodes ([On nodes of their own](queues-expiry-counters.md#on-nodes-of-their-own)).

Outside `begin ... commit`, each statement (over the wire, each `Sync`) runs in its own transaction.

A filter that sets every column of a primary key or unique constraint equal to a value reads that one row through the key, whatever else the filter holds; a filter `column = value` on a column with an index reads through the index. The rest reads these parts of a table, and else all of it:

- **A span of a whole number primary key or unique column** (`id between a and b`, `id > a`, `id in (...)`) reads the rows of the span through the key when it holds at most about 4,000 rows (10,000 for a `count(*)`), else all rows at once, which is then quicker.
- **`order by id limit n`** on such a key, also `desc` and with a filter, reads from that end until it has its rows. A page is best asked for with `where id > last order by id limit n`, not with `offset`, which reads the rows it skips.
- **A span of an indexed column** (integer or text) reads through the index when it holds at most about 4,000 rows, else all rows at once, which is then quicker.
- **A join** reads its first table by the conditions on that table, and the rows of the next through its key or index when few values are asked for.

What a condition can compute without a row (`2 * 3`, `lower('A')`, `now()`) is computed once, before the first row.

`expire_after` and `expire_at` make the rows of a table expire: see [Queues, expiry and counters](queues-expiry-counters.md#rows-that-expire).

A role may do what it was granted, and `42501` answers the rest: the rights, and the views `dovy_roles` and `dovy_grants`, are in [Users and their rights](user-rights.md).

A role may do what it was granted, and `42501` answers the rest: the rights, and the views `dovy_roles` and `dovy_grants`, are in [Users and their rights](user-rights.md).

`create replication` keeps a table of another database equal to a query over this one; its options, the `dovy_replications` view and its guarantees are in [Replicating between databases](cross-database-replication.md).

`truncate` removes every row of its tables in the statement's transaction (it is a `delete` without a filter, so it rolls back with the transaction). `vacuum` merges the segments of full-text indexes; `analyze` and `checkpoint` are accepted and do nothing: compaction and statistics run by themselves. Storage parameters PostgreSQL tunes its heap with (`fillfactor`, `autovacuum_enabled`, ...) are accepted and ignored.

`set default_transaction_isolation` (or `set session characteristics`) sets the level of the session's later transactions; `set transaction isolation level` changes the open block's level until its first query (25001 after). `set lock_timeout = '5s'` (or a number of milliseconds; 0, the default, is no limit) ends a statement that waits longer for a lock, with 55P03. `set idle_in_transaction_session_timeout = '30s'` (0, the default, is no limit) closes a connection that leaves its transaction open that long without a statement, and rolls it back: a client whose machine is cut off then gives its locks back. `set synchronous_commit = off` makes the session's commits answer before they are on disk: a crash may lose those of the last 200 ms, never part of one (on a cluster it changes nothing). Other parameters (`application_name`, `extra_float_digits`, `search_path`, ...) are kept for `show` and change nothing else. `show` also answers `server_version`, `server_encoding`, `client_encoding`, `standard_conforming_strings`, `datestyle`, `timezone` and `integer_datetimes`, as PostgreSQL 16 does; an unknown name is 42704.

`deallocate name` and `deallocate all` drop statements that the connection prepared (26000 for a name it does not have), and `discard all`, which poolers send, makes the connection as new: its prepared statements, parameters, role, channels and last sequence values are forgotten. It is refused in a transaction (25001).

`copy ... from stdin` takes the rows the client sends after it (the wire protocol's CopyData), in PostgreSQL's text format (tab-separated, `\N` for null, backslash escapes) or CSV (`"` quoting, an empty unquoted field is null), and inserts them in the statement's transaction: a bad row or a duplicate key loads none of them. `copy ... to` and binary copies are not supported yet. `pgbench -i` loads its tables this way.

## Constraints, sequences and views

Column constraints: `not null`, `null`, `default e`, `primary key`, `unique`, `check (e)`, `references t [(c)] [on delete action] [on update action]`, `generated always as identity`, `generated by default as identity`, `generated always as (e) stored` (computed from the row's other columns at each write), each optionally named with `constraint name`. Table constraints: `primary key (c, ...)`, `unique (c, ...)`, `check (e)`, `foreign key (c, ...) references t [(c, ...)] [actions]`. The actions are `no action` and `restrict` (refuse while rows point at the row), `cascade`, `set null` and `set default`. A foreign key may be `deferrable [initially deferred | initially immediate]`: deferred, it is checked when the transaction commits (a failure rolls it back with 23503), so rows can point at each other in a cycle or a parent can be replaced within a transaction; `set constraints` switches it for the open transaction, and `immediate` checks what was deferred so far.

`alter table` adds and drops constraints in one transaction: every row is checked against what is added (23502, 23505, 23514, 23503), the keys of unique constraints are rebuilt, and a key another table's foreign key points at cannot be dropped (2BP01). Unique and primary keys on encrypted data hold tokens of the values (as blind indexes do), so they need `encrypted deterministic` columns or an encrypted table; a randomized column refuses them (0A000).

`alter table t add column` adds a column after the others, with any type and any constraint `create table` takes. The rows already there read the column's default, evaluated once by the statement, or null; they are not rewritten, so the statement does not write to them however many there are. A default that differs from row to row (`nextval`, `clock_timestamp()`, a `serial` or identity column), a stored generated column, and a default of an encrypted column or of an extension's type do write each row, in the statement's transaction. With a constraint on the new column every row is checked: `not null` without a default fails with 23502 when the table has rows. A name the table has already is 42701, unless `if not exists` says to skip it. The older rows keep the default they were given when `set default` changes it later. The versions of a row kept by history read the same default. A view on `select *` shows the new column; a materialized view keeps the columns it was created with.

`alter table t drop [column] [if exists] c` removes a column, with what the table itself holds on it: its default, every constraint that names it, its indexes, and the sequence of a `serial` column. It is refused with 2BP01 while something else reads the column: a view, a generated column, another table's foreign key. `alter table t alter [column] c [set data] type u [using e]` gives a column another type and makes its indexes and unique keys again. Without `using`, any type becomes `text`, an integer becomes a float, and a float becomes an integer rounded half to even; any other change needs `using` with an expression over the row as it was (`using c::integer`), else 42804. A value that cannot be converted, a key that is no longer unique or a check that no longer holds fails the statement and leaves the table as it was. The column cannot be one a view, a generated column or a foreign key reads (0A000).

Unlike `add column`, both write every row again, in the statement's transaction and under the table's exclusive lock, so they take time and room in proportion to the table; transactions that began before go on reading the old rows. In one `alter table`, columns are dropped and retyped before the other actions run. A table that keeps its history refuses both (0A000) until `set history = off`, as does one that a replication or publication reads until that is dropped, and the column `expire_at` names. At least one column stays.

`serial`, `bigserial` and `smallserial` are integer columns whose default is `nextval` of a sequence `<table>_<column>_seq` that the table owns and drops. An identity column `generated always` refuses a value given by `insert` or `update` (428C9).

`nextval('s')`, `currval('s')` (the last value this session took, 55000 before any) and `setval('s', n)` work in `values`, defaults, `set` and a `select` without `from`. As in PostgreSQL, a value is given for good: a rolled-back `nextval` leaves a gap, and two transactions taking values do not wait for each other. A server takes values in blocks, 32 or more at a time: one that is killed leaves a gap of at most what it had taken, one that is closed leaves none. In a [cluster](clusters.md) each node has its own block, so every value is given once, but rows inserted on two nodes are not numbered in the order they came. `setval` counts for the others from its commit on.

A view runs its query each time it is read and can be joined, filtered and read by other views. A materialized view keeps the rows its query gave when it was created or last refreshed; `refresh materialized view` replaces them in one transaction. A table or view that a view reads, or a table another table's foreign key points at, cannot be dropped (2BP01).

`insert`, `update` and `delete` on a view that shows the rows of one table, or of one such view, become the same statement on the table: its defaults, constraints, indexes and history apply as they are, and a column the view leaves out gets its default. `update` and `delete` reach only the rows the view shows, and `where`, `set` and `returning` name the view's columns only. A column computed by the view can be read and not written (0A000). A view with a join, `distinct`, `group by`, `having`, an aggregate, `limit` or `offset` cannot be written (55000), nor can a materialized view (42809). `on conflict do nothing` works on every view that can be written, `do update` on one without a `where` (0A000).

A row written through a view may be one it does not show. `create view ... with check option` refuses that with 44000: the row must pass the view's `where` and those of the views below it (`cascaded`, the default), or with `local` the view's own and those of the views below that have the option themselves.

`create unique index i on t (c, ...)` is a unique constraint named `i` (multi-column; a plain index takes one column), and `drop index i` drops it. `if not exists` and `if exists` skip the statement when the object is already there, or missing.

`on conflict` acts on a unique or primary key: with columns, only that key's conflict is handled; `excluded.c` names the proposed row in `do update`. Columns that are not a unique or primary key's are refused with 42P10, and `do update` without columns with 42601, as in PostgreSQL. `returning` gives the rows written, after defaults, constraints and updates.

Not yet: deferrable unique constraints, `drop column ... cascade`, changing a column's type to one of an extension's, triggers, stored functions and procedures.

## Live queries

`session.live("select ... from t where ...")` keeps a `select` of one table up to date: its first event is the result at a snapshot, then each commit gives the rows that came into it, changed in it or left it. The filter must be a conjunction of `column = value`, `<=`, `>=`, `between` and `in`; joins, grouping, ordering, limits and locking clauses are refused with 0A000. See [Reactive API](reactive.md).

## Types

| SQL | Dovy-DB |
|---|---|
| `smallint`, `int`, `integer`, `bigint` | 64-bit integer, whichever name is used: a `smallint` column holds larger numbers than in PostgreSQL, and clients see a `bigint` |
| `serial`, `bigserial` | 64-bit integer with a sequence default |
| `float`, `real`, `double precision` | 64-bit float |
| `text`, `varchar` | text (UTF-8) |
| `boolean` | boolean |
| `char(n)` | text |
| `tsvector`, `tsquery` | text in PostgreSQL's form, with the extension `TextSearch()` ([Full-text search](full-text-search.md)) |
| `geometry`, `geography`, with a type and an SRID | text: hexadecimal EWKB, with the extension `Gis()` ([Geospatial data](geospatial.md)) |
| `timestamp`, `timestamptz`, `date`, `time`, `interval` | text: the ISO form, which sorts in time order |

A whole number written to a time column is kept as its digits, as in any text column. That is what Dovy's object mapping reads back as an `Instant` (its nanoseconds since 1970), but SQL that compares the column with `now()` needs the ISO form: write that, or declare the column `bigint` and compare numbers.

## Expressions

- Literals, parameters, columns (`c` or `t.c`).
- `+ - * / %`, `||` (concatenation).
- `= <> != < <= > >=`, `and`, `or`, `not`.
- `is [not] null`, `[not] in (...)`, `between`, `like`.
- Functions: `count`, `sum`, `avg`, `min`, `max`, `lower`, `upper`, `length`, `coalesce`, `abs`, `nextval`, `currval`, `setval`.
- The clock, in UTC: `now()`, `current_timestamp`, `localtimestamp`, `current_date`, `current_time` (`2026-12-15 21:04:05.123+00`).
- What tools ask a server: `version()`, `current_database()`, `current_schema`, `current_user`, and `inet_server_addr()`, the address the connection reached the server at (null in a program that embeds the database), with `host(address)`, its text without a netmask. `select coalesce(host(inet_server_addr()), 'local')` is how `migrate` tells a server of its own machine (`127.0.0.1`, `::1`) from another.
- A table is named `notes` or `public.notes`: one schema holds every table, and any other schema is refused (`3F000`).

## The schema, for tools

`information_schema.columns` and `information_schema.tables` answer what a migration tool or an object mapping asks before it changes a schema, in `from` and in a `join`:

| View | Columns |
|---|---|
| `information_schema.tables` | `table_schema` (`public`), `table_name`, `table_type` (`BASE TABLE`) |
| `information_schema.columns` | `table_schema`, `table_name`, `column_name`, `ordinal_position` (from 1), `data_type` (the type the column is kept as: `bigint`, `double precision`, `text` or `boolean`) |

```sql
select table_name, column_name from information_schema.columns
where table_schema = current_schema() order by table_name, ordinal_position
```

They list tables, not views or collections, and a role sees the tables it may read. The other views and columns of PostgreSQL's `information_schema` are not there, nor is `pg_catalog`.
- On collections: `doc->'member'` (JSON), `doc->>'member'` (text), `->>n` (array element), and casts `::int`, `::float`, `::text`, `::boolean`.

- An extension's functions and operators: `@@`, `<->`, `&&`, `to_tsvector`, `ts_rank`, `ST_DWithin`, ... The `dovy-db` server has `TextSearch()`, `Hybrid()` and `Gis()`; an embedded session has those it is given (`Session(db, extensions = [...])`). A session without the extension of an index refuses to write its table (`42704`), so the index is never left behind. `create extension` accepts the names of what is linked (`postgis`, `unaccent`) and fails with `0A000` for others.

## Collections

A document collection reads as a relation `(id text, doc text)`. `insert into people (doc) values ('{"_id": "ada", "name": "Ada"}')` adds a document; `where`, `order by`, joins and aggregates work on it like on a table.

## Errors

An expression may nest 200 levels deep and chain 1,000 operators, a tsquery 2,000 words, and a view may read through 64 views: more is refused with `54001`. Chains of `and` and `or`, and lists of values, have no such limit, nor have the views and conditions that an earlier version stored.

Errors carry PostgreSQL's SQLSTATE codes: `42601` syntax error, `42P01` undefined object, `42P07` duplicate object, `42703` undefined column, `42883` undefined function, `22023` invalid parameter value, `42501` permission denied, `28P01` wrong password, `28000` may not connect, `0A000` feature not supported, `23502` not null, `23503` foreign key, `23505` unique, `23514` check, `42830` invalid foreign key, `2BP01` dependent objects, `428C9` generated always, `42710` duplicate constraint, and the transaction codes listed in [Transactions](transactions.md#errors).

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
