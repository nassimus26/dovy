# Flows

A flow is a graph of steps: each waits for others, gets their results, and is tried again alone. Use one for a nightly report, an import in several parts, or any work of which you want the history.

For one thing to do later, such as an email, a [job](jobs.md) is enough.

## A first flow

```dovy
import dovyflow.{Flow, Flows}
import postgres
import postgres.{Config}

fun sales(): Flow {
    let flow = Flow("sales", cron = "0 3 * * *", zone = "Europe/Paris")
    let orders = flow.step("orders") { run -> Ok([120, 80, 45]) }
    let total = flow.step("total", after = [orders]) { run -> Ok(run.result(orders).sum()) }
    flow.step("report", after = [total]) { run ->
        run.log("sales until ${run.at.iso()}")
        Ok("${run.result(total)} euros")
    }
    return flow
}

fun main(): Result<Unit> {
    let pool = postgres.Pool(Config.url("postgres://app@localhost/shop")?)
    Flows(pool.database(), [sales()]).run()
    return Ok(Unit)
}
```

- `step` returns the step, and `after` takes steps, so a flow cannot wait for itself and a misspelt name does not compile.
- `run.result(orders)` is a `List<Int>`: the compiler knows the type of each result. A result is kept as JSON, so its type must encode as JSON.
- `run()` serves the flows until `flows.control.stop()`. Start the program on as many machines as you like: each step runs on one of them.

Its state is in tables named `dovy_flow_...`, made at the first start, in PostgreSQL, MySQL, SQLite or [Dovy-DB](../../../db/docs/overview.md).

## When it runs

