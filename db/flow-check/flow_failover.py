#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Flows on several instances whose replicated database loses machines.

    dovy build --release -o flow-check
    (cd ../node && dovy build --release -o dovy-db)
    python3 flow_failover.py ./flow-check ../node/dovy-db [RUNS] [SEED]
    python3 flow_failover.py ./flow-check postgres [RUNS] [SEED]

With `dovy-db`, a cluster of three nodes: each is killed in turn, so the one
that leads is too, and comes back later. With `postgres` (run by a user that
may `su postgres`), a primary with a synchronous standby: the primary is
killed, the standby promoted, and the old primary made again as its standby.
The instances know every address, are killed now and then too, and connect
to what is left by themselves. Needs psycopg.
"""

import os
import random
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

import psycopg

exe, kind = os.path.abspath(sys.argv[1]), sys.argv[2]
runs = sys.argv[3] if len(sys.argv) > 3 else "100"
seed = int(sys.argv[4]) if len(sys.argv) > 4 else 1
WORKERS = 3
rng = random.Random(seed)
root = tempfile.mkdtemp(prefix="flow-failover-")
os.chmod(root, 0o777)
log = open(tempfile.gettempdir() + "/flow-failover.log", "ab")


def free():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def reached(port, body, limit=60):
    """Try `body` on the server at `port` until it works."""
    until = time.time() + limit
    while True:
        try:
            with psycopg.connect(host="127.0.0.1", port=port, user=USER, dbname=USER, sslmode="disable", connect_timeout=2, autocommit=True) as c:
                return body(c)
        except psycopg.Error:
            if time.time() > until:
                raise
            time.sleep(0.02)


class Cluster:
    """Three nodes of Dovy-DB."""

    def __init__(self):
        self.ports, self.inner = [free() for _ in range(3)], [free() for _ in range(3)]
        self.nodes = [None] * 3
        self.next = 0
        for i in range(3):
            self.start(i, first=i == 0)
            time.sleep(0.5)
        for p in self.ports:
            reached(p, lambda c: c.execute("select 1"))

    def start(self, i, first=False):
        cmd = [kind, "--data", f"{root}/{i}", "--listen", f"127.0.0.1:{self.ports[i]}", "--node-id", str(i + 1),
               "--cluster", f"127.0.0.1:{self.inner[i]}", "--nodes", "3"]
        if not first:
            cmd += ["--seeds", ",".join(f"127.0.0.1:{p}" for p in self.inner if p != self.inner[i])]
        self.nodes[i] = subprocess.Popen(cmd, stdout=log, stderr=log)

    def lose(self):
        i = self.next % 3
        self.next += 1
        self.nodes[i].kill()
        self.nodes[i].wait()
        self.lost = i
        return self.ports[(i + 1) % 3]

    def mend(self):
        self.start(self.lost)
        reached(self.ports[self.lost], lambda c: c.execute("select 1"))

    def stop(self):
        for n in self.nodes:
            if n:
                n.kill()
                n.wait()


class Standby:
    """A PostgreSQL primary with a synchronous standby."""

    BIN = "/usr/lib/postgresql/16/bin"

    def __init__(self):
        self.ports = [free(), free()]
        self.main = 0
        self.su(f"{self.BIN}/initdb -D {root}/0 -A trust -U postgres")
        self.start(0)
        self.follow(1)

    def su(self, line, check=True):
        subprocess.run(["su", "postgres", "-c", line], check=check, stdout=log, stderr=log)

    def start(self, i):
        self.su(f"{self.BIN}/pg_ctl -D {root}/{i} -w -l {root}/log{i} -o \"-p {self.ports[i]} -c listen_addresses=127.0.0.1 -c max_connections=200 -c unix_socket_directories={root} -c wal_level=replica -c hot_standby=on\" start")

    def follow(self, i):
        shutil.rmtree(f"{root}/{i}", ignore_errors=True)
        self.su(f"{self.BIN}/pg_basebackup -h 127.0.0.1 -p {self.ports[self.main]} -U postgres -D {root}/{i} -R -c fast")
        self.start(i)
        self.wait_for("*")

    def wait_for(self, names):
        """Whether a commit is answered only once the standby has it."""
        for line in (f"alter system set synchronous_standby_names = '{names}'", "select pg_reload_conf()"):
            reached(self.ports[self.main], lambda c: c.execute(line))

    def lose(self):
        old, self.main = self.main, 1 - self.main
        self.su(f"{self.BIN}/pg_ctl -D {root}/{old} -m immediate stop")
        self.su(f"sed -i '/^synchronous_standby_names/d' {root}/{self.main}/postgresql.auto.conf")
        self.su(f"{self.BIN}/pg_ctl -D {root}/{self.main} reload")
        self.su(f"{self.BIN}/pg_ctl -D {root}/{self.main} -w promote")
        self.lost = old
        return self.ports[self.main]

    def mend(self):
        self.follow(self.lost)

    def stop(self):
        for i in range(2):
            self.su(f"{self.BIN}/pg_ctl -D {root}/{i} -m immediate stop", check=False)


USER = "postgres" if kind == "postgres" else "dovy"
store = Standby() if kind == "postgres" else Cluster()
hosts = ",".join(f"127.0.0.1:{p}" for p in store.ports)
database = f"postgres://{USER}@{hosts}/{USER}?sslmode=disable&target_session_attrs=read-write"


def work():
    return subprocess.Popen([exe, "work", database, "5000"], stdout=log, stderr=log)


going, pauses, kills, code, said = [], [], 0, 1, ""
try:
    subprocess.run([exe, "tables", database], check=True)
    going = [work() for _ in range(WORKERS)]
    time.sleep(0.3)
    asking = subprocess.Popen([exe, "start", database, runs])
    begun = time.time()
    while time.time() - begun < 400:
        time.sleep(rng.uniform(1, 3))
        assert all(p.poll() is None for p in going), "an instance stopped by itself"
        if len(pauses) < 12:
            at = time.time()
            left = store.lose()
            reached(left, lambda c: c.execute("update dovy_flow_pools set turns = turns where pool = ''"))
            pauses.append(time.time() - at)
            time.sleep(rng.uniform(1, 3))
            store.mend()
        if rng.random() < 0.5:
            i = rng.randrange(WORKERS)
            going[i].kill()
            going[i].wait()
            kills += 1
            going[i] = work()
        if asking.poll():
            print("starting the runs failed")
            break
        if os.environ.get("FLOW_TELL"):
            print(f"{time.time() - begun:.0f} s, asking {asking.poll()}, {len(pauses)} lost, {said[-200:]}", flush=True)
        if len(pauses) >= 6 and asking.poll() == 0:
            r = subprocess.run([exe, "check", database, runs], capture_output=True, text=True)
            said = (r.stdout + r.stderr).strip()
            if r.returncode == 0:
                code = 0
                break
    longest = ", ".join(f"{p:.1f}" for p in pauses)
    print(f"{said}; {len(pauses)} database machines killed, {kills} instances, writes again after {longest} s, {time.time() - begun:.0f} s, seed {seed}")
finally:
    for p in going:
        p.kill()
        p.wait()
    store.stop()
    if code == 0:
        shutil.rmtree(root, ignore_errors=True)
sys.exit(code)
