# Users and their rights

Who may connect to a Dovy-DB server, and what each user may read or change. The statements are PostgreSQL's.

A user who can only read one table:

```sql
create role reporting login password 'a long password';
grant select on orders to reporting;
```

`reporting` can now connect with any PostgreSQL driver and read `orders`. Anything else it tries is refused with the error `42501` (permission denied). A new role has no right at all until one is granted.

To let it read every table and view that exists now, or every one there will ever be:

```sql
grant select on all tables in schema public to reporting;
grant pg_read_all_data to reporting;
```

## Existing databases

Nothing changes when you upgrade. The users a server is started with (`--user`, or `PgServer.start(users = ...)`) are superusers and keep every right, and so does a Dovy program that opens the database itself.

To restrict a user the server is started with, say so once, in SQL, then grant what it needs:

```sql
alter role app nosuperuser;
grant select, insert, update, delete on all tables in schema public to app;
```

Tables made before the upgrade have no owner: superusers manage them, or give them one with `alter table orders owner to app`.

## Roles

A role is a user or a group. One that may connect has `login`.

| Statement | What it does |
|---|---|
| `create role ana login password '...'` | A user. `create user` is the same with `login` implied |
| `create role staff` | A group: a role that nobody connects as |
| `grant staff to ana` | `ana` has the rights of `staff` too. `revoke staff from ana` ends it |
| `alter role ana password '...'` | A new password. A user may change its own |
| `alter role ana nologin` | It cannot connect any more |
| `drop role ana` | Refused with `2BP01` while it owns something or has rights |
| `select * from dovy_roles` | The roles, and the users the server was started with |

Options: `superuser`, `login`, `replication`, `password`, `in role`, and each `no...` form. Only a superuser makes, changes and drops roles.

- **`superuser`**: every right. Members of a group do not inherit it.
- **`replication`**: may use the replication commands of the wire protocol. A subscriber to a [publication](cross-database-replication.md) that is a role of the database needs it, with `grant subscribe on publication`.
- **`public`** in a grant means every role.
- **`pg_read_all_data`** and **`pg_write_all_data`** are groups that every database has: their members read, or insert, update and delete, everything.

Passwords are kept as SCRAM-SHA-256 keys, never as text. A password can also be given in the form PostgreSQL stores it (`SCRAM-SHA-256$4096:...`).

## Rights

`grant ... to` gives a right, `revoke ... from` takes it away.

| On | Rights |
|---|---|
| `table`, for a table, a view, a collection of documents, or an index of vectors, places, graphs or time series | `select`, `insert`, `update`, `delete`, `truncate`, `references` |
| `sequence s` | `usage` (`nextval`), `select` (`currval`), `update` (`setval`) |
| `queue mail`, `all queues` | `insert` to add jobs, `update` to claim and finish them, `select` for its figures |
| `counter hits`, `all counters` | `update` to add, `select` to read |
| a [topic](topics.md) | `insert` to send, `select` to read, `update` as well to receive for a group with `topic_poll` or move its place |
| `participant warehouse` | `usage`: give it work in a [transaction](join-guide.md) |
| `schema public` | `create`: make tables, views, sequences and topics |

`all` stands for every right of the object. `all tables in schema public` and `all sequences in schema public` stand for those that exist when the statement runs.

- An `update` or `delete` that reads a column (`where id = 1`) needs `select` too, as does `returning`.
- Who may insert into a table needs no right on the sequence of its `serial` column.
- `select ... for update` needs `update`.
- Reading a table's [history](history.md), a [live query](reactive.md) and `SUBSCRIBE` need `select`.
- Rights hold from the commit of the `grant` or `revoke`, also for sessions already connected and statements already prepared. A live query whose right is taken away ends before its next row.

`select * from dovy_grants` lists every owner and every right.

## Owners

Who creates a table, a view, a sequence or a topic owns it. Its owner has every right on it, grants them to others, changes it and drops it.

```sql
grant create on schema public to ana;       -- she can now make her own tables
alter table orders owner to staff;          -- every member of staff manages it
```

A view reads its tables with its owner's rights. That is how to show some columns, or some rows, of a table a user may not read:

```sql
create view open_orders as select id, day, total from orders where state = 'open';
grant select on open_orders to reporting;
```

The owner's rights count each time the view is read, and each time a materialized view is refreshed, whoever asks: a view stops working when its owner may no longer read the table.

`current_user` is the role that runs the statement, also inside a view, a default and a check.

## Who may connect

- A server with users asks every client for a password: the users it was started with, and the roles with `login` and a password.
- A server without users lets anyone in with every right, which suits tests on your own machine. It stops doing so once the database has a superuser with a password: `create role admin superuser login password '...'`.
- `set role reporting` acts as another role you are a member of, unless it is a superuser, or as any role for a superuser. It is a quick way to try the rights of a role. `reset role` ends it.

## What only a superuser may do

Roles, rights on queues and counters, [participants](join-guide.md) and rights on them, [replications](cross-database-replication.md), publications and subscriptions, and where a cluster keeps a table (`set replicas`, `set node_group`). A statement this version does not know how to check is a superuser's too.

## Limits

- No rights on single columns: grant `select` on a view of them.
- No `with grant option`, `createrole`, `createdb` or `valid until`; one schema, `public`.
- Every role can see the names in `dovy_roles`, `dovy_grants` and `dovy_publications`, and an error can tell that a table exists. `LISTEN` and `NOTIFY` are open to all.
- A `repeatable read` or `serializable` transaction keeps the rights it started with until it ends.
- On a cluster, a change of a role itself (its groups, `superuser`) reaches the other nodes within a second; a right on a table, at once. The port the nodes talk to each other on (`--cluster`) asks for no password: keep it on a private network.
- Rights protect a database behind its server. Who can read its files, or a backup, can read its data: see [encryption at rest](security.md). Backups hold the roles and their password keys.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
