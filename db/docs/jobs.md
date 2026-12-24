# Background jobs

Work a program wants done later, once, whatever crashes: an email, an invoice, a thumbnail, a call to a slow service. The `jobs` package keeps it in the database the program already has. This page is the guide; the storage under it is in [Queues, expiry and counters](queues-expiry-counters.md).

## What works today

| Part | State |
|---|---|
| The `jobs` package: `@Job`, `enqueue`, workers, leases, retries, dead jobs, delays, schedules | Planned: step 5.6 of the [roadmap](../../spec/roadmap.md), being built |
| Jobs added in a Dovy-DB transaction (`dovydb_jobs`) | Planned |
| Workers woken by a commit, instead of asking at an interval | Planned |
| The same API on Dovy-Cache ([its page](../../cache/docs/jobs.md)) | Planned |

## The guarantees

- **A job exists if and only if its transaction commits.** There is no moment at which the order is saved and its email is lost, or the reverse.
- **A job runs at least once.** It is removed when its handler has returned `Ok`, not before.
- **A job is never held by two workers.** A worker whose lease has passed cannot finish the job, nor write under its fence.
- **A handler may run again** after a crash between its work and the end of the job. Make it safe to repeat: finish the job in the same transaction as the handler's writes, or pass the job's id as an idempotency key to the service it calls.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation.
