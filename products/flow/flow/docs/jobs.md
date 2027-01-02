# Jobs

Work a program wants done later, once, whatever crashes: an email, an invoice, a thumbnail, a call to a slow service. The `dovyflow` package keeps it in the database the program already has. This page is the guide; the [tutorial](../../../../tutorials/18-background-jobs.md) builds a small program step by step; the storage under it is in [Queues, expiry and counters](../../../db/docs/queues-expiry-counters.md).

## A first job

A job is a function with `@Job`. It takes one argument, which must encode as JSON, and returns `Result<Unit>`.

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
    dovyflow.Workers(dovydb_flow.backend(db), concurrency = 64).run()
    return Ok(Unit)
}
```

The order and its email are saved together or not at all. `Workers.run` serves every queue a `@Job` of the program names, until `stop()` is called from another fiber. Run it in the program that adds the jobs, or, on a [cluster](../../../db/docs/clusters.md), in as many programs as you like. A database directory is for one program at a time; a second one is refused.

The packages are `dovydb_flow` (`products/db/flow`) and `jobs` (`products/flow/flow`).

[products/db/examples/jobs](../../../db/examples/jobs/src/main.dovy) is a whole program: an order saved with its jobs, a mail that fails once and is sent on its second try, points given exactly once, sessions that expire and a counter. `dovy run` in its folder ends with:

```
mail to ada@example.com, attempt 2: Your order
jobs done: 2, failed attempts: 1
points of ada: 25
sessions: 1, then 0
views: 1000
```

## The guarantees

- **A job exists if and only if its transaction commits.** There is no moment at which the order is saved and its email is lost, or the reverse.
- **A job runs at least once.** It is removed when its handler has returned `Ok`, not before.
- **A job is never held by two workers.** A worker whose lease has passed can no longer end the job.
- **A handler may run again** after a crash between its work and the end of the job. Make that safe, in one of two ways:
  - It writes to the same database: end the job in the same transaction, with `dovydb_flow.finishIn(tx)`. The work is then done exactly once.
  - It calls another system: pass the job's id, `dovyflow.current()?.id`, as an idempotency key. It is the same for every attempt.

```dovy
@Job(queue = "ledger")
fun credit(c: Credit): Result<Unit> {
    db.transact { tx ->
        accounts.add(tx, c.account, c.cents)?
        dovydb_flow.finishIn(tx)
    }?
    return Ok(Unit)
}
```

## When a worker dies

A worker holds a job by a lease, 30 seconds by default, and its process renews it at each third of that time. **The lease is not a guess at how long a job takes.** A job that runs for an hour keeps its lease for an hour. It says how long the others wait before they take over from a process that died: `Workers(backend, lease = 10s)`.

Each claim gets a fence, a number larger than the one before. A process that was paused, and wakes after its lease passed, finds that its fence is old: it cannot end the job, and its handler is stopped. For a system outside the database that checks fences, `dovyflow.fence()` gives it.

A job whose workers keep dying, because it crashes the process, counts one attempt each time, and ends among the dead jobs like any other.

## When a job fails

An `Err`, or a failure such as an index out of range, runs the job again after a delay: `backoff` (1 second by default), then twice that, up to an hour, a quarter more or less so that jobs that failed together do not come back together. After `attempts` tries (5 by default) the job is dead: it stays, with its last error, until someone decides.

| | |
|---|---|
| `Err(dovyflow.Abandon("no such user"))` | The job is dead at once: no other attempt can help |
| `@Job(limit = 2min)` | An attempt that takes longer is stopped, and counts as failed |
| `backend.dead`, `backend.revive`, `backend.remove` | List a queue's dead jobs, queue one again, remove one |
| `backend.counts` | How many jobs are ready, delayed, held and dead |

## Later, once, first

| | |
|---|---|
| `enqueue(tx, args, job, after = 10min)` | Not before ten minutes |
| `enqueue(tx, args, job, at = instant)` | Not before that time |
| `enqueue(tx, args, job, key = "invoice-42")` | Nothing is added, and `null` returned, while a job with that key is queued |
| `enqueue(tx, args, job, priority = 200)` | From 0 to 255, 100 by default; the highest runs first |

Without a transaction of your own, `dovyflow.enqueue(backend, args, job)` adds the job in one of its own.

## On a schedule

```dovy
var workers = dovyflow.Workers(dovydb_flow.backend(db))
workers.every(5min, Refresh("catalog"), refresh)
workers.cron("0 3 * * *", Report("daily"), buildReport, zone = "Europe/Paris")
workers.run()
```

Each tick adds one job, however many processes run these workers. A tick at which no process was running is not made up for.

`@Every` and `@Cron` ([24.7](../../../../spec/24-conveniences.md)) run a function in every process that has them, with no queue and no retry. Use them for what each process does for itself.

## Stopping and upgrading

`stop()` takes no more jobs. `run(grace = 30s)` returns when those running have ended, and gives back the ones that did not in time, without counting the attempt.

During an upgrade, old and new programs run side by side. A worker that meets a job whose function it does not have puts it back for 5 seconds, without counting the attempt, so a newer one takes it. Renaming a job's function changes its name in the queue: keep the old function until its jobs are gone.

## From SQL

Programs in other languages use the same queues over PostgreSQL's protocol. Each step is a table function, and runs in the statement's transaction, so a job added in a `begin` block exists only if it commits:

```sql
begin;
insert into orders values (42, 'ada@example.com');
select id from queue_add('mail', 'sendMail', '{"to":"ada@example.com"}');
commit;

