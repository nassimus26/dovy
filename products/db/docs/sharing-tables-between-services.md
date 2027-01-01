# Sharing a table between services

> Status: runs (2026-12-17), in both compilers. `@Published(to = [...])`, `[subscribers.<name>]` in the owner's configuration, grants per version enforced on an authenticated connection, revocation that cuts a live copy off, `dovy doc --data`, and the runnable example in [products/db/examples/microservices](../examples/microservices). The machinery underneath is [Replicating between databases](cross-database-replication.md).

One service owns a table. Other services need a copy of it in their own database, kept up to date. Dovy-DB does the copying; this page is about **who decides what**.

The rule is simple: **the owner decides who may copy, each consumer decides where its copy goes.**

```text
   accounts service (owner)                         billing service (consumer)
  ┌────────────────────────────────┐               ┌──────────────────────────────────┐
  │ config/app.toml                │               │ config/app.toml                  │
  │   [subscribers.billing]   ① ───┼── password ──▶│   [sources.accounts]             │
  │   [subscribers.shipping]       │               │     url = ".../accounts"         │
  │                                │               │                                  │
  │ @Published("customers",        │   customers   │ @Table("customers")          ③   │
  │   version = 1,                 │   version 1   │ @Replicated(from = "accounts",   │
  │   to = ["billing",        ② ───┼──────────────▶│   publication = "customers")     │
  │         "shipping"])           │   rows, in    │ value BillingCustomer(...)       │
  │ value CustomerV1(...)          │   order, once │                                  │
  └────────────────────────────────┘               └──────────────────────────────────┘
                 │                                  ┌──────────────────────────────────┐
                 └─────────────────────────────────▶│ shipping: @Table("recipients")   │
                                                    └──────────────────────────────────┘
```

## Who does what, in three steps

**① The owner's configuration lists the databases it shares with.** Each one gets a name and a password. The name is how the owner's code refers to it, and the role that database connects as.

```toml
# accounts: config/app.toml
[subscribers.billing]
password = "${env:BILLING_SYNC_PASSWORD}"

[subscribers.shipping]
password = "${file:/run/secrets/shipping-sync}"
```

**② The owner's annotation says which of them may copy each publication.** `to` names them. A database left out cannot subscribe; one removed later is cut off at its next batch.

```dovy
// accounts (or its contracts package)
@Published("customers", version = 1, to = ["billing", "shipping"])
@Table("customers")
value CustomerV1(@Id id: Int, name: String, email: String, city: String?, active: Bool)
```

**③ The consumer's annotation names the source and where it keeps the copy.** `from` is the owner, `@Table` is the consumer's own table name, chosen freely. The fields are the columns it keeps, and `filter` the rows.

```dovy
// billing
@Table("customers")
@Replicated(from = "accounts", publication = "customers", version = 1, filter = "active", maxLag = 5s)
value BillingCustomer(@Id id: Int, name: String, @Computed("lower(email)") email: String)

// shipping: the same publication, its own name and columns
@Table("recipients")
@Replicated(from = "accounts", publication = "customers", version = 1, filter = "city is not null")
value Recipient(@Id id: Int, name: String, city: String?)
```

That is all. The owner never learns where billing stores its copy, and billing never sees the owner's tables: only the publication's columns.

## Side by side

| | Owner (accounts) | Consumer (billing) |
|---|---|---|
| Declares | What it offers: `@Published(name, version, to)` | What it keeps: `@Replicated(from, publication, version)` on a `@Table` type |
| Decides | Who may copy (`to`), the columns, the key, the query behind them | Where the copy goes (`@Table`), which columns and rows (`filter`, `@Computed`), how stale it may be (`maxLag`) |
| Configures | `[subscribers.<name>]` with each password | `[sources.<owner>]` with the owner's address, connecting as its own name |
| Runs at start | `customerV1Publication()` | `billingCustomerSubscription(url, options)` and `Replications.start(db)` |
| Serves or reads | `PgServer.start(db, users = subscriberUsers(cfg.subscribers), replication = { Publisher() })` | Its copy, through a read-only repository |
| The compiler checks | Every name in `to` is listed in `[subscribers]`, is a plain name, given once, never `public` | Every field, `@Computed` and `filter` column is a column of the publication, types agree, the key is the publication's, nothing writes the copy |

## The owner's code

```dovy
import config
import dovydb.*
import dovydb_sql.*
import dovydb_server.{PgServer}
import dovydb_replicate.{Publisher, Subscriber, subscriberUsers}

@Derive(Config)
value AccountsConfig(pub port: Int = 5432, pub subscribers: Map<String, Subscriber> = [:])

fun serve(db: Database, cfg: AccountsConfig): Result<PgServer> {
    // ② at every start: create or replace publication customers version 1
    //   (key id) to billing, shipping as select ...
    Session(db).execute(customerV1Publication())?
    // ① each listed database is a user the server authenticates
    return PgServer.start(db, port = cfg.port, users = subscriberUsers(cfg.subscribers), replication = { Publisher() })
}
```

`customerV1Publication()` is `create or replace publication`: run at every start, it creates the version the first time, does nothing when nothing changed, takes a new query behind the same columns, and sets exactly the databases of `to`. A changed contract (other columns, another key) is refused: publish `version = 2` beside it.

## The consumer's code

