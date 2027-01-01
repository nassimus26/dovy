# Jobs on Dovy-Cache

The `dovyflow` package runs background work from a queue. Its first home is [Dovy-DB](jobs.md), where a job is added in the caller's transaction. The same API runs on Dovy-Cache when independence from the database matters more than that. New to jobs? Start with the [tutorial](../../../../tutorials/18-background-jobs.md).

**Works today**, on one node and on a cluster, and on a Redis server (run on 8.12.2).

```dovy
import dovycache.{CacheClient}
import dovycache_flow
import dovyflow

let queue = dovycache_flow.backend(CacheClient.connect("127.0.0.1", 7301))
_ = dovyflow.enqueue(queue, Mail("ada@example.com", "Your order"), sendMail)?
dovyflow.Workers(queue, concurrency = 64).run()
```

`@Job` functions, `enqueue`, `Workers` and schedules are those of the [guide](jobs.md). Only the backend differs, and it is a value, so a program can choose it by its configuration:

```dovy
let queue = if config.volatileJobs { dovycache_flow.backend(client) } else { dovydb_flow.backend(db) }
```

To move a queue, start workers on both, add to the new one, and stop the old ones when their queue is empty.

## Which one

| | Dovy-DB | Dovy-Cache |
|---|---|---|
| Added in the same transaction as your rows | Yes | No |
| A job acknowledged survives a crash of the node | Yes | As the cache is configured: with a replica, or with its log synced ([Persistence](../../../cache/docs/persistence.md)) |
| Keeps working while the database is down | No | Yes |
| Leases, fences, retries, dead jobs, delays | Yes | Yes |
| Jobs ended a second, one node, 32 workers ([measured](../../../../bench/results/2026-12-24-jobs-vs-postgres-redis-linux-arm64.md)) | 10,664 | 5,690; the same backend on Redis 8.12.2: 72,543 |
| From a job added to its worker, median | 3.6 ms | 0.6 ms |

Dovy-Cache runs each step as a Lua script, and its Lua interpreter is slower than Redis's. Choose it for a queue that must outlive the database's failures, not for its speed.

## What to know

- **An add is not part of your transaction.** The program can stop after your commit and before the add, or after an add whose transaction then fails. Where that matters, use Dovy-DB.
- **An add can happen twice.** The client sends a command again when the connection breaks before the answer. Give the job a `key`, and it is queued once.
- **Memory.** A queue is in memory whole. On a node that evicts keys, a queue can be evicted: run queues on a node with `--maxmemory-policy noeviction` (the default), where an add is refused when memory is full.
- **A lost answer** to a claim leaves its jobs held by no one until the lease ends. They run then, one attempt later.
- **A worker that waits** is woken by a job that is added or whose delay ends. A job whose worker was lost while others already waited is found at the latest after `poll` (5 seconds).

## How it is kept

All keys of a queue share a hash slot, `{queue}`, so one group of the cluster keeps it. Each step (add, claim, renew, finish, give back) is a Lua script, so it runs alone, and on a cluster it goes through the group's log as one entry.

| Key | Holds |
|---|---|
| `jobs:{q}:j` | Each job, by id |
| `jobs:{q}:r` | Waiting jobs, by priority, then time |
| `jobs:{q}:l` | Held jobs, by the end of their lease |
| `jobs:{q}:x` | Dead jobs |
| `jobs:{q}:u`, `:m`, `:b` | Keys of queued jobs; the last id, fence and ticks; the list workers wait on |

Redis streams with consumer groups were the first plan. They keep entries in the order they came, so priorities, delays, retries that wait and removal by key would each need a sorted set beside the stream. With the sorted sets there, the stream adds nothing.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
