# Make your product join a transaction

With the [Dovy join protocol](join-protocol.md), a transaction of Dovy-DB can include work in another product. This guide shows how to use it, then how to write a participant.

## Use a participant

Register it once, with its address and the secret you share with it:

```sql
create participant warehouse with (url = 'https://warehouse:7443', secret = 'a long secret');
```

Only a superuser registers one. Another user needs the right to use it: `grant usage on participant warehouse to app`.

Then give it work in a transaction. The work is JSON, in the shape the participant understands:

```sql
begin;
update orders set state = 'paid' where id = 42;
select * from join_transaction('warehouse', '{"sku": 7, "count": 1}');
commit;
```

The order is paid and the warehouse has done its work, or neither. If the warehouse refuses, `commit` fails with the error `57P03` and says why.

| To | Write |
|---|---|
| See what is not confirmed yet | `select * from join_waiting()` |
| Know how a transaction ended | `select * from join_outcome('dovy-...')` |
| Close one by hand, once you put its product right | `select * from join_close('dovy-...', 'warehouse')` |
| See the participants | `select * from join_participants()` |
| Commit without waiting for one | `create participant mail with (..., delivery = 'later')` |

With `later`, the commit does not wait. Dovy-DB keeps the work and delivers it until the participant takes it. Choose it only for work that cannot be refused.

### When a product fails after it said ready

Its rules are checked before it says ready, so the end has nothing left to break. If it stops, or its disk is full, its part is only late: Dovy-DB asks again until it is done.

If it answers that its part ended another way, a promise was broken: a fault in it, or someone undid the part by hand. Dovy-DB's rows stay committed. The server's log says so once (`WARNING: transaction ...`), and `join_waiting()` shows it with the reason. Put the other product right, then close the transaction with `join_close`.

## PostgreSQL

The program `dovy-join-postgres` stands beside a PostgreSQL server and speaks the protocol for it.

```sh
dovy-join-postgres --database postgres://dovy@localhost/shop --secret-file secret.txt --work
```

PostgreSQL needs `max_prepared_transactions` above 0, 64 for example, and a restart after the change.

There are two ways to use it.

**Send the statements** (`--work`), with `?` for each parameter:

```sql
select * from join_transaction('pg', '{"sql": "update stock set count = count - 1 where sku = ?", "params": [7]}');
```

They run as the user of `--database`, so give that user only the rights they need.

**Or work on your own connection**, and prepare it under the id that Dovy-DB gives. In Python:

```python
name = dovy.execute("select * from join_transaction('pg')").fetchone()[0]
pg.execute("begin")
pg.execute("update stock set count = count - 1 where sku = 7")
pg.execute(f"prepare transaction '{name}'")
dovy.commit()
```

PostgreSQL lets only the user who prepared a transaction, or a superuser, finish it. So the adapter must connect as one of them. A transaction that used temporary tables, `LISTEN` or `NOTIFY` cannot be prepared.

## MySQL

`dovy-join-mysql` does the same for MySQL 8.0.29 or later:

```sh
dovy-join-mysql --database mysql://dovy@localhost/shop --secret-file secret.txt --work
```

Its user needs the right `XA_RECOVER_ADMIN`. A program that works on its own connection prepares with MySQL's own words:

```sql
xa start 'dovy-...';
update stock set count = count - 1 where sku = 7;
xa end 'dovy-...';
xa prepare 'dovy-...';
```

## Dovy-Stream

A topic of Dovy-DB is already part of its transactions: use [topics](topics.md). For a topic of Dovy-Stream that other programs write too, there is `dovy-join-stream`:

```sh
dovy-join-stream --nodes stream1:9092,stream2:9092 --secret-file secret.txt
```

```sql
select * from join_transaction('stream', '{"topic": "orders", "key": "42", "value": "paid"}');
```

With sign-in on the nodes, name a user with `--user NAME:FILE`. It needs the rights `ClusterAction` on the cluster and `Write` on the topics.

The work can also name a `partition` and `headers`. Without a partition, a key goes where Kafka's Java client puts it.

Between `ready` and the decision, consumers of that partition wait behind the message. If Dovy-DB is down at that moment, they wait until it is back. Deleting a topic also deletes what is prepared in it.

One limit: in rare cases a consumer sees a message twice. It takes a request that reaches a node late, after the message was already decided, and a restart of that node in between. A message is never lost by this.

## Write a participant

You need four calls, and one table that survives a crash. [The example](../join-kit/examples/warehouse.py) is a whole participant in Python, with no other library, in about 150 lines.

1. **`prepare`:** check that the work can be done, and store it under the transaction id. Reserve what it needs, so that the commit cannot fail later. Answer `ready` only once it is on disk.
2. **`finish`:** do the stored work and mark it done, in one local transaction. For an abort, drop it and free what was reserved.
3. **`list`:** give the ids that are stored and not finished.
4. **`hello`:** give your name and the version, 1.

Four mistakes to avoid:

- **Doing the work in `prepare`.** Readers would see it before the decision.
- **Forgetting finished ids at once.** The same `finish` may come again. Keep them for a week.
- **Deciding after a timeout.** A part that has waited for long is still not yours to drop. Ask `outcome`, or wait.
- **Taking too few connections.** Each Dovy-DB server keeps up to 48 open, so a cluster of three needs 144. With fewer, calls wait for each other.

When you cannot say now, because your own storage does not answer, answer with status 503: Dovy-DB asks again.

In Dovy, the package `join` does the calls and the signatures; you write three functions:

```dovy
shared class Warehouse(...) : Joins {
    pub fun prepare(transaction: String, work: List<JsonValue>): Result<Unit, Refused> { ... }
    pub fun finish(transaction: String, commit: Bool): Result<Unit, Refused> { ... }
    pub fun waiting(): List<Waiting> { ... }
}

http.Server(port = 7443, tls = tls).serve(join.participant(warehouse, "warehouse", secret))
```

## Test it

`dovy-join-check` asks a participant everything the protocol wants, in any language. Use a test instance: some of the work is done.

```sh
dovy-join-check http://127.0.0.1:7443 --secret-file secret.txt \
    --work '{"sku": {n}, "count": 1}' --restart ./kill-and-start.sh
```

`{n}` becomes another number for each part. `--restart` is your command that kills the participant and starts it again: the kit then checks that a prepared part is still there. It prints one line for each rule:

```
ok   a prepared part is listed
ok   prepare may come twice
FAIL commit may come twice: it answered different to commit: I don't know dovy-testkit-...
```

## Answer the participants

A participant that wants to ask for an outcome itself does it at the address given to the server:

```sh
dovy-db --data shop --participants 0.0.0.0:7444 --tls-cert cert.pem --tls-key key.pem
```

This is optional. Dovy-DB asks every participant for its list, every second while something is left and every 5 seconds otherwise, and settles it.
