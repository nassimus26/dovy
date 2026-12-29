#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Rolling upgrade of a Dovy-DB cluster under load (db/docs/testing.md).

Three nodes in processes of their own (db/stress/upgrade-node), every
range on all three. Writers move money between accounts and append to a
ledger over the PostgreSQL wire protocol, each to a random live node,
while the nodes are replaced one at a time by the other build on the same
data directory and address: first from OLD to NEW, then back to OLD when
--and-back is given. After each swap the cluster must serve, and a table
made, changed and filled on different nodes must be the same on all of
them. At the end every acknowledged ledger row must be on every node and the total of
the accounts unchanged.

    python3 db/stress/rolling_upgrade.py --old /tmp/node-0.2.0 --new /tmp/node-new
"""

import argparse
import os
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

import psycopg2

ACCOUNTS = 60
START = 1000
BASE_PORT = 47100
PG_BASE = 47200


def connect(i, timeout=5):
    return psycopg2.connect(host="127.0.0.1", port=PG_BASE + i, user="dovy", dbname="dovy", connect_timeout=timeout)


class Node:
    def __init__(self, i, n, root):
        self.i = i
        self.n = n
        self.dir = os.path.join(root, f"node-{i}")
        self.proc = None
        self.binary = None
        self.log = os.path.join(root, f"node-{i}.log")

    def start(self, binary, seeds):
        self.binary = binary
        out = open(self.log, "a")
        out.write(f"--- start with {binary}\n")
        out.flush()
        self.proc = subprocess.Popen(
            [binary, str(self.i), self.dir, str(BASE_PORT + self.i - 1), str(PG_BASE + self.i), seeds or "-", str(self.n)],
            stdout=out, stderr=subprocess.STDOUT)

    def stop(self):
        if self.proc and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        self.proc = None

    def up(self):
        return self.proc is not None and self.proc.poll() is None


def wait_serving(i, limit=120, query="select count(*) from accounts"):
    end = time.time() + limit
    while time.time() < end:
        try:
            c = connect(i, 2)
            c.autocommit = True
            cur = c.cursor()
            cur.execute(query)
            cur.fetchone()
            c.close()
            return True
        except Exception:
            time.sleep(0.5)
    return False


class Load:
    def __init__(self, nodes, writers):
        self.nodes = nodes
        self.writers = writers
        self.stop = threading.Event()
        self.lock = threading.Lock()
        self.acked = []
        self.errors = 0
        self.commits = 0
        self.serial = 0

    def next_id(self):
        with self.lock:
            self.serial += 1
            return self.serial

    def run(self, w):
        rnd = random.Random(w)
        conn = None
        while not self.stop.is_set():
            live = [n.i for n in self.nodes if n.up()]
            if not live:
                time.sleep(0.2)
                continue
            target = rnd.choice(live)
            try:
                if conn is None:
                    conn = connect(target, 3)
                cur = conn.cursor()
                a, b = rnd.sample(range(ACCOUNTS), 2)
                amount = rnd.randint(1, 20)
                lid = self.next_id()
                cur.execute("update accounts set balance = balance - %s where id = %s", (amount, a))
                cur.execute("update accounts set balance = balance + %s where id = %s", (amount, b))
                cur.execute("insert into ledger (id, src, dst, amount) values (%s, %s, %s, %s)", (lid, a, b, amount))
                conn.commit()
                with self.lock:
                    self.acked.append(lid)
                    self.commits += 1
            except Exception:
                with self.lock:
                    self.errors += 1
                try:
                    if conn is not None:
                        conn.close()
                except Exception:
                    pass
                conn = None
                time.sleep(0.05)
        if conn is not None:
            conn.close()

    def start(self):
        self.threads = [threading.Thread(target=self.run, args=(w,)) for w in range(self.writers)]
        for t in self.threads:
            t.start()

    def finish(self):
        self.stop.set()
        for t in self.threads:
            t.join()


def again(i, sql, limit=30):
    """Run `sql` on node i, once more after a conflict; its rows."""
    end = time.time() + limit
    while True:
        try:
            c = connect(i)
            c.autocommit = True
            cur = c.cursor()
            cur.execute(sql)
            rows = cur.fetchall() if cur.description else None
            c.close()
            return rows
        except (psycopg2.OperationalError, psycopg2.errors.SerializationFailure):
            if time.time() > end:
                raise
            time.sleep(0.2)


def catalog(nodes, turn, log):
    """Tables made on each node, changed on the next and read on all."""
    ids = [n.i for n in nodes]
    for k, a in enumerate(ids):
        b, c = ids[(k + 1) % 3], ids[(k + 2) % 3]
        t = f"t{turn}_{a}"
        again(a, f"create table {t} (id int primary key, v int)")
        again(b, f"insert into {t} values (1, 1), (2, 2)")
        again(c, f"alter table {t} add column w int default 7")
        again(a, f"create index {t}_v on {t} (v)")
        again(b, f"insert into {t} values (3, 3, 3)")
        for i in ids:
            rows = again(i, f"select v, w from {t} order by id")
            if rows != [(1, 7), (2, 7), (3, 3)] or again(i, f"select id from {t} where v = 3") != [(3,)]:
                log(f"node {i}: table {t} is {rows}")
                return False
        again(c, f"drop table {t}")
        for i in ids:
            try:
                again(i, f"select * from {t}")
                log(f"node {i}: table {t} is still there")
                return False
            except psycopg2.errors.UndefinedTable:
                pass
    return True


def check(nodes, acked, log):
    ok = True
    for n in nodes:
        c = connect(n.i)
        c.autocommit = True
        cur = c.cursor()
        cur.execute("select sum(balance), count(*) from accounts")
        total, count = cur.fetchone()
        cur.execute("select id from ledger")
        ids = {r[0] for r in cur.fetchall()}
        missing = [x for x in acked if x not in ids]
        log(f"node {n.i} ({os.path.basename(n.binary)}): {count} accounts, total {total}, ledger {len(ids)} rows, acknowledged missing {len(missing)}")
        if total != ACCOUNTS * START or count != ACCOUNTS or missing:
            ok = False
        c.close()
    return ok


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--old", required=True)
    ap.add_argument("--new", required=True)
    ap.add_argument("--writers", type=int, default=8)
    ap.add_argument("--settle", type=float, default=20, help="seconds of load between swaps")
    ap.add_argument("--and-back", action="store_true")
    ap.add_argument("--keep", action="store_true")
    a = ap.parse_args()
    root = tempfile.mkdtemp(prefix="dovydb-upgrade-")
    lines = []

    def log(s):
        line = f"[{time.strftime('%H:%M:%S')}] {s}"
        print(line, flush=True)
        lines.append(line)

    nodes = [Node(i, 3, root) for i in (1, 2, 3)]
    seeds = f"127.0.0.1:{BASE_PORT}"
    nodes[0].start(a.old, None)
    time.sleep(1)
    nodes[1].start(a.old, seeds)
    nodes[2].start(a.old, seeds)
    if not all(wait_serving(n.i, query="select 1") for n in nodes):
        log("the old cluster did not start")
        return 1
    c = connect(1)
    c.autocommit = True
    cur = c.cursor()
    cur.execute("create table accounts (id int primary key, balance int)")
    cur.execute("create table ledger (id int primary key, src int, dst int, amount int)")
    for i in range(ACCOUNTS):
        cur.execute("insert into accounts values (%s, %s)", (i, START))
    c.close()
    log(f"old cluster up ({a.old}), {ACCOUNTS} accounts")
    load = Load(nodes, a.writers)
    load.start()
    time.sleep(a.settle)
    rounds = [(a.new, "upgrade")] + ([(a.old, "downgrade")] if a.and_back else [])
    ok = True
    turn = 0
    for binary, what in rounds:
        for n in nodes:
            before = load.commits
            n.stop()
            log(f"{what}: node {n.i} stopped")
            time.sleep(2)
            others = ",".join(f"127.0.0.1:{BASE_PORT + m.i - 1}" for m in nodes if m.up())
            n.start(binary, others)
            if not wait_serving(n.i):
                log(f"{what}: node {n.i} did not serve again on {binary}")
                ok = False
                break
            time.sleep(a.settle)
            turn += 1
            if not catalog(nodes, turn, log):
                ok = False
            log(f"{what}: node {n.i} back on {os.path.basename(binary)}; {load.commits - before} commits meanwhile, {load.errors} failed attempts so far")
            if load.commits == before:
                log(f"{what}: no commit went through while node {n.i} was swapped")
                ok = False
        if not ok:
            break
    load.finish()
    time.sleep(3)
    log(f"load: {load.commits} acknowledged transactions, {load.errors} failed attempts (retried)")
    ok = check(nodes, load.acked, log) and ok
    for n in nodes:
        n.stop()
    log("PASS" if ok else "FAIL")
    if not a.keep:
        shutil.rmtree(root, ignore_errors=True)
    else:
        log(f"data and logs kept in {root}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
