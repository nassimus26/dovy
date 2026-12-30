# Common statements, one at a time

`run.py` runs twelve statements that most applications send (a row by its key, a page, the last rows, a join, an insert, an update) over 60,000 rows, from 16 connections with `pgbench`, and prints how many a second the server answers.

    dovy-db --listen 127.0.0.1:5432 --data /tmp/bench --trust
    python3 bench/statements/run.py 5432

With `--prepared` the statements are prepared once and sent with their values, as most drivers do; without it they go as text, and are read each time.

It needs PostgreSQL's `psql` and `pgbench` on the path. The same command measures PostgreSQL on its own port. Start each server on an empty directory, on processors of its own (`taskset`), with nothing else running.

The [latest figures](../results/2026-12-30-dovy-db-0.5.7-vs-postgres-linux-x64.md).
