# Getting started

This page takes Dovy-DB from nothing to a running database: embedded in a Dovy program, then served over PostgreSQL's protocol, then reached from `psql` or any PostgreSQL driver.

## Embedding the database

Add the packages to `dovy.toml`. These paths are for a program inside this repository; a project outside it names the repository instead (see [Building by module](../../../docs/03-building-by-module.md)).

```toml
[dependencies]
dovydb = { path = "products/db/core" }
dovydb_sql = { path = "products/db/sql" }
```

Open a directory, then run SQL in a session:

```kotlin dovy
import dovydb.*
import dovydb_sql.*

fun main(): Result<Unit> {
    let db = Database.open("data")?
    let s = Session(db)
    s.execute("create table people (id int, name text, city text)")?
    s.execute("create index people_city on people (city)")?
    s.execute("insert into people values (\$1, \$2, \$3)", [Datum.I(1), Datum.S("Ada"), Datum.S("London")])?
    let rs = s.execute("select name from people where city = 'London'")?
    for row in rs.rows {
        print(row)
    }
    db.close()
    return Ok(Unit)
}
```

One open at a time: while a program has the directory open, a second open fails with `55006`, in that program or in another. Share the `Database` between fibers, and let other programs connect to the [server](#running-the-server).

A statement outside a transaction block commits by itself. `begin`, `commit`, `rollback`, `savepoint` and `rollback to` work as in PostgreSQL ([Transactions](transactions.md)).

Without SQL, the engine is a transactional, ordered key-value store:

```kotlin dovy
let t = db.begin()
t.put("user/42".bytes(), "Ada".bytes())?
let name = t.get("user/42".bytes())?
for (key, value) in t.scan("user/".bytes(), "user0".bytes())? { ... }
t.commit()?
```

`db.transact { t -> ... }` runs a body in a transaction and runs it again, up to 50 times, when the commit is refused by a conflict or a deadlock.

## Running the server

```kotlin dovy
import dovydb.*
import dovydb_server.*
import net.tls.{TlsServerConfig}

let db = Database.open("data")?
let server = PgServer.start(db, host = "0.0.0.0", port = 5432,
    users = [PgUser("app", password)],
    tls = TlsServerConfig(certificateChain, key), requireTls = true)?
```

With no users, any user name is let in without a password. That suits tests on the loopback interface. With users, each must authenticate with SCRAM-SHA-256. The server keeps only each password's salted keys, and an unknown user goes through the same exchange as a known one, so nobody can learn which user names exist. With `requireTls`, a connection that does not ask for TLS is refused.

These users have every right. For one that may only read some tables, or change some, create it in SQL: [Users and their rights](user-rights.md).

## The `dovy-db` command

`products/db/node` is that server as a command, and from 0.3.0 an image (on ghcr.io, quay.io and docker.io, for amd64 and arm64):

```sh
docker run -d -p 5432:5432 -e DOVY_DB_PASSWORD=secret -v dovydb:/data ghcr.io/nassimus26/dovy-db
dovy build --release products/db/node -o dovy-db && ./dovy-db --data data      # the same, from the repository
```

It listens on `--listen HOST:PORT` (127.0.0.1:5432 by default; the image listens on 0.0.0.0) and keeps the database in `--data DIR`. Users come from `--user NAME:PASSWORD_FILE` or from `DOVY_DB_USER` (default `dovy`) with `DOVY_DB_PASSWORD` or `DOVY_DB_PASSWORD_FILE`; without one it serves only the loopback interface, unless given `--trust`. `--tls-cert`, `--tls-key` and `--require-tls` turn on TLS. Each node of a cluster gets `--node-id N --cluster HOST:PORT --seeds HOST:PORT,... --nodes K` (`--join` for a node added to a running cluster, `--replicas R`, `--lost-after SECS`): ranges are split as they grow and move by themselves as nodes join and are lost ([Clusters](clusters.md)). SIGTERM stops it in order.

## Connecting

Any PostgreSQL client connects, for example:

```sh
psql "host=localhost port=5432 user=app sslmode=require"
```

The Dovy standard library's driver connects the same way: `postgres.connect(postgres.Config(host = ..., port = ..., user = ..., password = ...))`.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
