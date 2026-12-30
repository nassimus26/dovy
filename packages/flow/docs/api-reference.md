# API reference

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

This documentation is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like Dovy's specification and documentation.