| You write | It runs |
|---|---|
| `Flow("sales", cron = "0 3 * * *", zone = "Europe/Paris")` | At 3:00 each night in Paris |
| `Flow("sync", every = 10min)` | Every ten minutes |
| `Flow("import")` | When a program calls `flows.start(flow, input)` or someone presses the button of the [pages](web.md) |
| `flow.onFiles("in")`, `onRows`, `onRunOf`, `on` | When [something happens](#start-on-an-event) |

A run has a date, `run.at`, and covers what happened since the one before, `run.since`. Read those two and not the clock: the run then does the same thing when it is run again a week later.

When no process ran for a while, the last missed date gets its run. With `catchUp = true`, all of them do. A flow has one run at a time; `runsAtOnce` allows more.

`start` gives the run's id. With a `key`, a second call starts nothing. A step reads what `start` was given with `run.input<Order>()`.

## Start on an event

```dovy
let flow = Flow("orders", runsAtOnce = 10)
flow.onFiles("/data/in", endsWith = ".csv")
flow.step("load") { run -> load(run.input<String>()) }
```

| You write | A run starts for each | Its input |
|---|---|---|
| `flow.onFiles("/data/in", endsWith = ".csv")` | New file, once it stops growing | The path |
| `flow.onRows("orders", "id") { Ok(pool.database()) }` | Row added to a table | Its number |
| `flow.onRunOf("sales")` | Run of the flow `sales` that succeeded, in the same database | That run's id |
| `flow.on("name", every = 10s) { position -> ... }` | Event that your function finds | What you give |

Each event starts one run, whatever crashes: what was seen is kept in the same transaction as the runs. A flow has one run at a time, so set `runsAtOnce` when events come close together.

For a message, call `start` where you receive it, with a key that names the message. When it is delivered twice, the second changes nothing:

```dovy
while true {
    let m = consumer.poll()? ?? continue
    flows.start(flow, m.text ?? "", key = "${m.partition}/${m.offset}")?
    consumer.commit()?
}
```

<details><summary>Read more: rows, and your own events</summary>

- `onRows` asks the table for numbers higher than those it knows, every five seconds. Rows that are there when the flow first starts do not count. A transaction that stays open for more than a minute can add a row that is missed. In that case, or for changed rows, call `flows.start` in the transaction that writes the row: the run then exists if and only if the row does.
- `onFiles` reads a directory that every machine must see. A file that is taken away and comes back is a new one. Move the files you are done with, so the directory stays small.
- `on` gives your function the `position` it returned the last time, an empty text at first. It returns `Found(events, position)`, and is called by one process at a time:

```dovy
flow.on<Int>("tickets", every = 1min) { position ->
    let tickets = ticketsAfter(position)?
    Ok(Found(tickets.map { Event(it) }, "${tickets.max() ?? position.toInt() ?? 0}"))
}
```

</details>

## When a step fails

An `Err`, or a failure such as an index out of range, runs the step again after a delay that doubles, three times in all.

| Option of `step` | What it does |
|---|---|
| `attempts = 5` | How many times it is tried |
| `backoff = 10s` | The first delay |
| `limit = 5min` | Stops an attempt that takes longer |
| `uses = "old server"` | Shares a [limit](#share-something-slow) with other steps |

`Err(Abandon("no such file"))` is not tried again. The steps that wait for a failed one are `blocked`, and the run is `failed`.

When its process dies, another [on any machine](service.md) takes the step after `lease`, 5 seconds unless you say otherwise. This does not count as one of the attempts, except for a step with `attempts = 1`, which never starts twice. A machine cut off from the database is treated the same way: it may still work on a step that another has taken, but its result is no longer accepted. Machines need not have the same time, since the clock of the database counts.

## Do something exactly once

A step can run twice: its process may die after the work and before the end is written. Where the work is in the same database as the flows, `commit` writes both together:

```dovy
let paid = flow.step("pay") { run ->
    let db = pool.database()
    run.commit(db) {
        db.execute("insert into payments (run, amount) values (?, ?)", [SqlValue.Text(run.run), SqlValue.Integer(120)])?
        Ok(120)
    }
}
```

The payment and the end of the step are one transaction, so there is one payment however often the step is tried. For work elsewhere, give the other side `run.run` and `run.step` as a key that it accepts once.

## Choose a branch

`onlyIf` skips a step, and those that wait for it. `whenever` says when a step runs:

| `whenever` | It runs when those before it |
|---|---|
| `When.Succeeded`, the default | All succeeded |
| `When.NoneFailed` | Succeeded or were skipped: to join two branches |
| `When.AnySucceeded` | Ended, and one succeeded |
| `When.AnyFailed` | Ended, and one failed |
| `When.Ended` | Ended, however: to clean up |

```dovy
let small = flow.step("small", after = [total], onlyIf = { run -> Ok(run.result(total) < 1000) }) { run -> Ok("a quiet day") }
let big = flow.step("big", after = [total], onlyIf = { run -> Ok(run.result(total) >= 1000) }) { run -> Ok("a good day") }
flow.step("mail", after = [small, big], whenever = When.NoneFailed) { run ->
    Ok(run.find(small) ?? run.result(big))
}
```

`run.find(step)` is `null` when that step did not succeed.

## One step for each item

`each` runs its body for each item of a list that an earlier step made, on all your workers:

```dovy
let files = flow.step("files") { run -> Ok(["a.csv", "b.csv", "c.csv"]) }
let sizes = flow.each("sizes", files, most = 10) { run, file -> Ok(file.byteCount) }
flow.step("sum", after = [sizes]) { run -> Ok(run.result(sizes).sum()) }
```

Each item is tried again alone, at most `most` run at once, and the result is the list of theirs in the same order.

## Tell someone

```dovy
flow.step("tell", after = flow.steps, whenever = When.AnyFailed) { run -> warn("sales failed: ${run.errors}") }
flow.late("late", after = 2h) { run -> warn("sales still runs after two hours") }
```

`flow.steps` is every step so far, and `run.errors` has the error of each that failed. `late` calls its body once when a run takes longer than that; the run goes on.

## Wait for something outside

A step that needs a file which has not arrived returns `Later`:

```dovy
flow.step<Int>("file") { run ->
    if fs.exists("in/${run.at.iso().take(10)}.csv") { Ok(1) } else { Err(Later(5min, "no file yet")) }
}
```

It is asked again five minutes later, for as long as it takes. It holds no worker meanwhile, and this does not count as an attempt.

## Ask a person

```dovy
let ok = flow.approval("ok", after = [total], role = "manager", within = 24h) { run ->
    mail("boss@example.com", "Please look at ${run.run}")?
    Ok("Pay ${run.result(total)} euros?")
}
flow.step("pay", after = [total, ok]) { run -> pay(run.result(total), run.result(ok).by) }
```

The body returns the question, and can send someone the link. The run then waits, and holds no worker. The [pages](web.md) show the question with two buttons to those who have the `role`; a program calls `flows.answer(id, "ok", true, by = "ana")`.

| Answer | What follows |
|---|---|
| Yes | The next steps run. `run.result(ok)` has who said it, `by`, and their `note` |
| No | The step and those that wait for it are skipped |
| None `within` the time | The step has failed. Without `within`, it waits for good |

A run that waits counts for `runsAtOnce`.

## Steps in Python

`program` runs any program as a step:

```dovy
let rows = flow.step("rows") { run -> Ok([3, 4, 5]) }
let total = flow.program<Int>("total", ["python3", "total.py"], after = [rows], limit = 10min)
flow.step("report", after = [total]) { run -> Ok("${run.result(total)} euros") }
```

```python
import json, sys

given = json.load(sys.stdin)
print("adding up", file=sys.stderr)
print(json.dumps(sum(given["results"]["rows"])))
```

- It reads one JSON object: `input`, and `results` with the result of each step before it.
- The last line it prints is its result, as JSON. What it prints before, and its error output, are in the log of the run.
- A status other than 0 is a failure, which is tried again like any other. When the step is stopped, so is the program.
- `FLOW_RUN`, `FLOW_STEP`, `FLOW_AT`, `FLOW_SINCE` and `FLOW_ATTEMPT` are in its environment.

For a short call, `import py` runs Python inside your program ([Calling Python](../../../../docs/15-interoperability.md#calling-python)). One such call runs at a time, while each `program` is a process of its own.

## Share something slow

When an old server bears three calls at once, name it in the steps that call it, and give the limit to `Flows`:

```dovy
let rows = flow.step("rows", uses = "old server") { run -> download(run.at) }

Flows(db, [sales()], limits = ["old server": 3]).run()
```

The limit holds over all flows and all machines.

## Run past dates

```dovy
flows.backfill(flow, from, to, most = 4)?
```

Each date of the schedule from `from` to `to` that has no run gets one, four at once here, beside the scheduled ones. `again = Again.Failed` also runs those that failed, `Again.All` runs every date again, `newestFirst` starts at the end, and `dryRun` only returns the list.

## Restart, cancel, pause

| Call | What it does |
|---|---|
| `flows.restart(id)` | Runs what did not succeed again; the rest keep their results |
| `flows.restart(id, from = "total")` | Runs that step and all after it again |
| `flows.cancel(id)` | Ends a run. A step that runs is stopped within a third of `lease` |
| `flows.pause("sales")`, `resume` | Stops the schedule, and starts it again |

A run goes on with the graph it started with, also after you deploy a new version. A restart takes the graph of the new one.

## The history

`flows.runs("sales")`, `steps(id)`, `tries(id)` and `lines(id)` give the runs, their steps, every attempt with its error, and what `run.log` kept. `actions("sales")` says who started, canceled or approved something, for a `Flows` whose `who` is set, as the pages do. The [web pages](web.md) show the same. It is kept for good, or for as long as `Flow(keep = 90d)` says.

A `Flows` belongs to the fiber that made it. Another fiber makes its own, on a `Database` of its own.

## Coming from Airflow

| Airflow | Dovy-Flow |
|---|---|
| DAG, task | `Flow`, `step` |
| XCom | `run.result(step)`, with its type |
| Trigger rules | `whenever` |
| `@task.branch`, short circuit | `onlyIf` |
| Dynamic task mapping | `each` |
| Sensor, deferrable operator | `Err(Later(5min))` |
| Pools | `uses` and `limits` |
| Assets, `FileSensor`, event-driven DAGs | `onRunOf`, `onFiles`, `onRows`, `on` |
| `ApprovalOperator` | `approval` |
| `PythonOperator`, `BashOperator` | `step`, `program` |
| Backfill, clear | `backfill`, `restart` |
| Callbacks, deadline alerts | `When.AnyFailed`, `late` |
| `data_interval_start`, `data_interval_end` | `run.since`, `run.at` |
| A DAG file, put on the server | A flow in your program, or [made in the browser](studio.md) |
| Scheduler, executor, workers, triggerer, API server | Your program |

Dovy-Flow runs steps inside one program, where Airflow starts a process for each: 200 small steps side by side take 0.2 s instead of 33 s ([how it was measured](https://github.com/nassimus26/dovy/blob/main/bench/results/2026-12-30-flow-vs-airflow-linux-x64.md)). For steps that work for minutes, the difference is small.

What Airflow has and Dovy-Flow does not: ready-made operators for hundreds of services. See [the overview](overview.md#what-it-does-not-do-yet).

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
