# Background jobs

**Level 18 · Advanced.** Work done later, once, even when the program stops: saved with your data, retried, and run on a schedule.

A customer orders a book. The order must be saved now; the mail that confirms it can leave a moment later, and must not be lost if the mail server is down or your program restarts. That mail is a *background job*. You will build a small shop that queues such jobs and runs them.

Two packages do the work:

- **`jobs`** is the general part: what a job is, the workers that run it, retries and schedules. It stores nothing itself.
- **`dovydb_flow`** keeps the jobs in Dovy-DB, a database that lives inside your program, with no server to install. The last section keeps them in Dovy-Cache instead.

For work that may be forgotten when the program stops, a task is enough: see [Concurrency](11-concurrency.md).

## The project

Make a project and add the packages to it:

```bash
dovy new shop
cd shop && dovy add dovydb && dovy add dovydb_flow && dovy add dovyflow
```

To build against their sources instead, as this page does, clone the Dovy repository next to your project:

```bash
git clone https://github.com/nassimus26/dovy
dovy new shop
```

and name them in the project's `dovy.toml`:

```toml
# file: shop/dovy.toml
[package]
name = "shop"
version = "0.1.0"
edition = "2027"

[dependencies]
dovydb = { path = "../dovy/products/db/core" }
dovydb_flow = { path = "../dovy/products/db/flow" }
dovyflow = { path = "../dovy/products/flow/flow" }
```

## A job is a function

Mark a function with `@Job` and name its queue. It takes one argument, which must encode as JSON, and returns `Result<Unit>`:

```kotlin dovy
// file: shop/src/handlers.dovy
import dovy.flow.{Job}

@Derive(Json)
internal value Mail(to: String, subject: String)

@Job(queue = "mail")
internal fun sendMail(mail: Mail): Result<Unit> {
    print("mail to ${mail.to}: ${mail.subject}")
    return Ok(Unit)
}
```

It only prints, so you can follow along without a mail server. `internal` lets the project's other files use it.

## Save the job with the order

`enqueue` adds a job. Given a transaction, it adds the job to that transaction, beside the order:

```kotlin dovy
// file: shop/src/orders.dovy
import dovy.db.{DbError, DbErrorKind}
import dovy.db.flow

internal fun order(item: String, email: String): Result<Unit> {
    db.transact<Unit> { tx ->
        tx.put("orders/$email/$item".bytes(), "paid".bytes())?
        dovydb_flow.enqueue(tx, Mail(email, "Your $item"), sendMail)?
        if item == "lamp" {
            return Err(DbError(DbErrorKind.Schema, "no lamp left"))
        }
        Ok(Unit)
    }?
    print("ordered: $item")
    return Ok(Unit)
}
```

The order and its mail are saved together, or not at all. The lamp is there to show the second case.

## Run the jobs

The main file opens the database and has three commands: `order`, `work` and `status`.

```kotlin dovy
// file: shop/src/main.dovy
import dovy.db.{Database}
import dovy.db.flow
import dovy.flow

internal lazy let db: Database = match Database.open(".data") {
    Ok(opened) -> opened
    Err(e) -> fail(e.message)
}

lazy let queue: dovyflow.Backend = dovydb_flow.backend(db)

// The queues that the `@Job` functions of this program name.
fun queues(): Set<String> = dovyflow.all().map { job -> job.queue }.toSet()

fun status(): Result<Unit> {
    for name in queues() {
        let n = queue.counts(name)?
        print("$name: ${n.ready} ready, ${n.delayed} delayed, ${n.dead} dead")
        for job in queue.dead(name, 10)? {
            print("  dead: ${job.payload.decodeUtf8() ?? ""}: ${job.error}")
        }
    }
    return Ok(Unit)
}

// Whether a job is still to run, now or after a delay.
fun pending(): Result<Bool> {
    for name in queues() {
        let n = queue.counts(name)?
        if n.ready + n.delayed + n.held > 0 {
            return Ok(true)
        }
    }
    return Ok(false)
}

fun work(): Result<Unit> {
    let workers = dovyflow.Workers(queue, concurrency = 1)
    let running = async { workers.run() }
    while pending()? {
        sleep(20ms)
    }
    workers.stop()
    let report = await running
    print("done: ${report.done}, failed attempts: ${report.failed}")
    return Ok(Unit)
}

fun main(args: List<String>): Result<Unit> {
    let result = match args[0] {
        "order" -> order(args[1], args[2])
        "work" -> work()
        else -> status()
    }
    match result {
        Ok(_) -> {}
        Err(e) -> print("refused: ${e.message}")
    }
    db.close()
    return Ok(Unit)
}
```

