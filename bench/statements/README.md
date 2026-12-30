# Common statements, one at a time

`run.py` runs twelve statements that most applications send (a row by its key, a page, the last rows, a join, an insert, an update) over 60,000 rows, from 16 connections, and prints how many a second the server answers.

    dovy-db --listen 127.0.0.1:5432 --data /tmp/bench --trust
    python3 bench/statements/run.py 5432

The same command measures PostgreSQL on its own port. Start each server on an empty directory, on processors of its own (`taskset`), with nothing else running.

The client is one Python process. It answers for about 20,000 statements a second here, so two servers that both come near that are not told apart.

The [latest figures](../results/2026-12-30-dovy-db-0.5.7-vs-postgres-linux-x64.md).
