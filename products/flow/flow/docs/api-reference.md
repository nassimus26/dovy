# API reference

## Flows

The packages `dovyflow`, `dovyflow_web` and `dovyflow_studio`. The guides explain how to use them: [flows](flows.md), [in the browser](studio.md).

| Declaration | What it does |
|---|---|
| `Flow(name, every, cron, zone, from, catchUp, runsAtOnce, keep)` | A graph of steps, and when it runs |
| `flow.step(name, after, whenever, attempts, limit, backoff, uses, onlyIf) { run -> }` | Adds a step |
| `flow.each(name, list, after, most, attempts, limit, backoff, uses) { run, item -> }` | Adds a step that runs for each item of the result of `list` |
| `flow.late(name, after, attempts) { run -> }` | Calls its body once when a run takes longer than `after` |
| `flow.approval(name, after, whenever, role, within, attempts, onlyIf) { run -> }` | Adds a step that asks a person; its result is an `Answer(by, note)` |
| `flow.program<T>(name, command, after, whenever, attempts, limit, backoff, uses, dir, env, onlyIf)` | Adds a step that is a program |
| `flow.onFiles(dir, endsWith, every)`, `onRows(table, key, every) { database }`, `onRunOf(flow)`, `on(name, every) { position -> }` | Starts a run for each event |
| `Found(events, position)`, `Event(input, key, at)` | What the function of `on` returns |
| `flow.steps`, `flow.next(time)` | The steps so far; the next date of the schedule |
| `StepRun` | What a body is given: `run`, `at`, `since`, `cause`, `attempt`, `item`, `errors`, `result(step)`, `find(step)`, `input<T>()`, `log(line)`, `commit(db) { }` |
| `Abandon(reason)`, `Later(after, reason)` | The errors that end a step at once, and that run it again later without counting an attempt |
| `Flows(db, flows, concurrency, lease, poll, limits)` | The flows of a program on a `sql.Database` |
| `flows.run(grace)`, `flows.control.stop()` | Serves the flows; ends that, from any fiber |
| `flows.finish(id, most)` | Serves them until a run is over: for tests |
| `flows.start(flow, input, key)`, `startJson` | Asks for a run; its id |
| `flows.backfill(flow, from, to, again, most, newestFirst, dryRun)` | Runs past dates; the ids |
| `flows.restart(id, from)`, `cancel(id)`, `pause(name)`, `resume(name)` | Changes a run, or a schedule |
| `flows.answer(id, step, yes, by, note)` | Answers a step made by `approval` |
| `flows.who` | Who acts through this object: kept for `actions` |
| `flows.all()`, `runs(name, limit, skip)`, `runCount(name)`, `info(id)`, `steps(id)`, `tries(id)`, `lines(id)`, `watches(name)`, `actions(name, limit)` | The history |
| `flows.asking(limit)`, `flows.going()` | The questions that wait for an answer, and how many runs of each flow go on |
| `copyFlows(from, to)` | Copies all flows and their history to an empty database: [moving](service.md#move-to-another-database) |
| `dovyflow_web.sessionsIn { database }` | Keeps sessions with the flows, for `Sessions` and `PasswordSignIn`, so that every instance knows them |
| `dovyflow_web.flowPages(look, change, at, reads, changes) { flows }` | The [web pages](web.md), as routes |

### Flows made while the program runs

`Flows(..., maker)` makes a `Flow` of each version it keeps. `dovyflow_studio` has a maker; you can write your own.

| Call | What it does |
|---|---|
| `flows.save(flow, source, plan, base, note)` | Keeps a new version, made from version `base`; an error when someone saved another meanwhile |
| `flows.publish(flow, version)`, `takeOff(flow)` | New runs start with this version; or with none |
| `flows.tryOut(flow, version, input)` | One run of a version, live or not; its id |
| `flows.versions(flow, limit)`, `version(flow, version)`, `made()` | What is kept, and which version is live |
| `dovyflow_studio.studioOf(services, databases, tasks, runners, limits)` | What people may use in the [editor](studio.md) |
| `Service(name, base, headers, methods, about, limit)` | A service, its address and the headers of each call |
| `Store(name, about) { database }` | A database |
| `task(name, fields, about) { run, form -> ... }`, `Field(name, label, kind, choices, required)` | A task of the program and its form |
| `Runner(name, command, about, dir, env)` | A program of the server that runs what people type |
| `studioPages(studio, look, change, draw, write, command, publish, twoPeople, at, reads, changes) { flows }` | The web pages with the editor, as routes |
| `studio.maker()` | The `maker` for `Flows` |

## Jobs

Three packages: `dovyflow` is the API, and `dovydb_flow` and `dovycache_flow` keep the jobs. The [guide](jobs.md) explains how to use them.

| Declaration | What it does |
|---|---|
| `@Job(queue, attempts, limit, backoff, priority)` | Makes a function of one argument a job |
| `dovydb_flow.enqueue(tx, args, job, after, at, key, priority)` | Adds a job in the transaction `tx`; its id, or `null` when its `key` is queued |
| `dovydb_flow.finishIn(tx)` | Ends the running job in `tx`, with the handler's own writes |
| `dovydb_flow.backend(store)` | The queues of a `Database` or a `ClusterDatabase`, for `Workers` and `dovyflow.enqueue` |
| `dovyflow.enqueue(backend, args, job, ...)` | Adds a job in a transaction of its own |
| `dovyflow.Workers(backend, concurrency = 16, queues = [], lease = 30s, poll = 5s)` | The workers of a process: `run(grace)`, `stop()`, `report()`, `every(interval, args, job)`, `cron(expression, args, job, zone)` |
| `dovyflow.current()`, `dovyflow.fence()` | The job a handler runs, and its fence |
| `dovyflow.Abandon(reason)` | The error that makes a job dead at once |
| `Backend.counts`, `dead`, `revive`, `remove` | A queue's state, and its dead jobs |
| `dovycache_flow.backend(client)` | The queues of a Dovy-Cache or Redis server |

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
