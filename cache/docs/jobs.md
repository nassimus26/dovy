# Background jobs on the cache

The `jobs` package runs background work from a queue. Its first home is [Dovy-DB](../../db/docs/jobs.md), where a job is added in the caller's transaction. The same API runs on Dovy-Cache when speed, or independence from the database, matters more than that.

**State:** planned, in step 5.6 of the [roadmap](../../spec/roadmap.md).

## Which one

| | Dovy-DB | Dovy-Cache |
|---|---|---|
| Added in the same transaction as your rows | Yes | No |
| A job acknowledged survives a crash of the node | Yes | As the cache is configured: with a replica, or with its log synced ([Persistence](persistence.md)) |
| Keeps working while the database is down | No | Yes |
| Leases, fences, retries, dead jobs, delays | Yes | Yes |

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation.
