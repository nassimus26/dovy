# Getting started

A program that saves an order and sends its email a moment later, whatever crashes in between. For work in several steps, start with [flows](flows.md).

The packages come from the Dovy repository. Clone it beside your project, and name them in its `dovy.toml`:

```toml
[dependencies]
dovydb = { path = "../dovy/products/db/core" }
dovydb_flow = { path = "../dovy/products/db/flow" }
dovyflow = { path = "../dovy/products/flow/flow" }
```

A job is a function with `@Job`. Add a call of it in the transaction that saves the order, then let workers run it:

```dovy
import dovydb.{Database}
import dovydb_flow
import dovyflow
import dovyflow.{Job}

@Derive(Json)
value Mail(to: String, subject: String)

@Job(queue = "mail", attempts = 8)
fun sendMail(mail: Mail): Result<Unit> {
    print("to ${mail.to}: ${mail.subject}")
    return Ok(Unit)
}

fun main(): Result<Unit> {
    let db = Database.open("data")?
    db.transact { tx ->
        tx.put("K/orders/1".bytes(), "ada@example.com".bytes())?
        dovydb_flow.enqueue(tx, Mail("ada@example.com", "Your order"), sendMail)
    }?
    dovyflow.Workers(dovydb_flow.backend(db)).run()
    return Ok(Unit)
}
```

`run` works until `stop()` is called, so end this program with Ctrl-C. If you stop it before the email is sent, the job is still there at the next start.

## On a schedule

```dovy
var workers = dovyflow.Workers(dovydb_flow.backend(db))
workers.cron("0 3 * * *", Report("daily"), buildReport, zone = "Europe/Paris")
workers.run()
```

The report is built once each night, however many processes run these workers.

## Next

- [Flows](flows.md): steps that wait for each other, with a history.
- [Jobs](jobs.md): the guarantees, failures, delays, schedules, and running on a cluster.
- [The tutorial](../../../../tutorials/18-background-jobs.md): a small shop, step by step.
- [Jobs on Dovy-Cache](on-dovy-cache.md): when the queue must not depend on the database.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