select due from queue_wait('mail', 30);            -- until a job is there, 30 s at most
select * from queue_claim('mail', 30, 10);         -- up to 10 jobs, for 30 s
select done from queue_finish('mail', $id, $fence);
```

| Function | Gives |
|---|---|
| `queue_add(queue, name, payload [, delay [, key [, priority]]])` | `id`, null when a job with that key is queued |
| `queue_claim(queue, lease, count)` | `id`, `name`, `payload`, `attempt`, `attempts`, `fence`, `deadline` |
| `queue_renew(queue, id, fence, deadline, lease)` | the new `deadline`, null when another worker has the job |
| `queue_finish(queue, id, fence [, deadline])` | `done`: false when another worker has the job; roll back then |
| `queue_retry(queue, id, fence, delay, error [, deadline])` | `done`, likewise; the job is dead after its last attempt |
| `queue_wait(queue, seconds)` | `due`; 60 seconds at most, and the connection is busy meanwhile |
| `queue_stats(queue)` | `ready`, `delayed`, `held`, `dead` |

Times are seconds, with a fraction if needed; a deadline is what `queue_claim` or `queue_renew` gave. `name` and `payload` are the qualified name of a `@Job` function and its argument as JSON when Dovy workers run the job, and anything you like when your own do.

## On a cluster

`dovydb_flow.backend(cluster)` takes a [cluster](../../../db/docs/clusters.md) as it takes one database. A queue's jobs are rows like any others: replicated, moved when ranges are rebalanced, and kept when a node is lost. A job whose node was lost while running it is taken over when its lease passes.

Claims there are ordinary transactions. Two processes that choose the same jobs conflict; one of them tries again and looks further into the queue. Many small claims on one queue are therefore slower than on one database; larger `concurrency` per process means fewer, larger claims.

Clocks matter a little: a lease passes by the clock of the process that looks. Nodes whose clocks differ by more than a third of the lease take jobs over too early. The fence still refuses the first worker, so the job is not ended twice, but it may run twice.

## What works today

| Part | State |
|---|---|
| Everything above | Works, on one database and on a cluster; tested in `products/db/core/src/queue_test.dovy`, `products/flow/flow` and `products/db/flow`, the loss of a node included |
| Workers woken by a commit | Works, on one database and on a cluster ([how](../../../db/docs/queues-expiry-counters.md#waits-woken-by-a-commit)) |
| A finished job removed in place | Works, on one database and on a cluster ([how](../../../db/docs/queues-expiry-counters.md#queue-storage)) |
| Queues from SQL | Works; tested in `products/db/sql/src/queues_test.dovy` |
| The same API on Dovy-Cache ([its page](on-dovy-cache.md)) | Works |

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
