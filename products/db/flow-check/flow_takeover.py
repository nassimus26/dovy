#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""How soon the steps of a machine that died go on elsewhere, and whether
those of a machine that lives stay where they are.

    dovy build --release -o flow-check
    python3 flow_takeover.py ./flow-check DATABASE [ROUNDS] [SECONDS]

DATABASE is an empty `postgres://...` or `mysql://...` database whose server
runs on this machine, or `dovydb`. Three programs do steps of three seconds,
with the settings that `Flows` has by itself. In each of ROUNDS one of them is
killed: the time until each of its steps begins in another is measured, on the
clock of the database. Then nobody dies, and no step may begin twice: for
SECONDS the processors have twice as much to do as they can; the server
stands still for 2 s, then for 8 s; a program stands still for 2 s. Needs
psycopg, or PyMySQL.
"""

import os
import random
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time

exe, database = os.path.abspath(sys.argv[1]), sys.argv[2]
rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 20
seconds = float(sys.argv[4]) if len(sys.argv) > 4 else 30
log = open(tempfile.gettempdir() + "/flow-takeover.log", "ab")
rng = random.Random(1)
server = None
asked = 0

if database == "dovydb":
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = str(s.getsockname()[1])
    server = subprocess.Popen([exe, "serve", tempfile.mkdtemp(prefix="flow-takeover") + "/db", port], stdout=subprocess.PIPE)
    assert server.stdout.readline() == b"ready\n", "Dovy-DB did not start"
    database = f"postgres://dovy@127.0.0.1:{port}/dovy?sslmode=disable"
user, host, port, name = re.match(r"\w+://(\w+)@([\d.]+):(\d+)/(\w+)", database).groups()


def connected():
    if database.startswith("mysql"):
        import pymysql

        return pymysql.connect(host=host, port=int(port), user=user, database=name, autocommit=True)
    import psycopg

    return psycopg.connect(host=host, port=port, user=user, dbname=name, sslmode="disable", autocommit=True)


def read(q):
    with sql.cursor() as c:
        c.execute(q)
        return [tuple(r) for r in c.fetchall()]


def work():
    return subprocess.Popen([exe, "wait", database], stdout=log, stderr=log)


def ask(n):
    global asked
    subprocess.run([exe, "long", database, str(asked), str(asked + n)], check=True)
    asked += n


def attempts():
    return {r[0]: (r[1], r[2], r[3]) for r in read("select run, attempt, started, state from dovy_flow_steps")}


def servers():
    """The processes of the server."""
    out = subprocess.run(["ss", "-ltnpH", f"sport = :{port}"], capture_output=True, text=True).stdout
    first = int(re.search(r"pid=(\d+)", out).group(1))
    below = subprocess.run(["pgrep", "-P", str(first)], capture_output=True, text=True).stdout.split()
    return [first] + [int(p) for p in below]


def quiet(what, does):
    """Nobody dies while `does` goes on: no step begins twice."""
    before = sum(a[0] - 1 for a in attempts().values() if a[0] > 0)
    ask(18)
    time.sleep(1.5)
    does()
    settled()
    twice = sum(a[0] - 1 for a in attempts().values()) - before
    print(f"{what}: {twice} steps begun twice")
    return twice


def settled():
    until = time.time() + 120
    while any(a[2] != "succeeded" for a in attempts().values()):
        assert time.time() < until, attempts()
        time.sleep(0.2)


def busy():
    for _ in range(os.cpu_count() * 2):
        hogs.append(subprocess.Popen([sys.executable, "-c", "while True: pass"]))
    until = time.time() + seconds
    while time.time() < until:
        ask(6)
        time.sleep(1)
    for p in hogs:
        p.kill()
        p.wait()


def still(pids, for_):
    def does():
        for p in pids():
            os.kill(p, signal.SIGSTOP)
        time.sleep(for_)
        for p in reversed(pids()):
            os.kill(p, signal.SIGCONT)

    return does


going, hogs = [], []
try:
    subprocess.run([exe, "tables", database], check=True)
    going = [work() for _ in range(3)]
    time.sleep(1)
    sql = connected()
    took = []
    for r in range(rounds):
        ask(9)
        time.sleep(rng.uniform(0.5, 2.5))
        before = attempts()
        i = rng.randrange(3)
        # The clock of the database on this same machine is this one's.
        at = time.time() * 1000
        going[i].kill()
        going[i].wait()
        going[i] = work()
        settled()
        for run, (attempt, started, _) in attempts().items():
            if run in before and before[run][2] == "running" and attempt > before[run][0]:
                took.append((started - at) / 1000)
    took.sort()
    assert took, "no step was cut"
    print(f"{rounds} programs killed, {len(took)} steps begun again elsewhere after {took[len(took) // 2]:.1f} s in the middle, {took[0]:.1f} s at least, {took[-1]:.1f} s at most")
    twice = quiet(f"processors busy for {seconds:.0f} s", busy)
    twice += quiet("the server still for 2 s", still(servers, 2))
    twice += quiet("the server still for 8 s", still(servers, 8))
    twice += quiet("a program still for 2 s", still(lambda: [going[0].pid], 2))
    rows = read("select count(*) from saved")[0][0]
    runs = len({r[0] for r in read("select run from saved")})
    assert rows == runs == asked, (rows, runs, asked)
    print(f"{asked} steps, the work of each written once")
    sys.exit(1 if twice else 0)
finally:
    for p in going + hogs + ([server] if server else []):
        p.kill()
        p.wait()
