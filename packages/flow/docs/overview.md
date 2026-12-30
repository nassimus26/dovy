# Overview

Dovy-Flow runs the work a program wants done later or regularly: an email, an invoice, a nightly report. A job is a function. It waits in [Dovy-DB](../../../db/docs/overview.md) or [Dovy-Cache](../../../cache/docs/overview.md), a worker on any machine takes it, and it runs again if it fails or if its worker dies.

There is no server to install for it: the jobs are kept where your data is, and the workers are part of your program.

## What it does

| | |
|---|---|
| **Saved with your data** | With Dovy-DB, a job is added in your transaction: it exists if and only if the transaction commits |
| **Tried again** | A job that fails runs again after a delay that doubles; after its last attempt it is kept with its error |
| **Taken over** | When a worker dies, another takes its jobs. The first can no longer end them |
| **Later and regularly** | After a delay, at a time, every so often, or on a cron expression in a time zone |
| **On many machines** | On a Dovy-DB cluster or on Dovy-Cache, any number of processes share the work |
| **From other languages** | With Dovy-DB, programs add and take jobs in [SQL](jobs.md#from-sql) |

A job can run more than once, after a crash between its work and its end. The guide shows [how to make that safe](jobs.md#the-guarantees).

## What it does not do yet

Tools such as Apache Airflow also run tasks that depend on each other, run a schedule again for past dates, keep a history of finished runs and show them on a web page. Dovy-Flow has none of these yet. It compares today with a job queue, such as Sidekiq, Celery or Quartz.

## The packages

| Package | What it is |
|---|---|
| `dovyflow` | `@Job`, `enqueue`, `Workers` and schedules |
| `dovydb_flow` | Jobs kept in Dovy-DB, in one database or a cluster |
| `dovycache_flow` | Jobs kept in Dovy-Cache, or in Redis |

## Its name before 0.6

Until 0.6 these packages were named `jobs`, `dovydb_jobs` and `dovycache_jobs`. The old names go on, so a program written for 0.5 needs no change:

| What you have | In 0.6 |
|---|---|
| `import jobs`, `import dovydb_jobs`, `import dovycache_jobs` | Still work: they give the same types and functions |
| Jobs waiting in a database or a cache | Run as they are: nothing kept there changed |
| Workers of 0.5 beside workers of 0.6 | Share the same queues on Dovy-Cache |

To change to the new names, replace `jobs` by `dovyflow` in the dependencies, the imports and the calls. Both names can be used in one program meanwhile.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like Dovy's specification and documentation.
