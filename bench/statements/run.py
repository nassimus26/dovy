# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Common statements, one at a time, against a server that speaks
PostgreSQL's protocol: Dovy-DB or PostgreSQL.

    python3 bench/statements/run.py PORT [--clients 16] [--seconds 4] [--prepared]

It makes two tables (60,000 rows with an index, and 20,000 rows), then runs
each statement from several connections with `pgbench`, and prints how many a
second were answered, as JSON lines. PostgreSQL's `psql` and `pgbench` must
be on the path. The database must be empty. README.md says how the servers
are started.
"""

import argparse
import json
import re
import subprocess
import tempfile
import time

ROWS, USERS = 60000, 20000

# `$R` is a number at random, another one for each statement.
STATEMENTS = [
    ("a row by its key", "select id, v from g where id = $R % 60000 + 1"),
    ("100 rows by a span of keys", "select id, v from g where id between $R % 59000 and $R % 59000 + 99"),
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


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("port", type=int)
    p.add_argument("--clients", type=int, default=16)
    p.add_argument("--seconds", type=int, default=4)
    p.add_argument("--prepared", action="store_true", help="prepared statements, as most drivers send them")
    a = p.parse_args()
    server = ["-h", "127.0.0.1", "-p", str(a.port), "-U", "postgres"]

    def ask(sql):
        done = subprocess.run(["psql", *server, "-q", "-v", "ON_ERROR_STOP=1"], input=sql + ";", capture_output=True, text=True)
        if done.returncode:
            raise SystemExit(f"{sql[:80]}: {done.stderr}")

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
        with tempfile.NamedTemporaryFile("w", suffix=".sql") as script:
            script.write("\\set r random(0, 1000000000)\n" + sql.replace("$R", ":r") + ";\n")
            script.flush()
            command = ["pgbench", *server, "-n", "-M", "prepared" if a.prepared else "simple", "-c", str(a.clients), "-j", "2", "-T", str(a.seconds), "-f", script.name, "postgres"]
            done = subprocess.run(command, capture_output=True, text=True)
        rate, wait = re.search(r"tps = ([\d.]+)", done.stdout), re.search(r"latency average = ([\d.]+)", done.stdout)
        if done.returncode or not rate:
            raise SystemExit(f"{name}: {done.stderr or done.stdout}")
        print(json.dumps({"name": name, "value": round(float(rate[1])), "unit": "/s", "mean_ms": float(wait[1])}), flush=True)


if __name__ == "__main__":
    main()
