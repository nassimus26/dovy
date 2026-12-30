# Overview

Dovy-Flow runs the work a program wants done later or regularly: an email, an invoice, a nightly report. It has two forms:

- A [job](jobs.md) is one function. It waits in [Dovy-DB](../../../db/docs/overview.md) or [Dovy-Cache](../../../cache/docs/overview.md), and a worker on any machine takes it.
- A [flow](flows.md) is a graph of steps that wait for each other, on a schedule, with a history. Its state is in PostgreSQL, MySQL, SQLite or Dovy-DB.

Both run again what failed, and what died with its machine. Two setups run the same flows:

- **On several machines**, as a service of its own with a replicated database: no machine is one that all the others need. [How to set it up](service.md).
- **Inside your program**, with a SQLite file, for small use: nothing more to install.

## What jobs do

| | |
|---|---|
| **Saved with your data** | With Dovy-DB, a job is added in your transaction: it exists if and only if the transaction commits |
| **Tried again** | A job that fails runs again after a delay that doubles; after its last attempt it is kept with its error |
| **Taken over** | When a worker dies, another takes its jobs. The first can no longer end them |
| **Later and regularly** | After a delay, at a time, every so often, or on a cron expression in a time zone |
| **On many machines** | On a Dovy-DB cluster or on Dovy-Cache, any number of processes share the work |
| **From other languages** | With Dovy-DB, programs add and take jobs in [SQL](jobs.md#from-sql) |

A job can run more than once, after a crash between its work and its end. The guide shows [how to make that safe](jobs.md#the-guarantees).

## What flows do

| | |
|---|---|
| **Steps that wait for each other** | Each gets the results of those before it, with their types |
| **Started by a schedule or an event** | A date, a new file, a new row, a message, or the end of another flow |
| **Branches and lists** | A step can be skipped, run after a failure, or run once for each item of a list |
| **A history** | Every run, step, attempt, error and log line, for as long as you choose |
| **Past dates** | A schedule can be run for the dates it missed, or again for those that failed |
| **Restart from any step** | The steps before it keep their results |
| **Exactly once** | What a step writes in the same database is written once, whatever crashes |
| **On many machines** | Any instance starts what is due, takes steps and serves the pages; when one stops, the others [go on](service.md#when-something-stops) |
| **People** | A step can wait for someone to approve it |
| **Python, or any program** | [A program can be a step](flows.md#steps-in-python) |
| **An editor in the browser** | People [draw flows](studio.md) or write them as Dovy scripts, try them and publish them, without a new program |
| **Web pages** | [Watch, start, cancel and restart](web.md) from a browser, for those you allow |

## What it does not do yet

Apache Airflow, the best known tool of this kind, has ready-made operators for hundreds of services. With Dovy-Flow you call a Dovy package, an HTTP API or a Python program.

## The packages

| Package | What it is |
|---|---|
| `dovyflow` | Flows; and for jobs, `@Job`, `enqueue`, `Workers` and schedules |
| `dovyflow_web` | The web pages of flows, and `sessionsIn`, which keeps who is signed in |
| `dovyflow_studio` | The editor, added to these pages |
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