`Workers.run` takes jobs from the queues and runs them until `stop()`. This `work` stops when nothing is left, so you get your prompt back. It runs one job at a time to keep the output in order; without `concurrency`, up to 16 run at once.

Order a book, then a lamp:

```text
shop$ dovy run -- order book ada@example.com
ordered: book
```

```text
shop$ dovy run -- order lamp bob@example.com
refused: no lamp left
```

```text
shop$ dovy run -- status
mail: 1 ready, 0 delayed, 0 dead
```

One job, not two: the lamp's mail went away with its order. The program has also ended twice since the book was ordered, and its mail is still there, because it is in the database. Now run it:

```text
shop$ dovy run -- work
mail to ada@example.com: Your book
done: 1, failed attempts: 0
```

## When a job fails

A handler that returns an `Err` runs again after a delay: `backoff` (1 second by default), then twice that, and so on. After `attempts` tries (5 by default) the job is *dead*: it is kept, with its last error, until someone looks at it.

Make the mail server busy at the first try, and refuse an address that can never work:

```kotlin dovy
// file: shop/src/handlers.dovy
import dovy.flow
import dovy.flow.{Job}

@Derive(Json)
internal value Mail(to: String, subject: String)

value ServerBusy() : Error {
    pub get message: String = "the mail server is busy"
}

@Job(queue = "mail", attempts = 8, backoff = 200ms)
internal fun sendMail(mail: Mail): Result<Unit> {
    if not mail.to.contains("@") {
        return Err(dovyflow.Abandon("${mail.to} is not an address"))
    }
    let attempt = dovyflow.current()?.attempt ?? 1
    if attempt == 1 {
        return Err(ServerBusy())
    }
    print("mail to ${mail.to}: ${mail.subject} (attempt $attempt)")
    return Ok(Unit)
}
```

`dovyflow.current()` is the job being run. `dovyflow.Abandon` says that no other attempt can help, so the job is dead at once.

```text
shop$ dovy run -- order pen ada@example.com
ordered: pen
```

```text
shop$ dovy run -- order cup bob
ordered: cup
```

```text
shop$ dovy run -- work
mail to ada@example.com: Your pen (attempt 2)
done: 1, failed attempts: 2
```

```text
shop$ dovy run -- status
mail: 0 ready, 0 delayed, 1 dead
  dead: {"to":"bob","subject":"Your cup"}: bob is not an address
```

`work` also logs a warning for each failed attempt, with its error. Once the cause is repaired, `queue.revive("mail", job.id)` queues a dead job again, and `queue.remove("mail", job.id)` forgets it.

## Exactly once

A job runs *at least* once. If the machine loses power after the mail has left and before the job is marked as done, the job runs again, and Ada gets two mails. For a mail, that is a small harm. For loyalty points, it is a mistake in the accounts.

When the work is in the same database, end the job in the transaction that does the work, with `finishIn`:

```kotlin dovy
// file: shop/src/handlers.dovy
import dovy.db.{DbError, DbErrorKind}
import dovy.db.flow
import dovy.flow
import dovy.flow.{Job}

@Derive(Json)
internal value Mail(to: String, subject: String)

@Derive(Json)
internal value Credit(account: String, points: Int)

@Job(queue = "mail", attempts = 8)
internal fun sendMail(mail: Mail): Result<Unit> {
    print("mail to ${mail.to}: ${mail.subject}")
    return Ok(Unit)
}

@Job(queue = "ledger", backoff = 200ms)
internal fun giveCredit(credit: Credit): Result<Unit> {
    let key = "points:${credit.account}"
    db.transact<Unit> { tx ->
        db.counters().addIn(tx, key, credit.points)?
        dovydb_flow.finishIn(tx)?
        if dovyflow.current()?.attempt == 1 {
            return Err(DbError(DbErrorKind.Io, "the disk is full"))
        }
        Ok(Unit)
    }?
    print("${credit.account} has ${db.counters().value(key)?} points")
    return Ok(Unit)
}
```

The first attempt adds the points, ends the job, and then fails, on purpose. An order now queues both jobs:

```kotlin dovy
// file: shop/src/orders.dovy
import dovy.db.flow

internal fun order(item: String, email: String): Result<Unit> {
    db.transact<Unit> { tx ->
        tx.put("orders/$email/$item".bytes(), "paid".bytes())?
        dovydb_flow.enqueue(tx, Mail(email, "Your $item"), sendMail)?
        dovydb_flow.enqueue(tx, Credit(email, 25), giveCredit)?
        Ok(Unit)
    }?
    print("ordered: $item")
    return Ok(Unit)
}
```

```text
shop$ dovy run -- order ink ada@example.com
ordered: ink
```

```text
shop$ dovy run -- work
mail to ada@example.com: Your ink
ada@example.com has 25 points
done: 2, failed attempts: 1
```

25 points, not 50: the failed attempt took its points back with it.

When the work is in another system, such as a payment service, a transaction cannot cover it. Send `dovyflow.current()?.id` as the idempotency key: it is the same for every attempt, so the service can recognize a repeated request.

## Later, and only one

`after` delays a job. `key` names it: while a job with that key is queued, another is not added. Together they ask each customer once for a review, however much they order. The delay is 3 seconds here so that you can watch it; a shop would write `after = 72h`.

```kotlin dovy
// file: shop/src/orders.dovy
import dovy.db.flow

internal fun order(item: String, email: String): Result<Unit> {
    db.transact<Unit> { tx ->
        tx.put("orders/$email/$item".bytes(), "paid".bytes())?
        dovydb_flow.enqueue(tx, Mail(email, "Your $item"), sendMail)?
        dovydb_flow.enqueue(tx, Mail(email, "How was it?"), sendMail, after = 3s, key = "review:$email")?
        Ok(Unit)
    }?
    print("ordered: $item")
    return Ok(Unit)
}
```

```text
shop$ dovy run -- order map ada@example.com
ordered: map
```

```text
shop$ dovy run -- order bag ada@example.com
ordered: bag
```

```text
shop$ dovy run -- work
mail to ada@example.com: Your map
mail to ada@example.com: Your bag
mail to ada@example.com: How was it?
done: 3, failed attempts: 0
```

Two orders, one question. Once that job has run, its key is free again. `at` gives a time instead of a delay, and `priority`, from 0 to 255, lets urgent jobs pass the others.

## In a service, and on a schedule

A real program does not stop when its queue is empty. Start the workers beside your web server, and stop them when it shuts down:

```kotlin dovy
var scheduled = dovyflow.Workers(queue)
scheduled.every(5min, Refresh("catalog"), refresh)
scheduled.cron("0 8 * * MON", Mail("team@example.com", "This week"), sendMail, zone = "Europe/Paris")

let workers = scheduled
let running = async { workers.run(grace = 30s) }
// ... serve requests until the program is asked to stop ...
workers.stop()
let report = await running
```

- `every` and `cron` add a job at each tick. When several processes share the queue, each tick still adds only one.
- `grace` is how long the jobs that are running may take to end. The others go back to the queue.
- A worker holds a job by a *lease*, which it renews while the job runs. If its process dies, the lease ends after 30 seconds and another worker takes the job.

One program at a time can open a database directory, as in this tutorial; a second one gets an error. For workers in several processes, use a [cluster](../products/db/docs/clusters.md), or Dovy-Cache.

## The same jobs on Dovy-Cache

Only the backend changes. With `dovycache` (`../dovy/products/cache/core`) and `dovycache_flow` (`../dovy/products/cache/flow`) among the dependencies, and a [cache server](../products/cache/docs/getting-started.md) running:

```kotlin dovy
import dovy.cache.{CacheClient}
import dovy.cache.flow
import dovy.flow

let queue = dovycache_flow.backend(CacheClient.connect("127.0.0.1", 7301))
_ = dovyflow.enqueue(queue, Mail("ada@example.com", "Your book"), sendMail)?
dovyflow.Workers(queue).run()
```

The functions, retries, delays, keys and schedules stay as they are. What you give up is the transaction: the program can stop after the order is saved and before its job is added, and `finishIn` works only with Dovy-DB. Choose Dovy-Cache when several programs share a queue, or when jobs must go on while the database is down. Otherwise, start with Dovy-DB.

## Where next

- The guide, with every option, use from SQL, and what happens when a worker dies: [Background jobs](../products/flow/flow/docs/jobs.md).
- Jobs beside expiring sessions and fast counters, in one program: [products/db/examples/jobs](../products/db/examples/jobs/src/main.dovy).
- Dovy-Cache's side, and how to choose: [Background jobs on the cache](../products/flow/flow/docs/on-dovy-cache.md).

Previous: [Notebooks](17-notebooks.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
