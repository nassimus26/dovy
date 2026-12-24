# Queues, expiry and counters

Job queues, caches, sessions and counters are hard on a database made for rows that live long. This page is about what Dovy-DB does for them in its engine, so that they need no second system, and about what each feature costs.

| Trouble in a database made for long-lived rows | What Dovy-DB does | State |
|---|---|---|
| Expired rows stay until a sweep job deletes them, and are read until then | Rows expire in the engine: never read once expired, reclaimed by merges | Planned |
| Workers ask for jobs at an interval | A wait on a queue ends when a commit adds a job | Planned |
| Every update of a job leaves a dead version, kept as long as any transaction is open | A queue keeps one version of a job; a finished one is removed in place | Planned |
| Increments of one row queue on its lock | Increments are merged in memory and committed in groups | Planned |

## On a cluster

Each feature is replicated like the rest of the database: what a commit acknowledged survives the loss of a node, and moves with its range when ranges are rebalanced. What differs is said under each feature.

## When to use Dovy-Cache instead

A database and a cache in one process fail together. When a cache or a queue must keep working while the database is down, or must not take its memory and disk, run [Dovy-Cache](../../cache/docs/README.md) beside it: the `jobs` package has the same API on both.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation.
