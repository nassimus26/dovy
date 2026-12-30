# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Common statements, one at a time, against a server that speaks
PostgreSQL's protocol: Dovy-DB or PostgreSQL.

    python3 bench/statements/run.py PORT [--clients 16] [--seconds 4]

It makes two tables (60,000 rows with an index, and 20,000 rows), then runs
each statement from several connections and prints how many a second were
answered, as JSON lines. The database must be empty. It needs nothing but
the standard library; README.md says how the servers are started.
"""

import argparse
import importlib.util
import json
import pathlib
import random
import threading
import time

ROWS, USERS = 60000, 20000

# `$R` is a number at random, another one for each statement.
STATEMENTS = [
    ("a row by its key", "select * from g where id = $R % 60000 + 1"),
    ("100 rows by a span of keys", "select id, v from g where id between $R % 59000 and $R % 59000 + 100"),
    ("a count over 1,000 keys", "select count(*), max(v) from g where id between $R % 59000 and $R % 59000 + 1000"),
    ("a page of 20 after a key", "select id, v from g where id > $R % 59000 order by id limit 20"),
    ("the last 20 rows", "select id, v from g order by id desc limit 20"),
    ("rows by an index", "select id, v from g where who = $R % 20000"),
    ("a count by an index", "select count(*) from g where who = $R % 20000"),
    ("a span of an index", "select id from g where who between $R % 19000 and $R % 19000 + 20"),
    ("a join for one row", "select g.id, u.name from g join u on u.id = g.who where g.id = $R % 60000 + 1"),
    ("a join by an index", "select u.name, g.v from u join g on g.who = u.id where u.id = $R % 20000"),
    ("an insert, `bigserial` and an index", "insert into g (who, v) values ($R % 20000, 'x')"),
    ("an update by key", "update g set v = 'y $R' where id = $R % 60000 + 1"),
]


def client():
    """The small client of the cluster's benchmark."""
    path = pathlib.Path(__file__).resolve().parent.parent / "cluster" / "run.py"
    spec = importlib.util.spec_from_file_location("cluster_bench", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.Pg


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("port", type=int)
    p.add_argument("--clients", type=int, default=16)
    p.add_argument("--seconds", type=float, default=4)
    a = p.parse_args()
    Pg = client()
    one = Pg(a.port)

    def ask(sql):
        rows, error = one.query(sql)
        if error:
            raise SystemExit(f"{sql[:80]}: {error}")
        return rows

    ask("create table g (id bigserial primary key, who bigint, v text)")
    ask("create index g_who on g (who)")
    ask("create table u (id bigint primary key, name text)")
    for at in range(0, ROWS, 500):
        ask("insert into g (who, v) values " + ",".join(f"({i * 7919 % USERS}, 'row {i} of the table')" for i in range(at, at + 500)))
    for at in range(0, USERS, 500):
        ask("insert into u values " + ",".join(f"({i}, 'user {i}')" for i in range(at, at + 500)))
    ask("analyze")
    time.sleep(2)
    for name, sql in STATEMENTS:
        times, errors = [], []

        def run():
            c, until, mine = Pg(a.port), time.monotonic() + a.seconds, []
            while (start := time.monotonic()) < until:
                _, error = c.query(sql.replace("$R", str(random.getrandbits(62))))
                mine.append(time.monotonic() - start)
                if error:
                    errors.append(error)
                    break
            times.extend(mine)

        threads = [threading.Thread(target=run) for _ in range(a.clients)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        if errors:
            raise SystemExit(f"{name}: {errors[0]}")
        times.sort()
        print(json.dumps({"name": name, "value": round(len(times) / a.seconds), "unit": "/s", "p50_ms": round(times[len(times) // 2] * 1000, 2), "p99_ms": round(times[len(times) * 99 // 100] * 1000, 2)}), flush=True)


if __name__ == "__main__":
    main()