```toml
# billing: config/app.toml
[sources.accounts]
url = "postgresql://billing@accounts-db:5432/accounts"
password-from = "env:ACCOUNTS_SYNC_PASSWORD"
```

```dovy
value Source(pub url: String, pub passwordFrom: String)

@Derive(Config)
value BillingConfig(pub sources: Map<String, Source> = [:])

fun follow(db: Database, cfg: BillingConfig): Result<Replications> {
    let accounts = cfg.sources["accounts"] ?? return Err(Error("no [sources.accounts]"))
    // ③ at every start: the subscription equals the type
    Session(db).execute(billingCustomerSubscription(accounts.url, "password_from = '${accounts.passwordFrom}'"))?
    return Replications.start(db)
}
```

The user in the URL is the name the owner gave this database (`billing`), and the password is the one the owner configured for it. `replicationHealth(db, billingCustomerReplication())` is an error while the copy is not streaming or is more than `maxLag` behind, for a `/ready` endpoint.

## What is enforced, and where

- **On the wire, not only in code.** A publication version holds the roles it is published to. The owner's server serves it only to a client that proved, by SCRAM-SHA-256, that it is one of them. A server started without users authenticates nobody, so it serves only publications granted to `public` in SQL, and says why it refuses the others: "publication customers version 1 is granted to "billing", but this server does not authenticate its clients".
- **Others are refused, and told why.** `audit`, which the owner did not name, gets "role "audit" may not subscribe to publication customers version 1, which is published to billing, shipping"; its subscription stops in state `failed` with that error. The catalog queries a PostgreSQL subscriber or Debezium send see only the publications their role may read.
- **Revocation is immediate.** Removing a database from `to` (or `revoke subscribe on publication customers version 1 from shipping` in SQL) ends its stream before the next batch, and within a second when nothing changes; its slot on the owner is dropped, so the owner stops keeping changes for it. Its copy stays as it was, read-only, in state `failed` with "may not subscribe". Granted again, `alter subscription ... resume` refills it.
- **Per version.** `to` belongs to one version: version 2 can go to fewer or more databases than version 1.
- **Names are not secrets, passwords are.** `to` and `[subscribers]` hold names, which ship in the contracts package. Passwords come from `${env:...}` or `${file:...}` and are never in the catalog; the server keeps only their SCRAM keys.

## Watching it

- **On the owner:** `select name, version, grants from dovy_publications` lists each version and the databases it goes to; `pg_replication_slots` the copies being kept; each refusal and each cut-off is logged with the role, the publication and the reason.
- **On the consumer:** `dovy_replications` gives each subscription's state, lag and last error; metrics `dovy_replication_state` and `dovy_replication_lag_ms`.
- **The whole system, drawn:** `dovy doc --data --with ../billing --with ../shipping -o datamap.html` writes one HTML page, with zoom and pan, of every service's database: its tables, what it publishes and to whom, what it copies and from where, and the arrows between them. A copy whose owner does not publish to it, or of a publication that does not exist, is drawn dashed in red. Click a table, a publication or a copy to see its columns, filter, computed columns and readers.

## When something fails

| What happens | What you see | What to do |
|---|---|---|
| `to` names a database the owner's configuration does not list | A build error at the `to`, with the nearest listed name | Add `[subscribers.<name>]` or fix the name |
| A consumer connects with a wrong password | Its subscription retries, with "password authentication failed" as its last error | Fix the password; it goes on by itself |
| A consumer the owner did not name subscribes | State `failed`, "may not subscribe ... published to ..." | Ask the owner to add it to `to` |
| The owner removes a consumer from `to` | That consumer's stream ends at once, state `failed`; its copy stays as it was | Granted again: `alter subscription ... resume` |
| The owner's server has no users | Named publications are refused with "does not authenticate its clients" | Start it with `users = subscriberUsers(...)` |
| The owner changes the columns of a version | `create or replace publication` is refused | Publish a new version |

The rest (crashes, partitions, restores from backups, schema changes, rows the copy refuses) is handled as [Replicating between databases](cross-database-replication.md#when-things-fail) describes.

## Coming from `grant subscribe` in SQL

Publications created in SQL keep working: `grant subscribe on publication customers to billing_sync` grants every version, `grant ... version 1 to billing, shipping` one version, `revoke ... from` takes it back. To move to the annotation, add `to` with the same names to the `@Published` type, list them in `[subscribers]`, and start the server with `users = subscriberUsers(...)`: from then on the annotation is the list, and a name removed from it is revoked at the next start. A `@Published` type without `to` changes no grant, so the two can live side by side while a team moves.

## Run it

[products/db/examples/microservices](../examples/microservices) is the system above: `accounts`, `billing` and `shipping`, three programs with three databases, and `accounts_contracts`, the package of the owner's publication types that all three compile against. `./run.sh` builds and starts them, prints each copy as it changes, then writes the data map:

```text
accounts: publishes customers v1 to billing, shipping
accounts: serving on port 5541
shipping: recipients = [1 Ada Paris, 3 Cy Lyon]
billing: customers = [1 Ada ada@example.org, 2 Bob bob@example.org]
accounts: 1 customer added, 2 changed
shipping: recipients = [1 Ada Paris, 2 Bob Lille, 3 Cy Lyon, 4 Di Nantes]
billing: customers = [2 Bob bob@example.org, 4 Di di@example.org]
shipping: copy healthy
billing: copy healthy
```
