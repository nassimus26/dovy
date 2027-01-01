# History

Dovy-DB can keep every version of a table's rows: what each row held, from which commit to which, and when. It is the SQL:2011 system-versioned table, kept by the storage engine itself rather than by triggers copying rows into a second table, so no write can skip it and it costs no extra write per row.

## Turning it on

```sql
alter table accounts set history = on
alter table accounts set history = off
```

From the commit that turns it on, the engine keeps every version of the table's rows: flushes and merges, which otherwise drop the versions no open transaction can read any more, keep them. Each commit that writes such a row also records its wall-clock time. A row written before history was turned on keeps its last version, shown as valid from time 0. Turning it off lets the next merges drop the old versions. Dropping the table drops its history.

History is kept for row tables. A column table (`with (storage = columns)`) refuses it, and `alter table ... set storage = columns` is refused while history is on.

## Reading it

```sql
-- Every version of every row: the table's columns, then valid_from and
-- valid_to (wall-clock nanoseconds since 1970; valid_to is null for the
-- current version), commit_token, the commit that wrote it, and
-- changed_by, who the writing session said it was.
select id, balance, valid_from, valid_to
  from accounts for system_time all
  where id = 7
  order by commit_token

-- The rows as they were at a time (nanoseconds since 1970).
select * from accounts for system_time as of $1 a where a.balance > 100
```

`for system_time` comes after the table name and before its alias; the result is filtered, joined, grouped and ordered like any other. The same readings are the table functions `dovy_history('accounts')` and `dovy_as_of('accounts', time)`. Reading the history of a table that does not keep it fails with SQLSTATE 55000.

A deleted row's last version has the deletion's time as its `valid_to`. Versions are exact to the commit: every commit that changed the row is a version, and a time between two commits reads the earlier one.

## Who wrote a version

A session names its writer with `set dovy.changed_by = 'ada'` (and stops with `reset dovy.changed_by`): each commit that writes a row with history then keeps the name beside its time, and `changed_by` gives it; a version written by a session that named no one has a null `changed_by`. A connection pool shares sessions, so set it inside the transaction that writes, as the ORM does.

## Embedded

In a program that embeds the engine, `db.keepVersions(prefix)` keeps every version of the keys under a prefix, `txn.versions(low, high)` lists them (`KeyVersion`: key, commit token, wall time, value or null for a deletion, and the writer, `by`); a transaction names its writer by writing the key `CHANGED_BY_KEY`, which is kept in the commit's record rather than stored, and `commitAt(wall)` gives the newest commit at or before a wall-clock time among those that wrote kept keys. History is marked by the key `Y/<prefix>` and commit times are kept under `W/<token>`, both ordinary keys, so they are in backups and replicas.

## From the ORM

`@History` on a row type (chapter 24.6 of the specification) uses this when the database is Dovy-DB: the first write or read of the table turns history on, and `history(id)` and `asOf(time)` read it with `for system_time`, with no `<table>_history` table to create. The auditor (`db.asAuditor`) is set as `dovy.changed_by` in the transaction of each write, so `changedBy` reads as on any other database.

## Cost

A table with history grows with every update and delete, and its versions are never compacted away. Reads of the current rows step over the older versions of each row they read; a table updated very often keeps its hot rows' versions together, so a read reads them in the same blocks.
