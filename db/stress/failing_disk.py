#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""A server whose disk returns errors.

    python3 failing_disk.py DOVY_DB NODE [--fault sync|write|both] [--single]

Three nodes (or, with --single, one server without a cluster) run as
processes while clients write. From some moment on, every flush, or every
write of a file, of node NODE (from 0; 0 leads the first range) fails with
EIO, by strace. The server must end itself with a message, the others must
go on, and once it is started again on a healthy disk every node must hold
every row that was acknowledged.
"""
import argparse, os, shutil, socket, subprocess, tempfile, threading, time
import psycopg

ap = argparse.ArgumentParser()
ap.add_argument("binary")
ap.add_argument("node", type=int)
ap.add_argument("--fault", default="sync", choices=["sync", "write", "both"])
ap.add_argument("--single", action="store_true")
a = ap.parse_args()
count = 1 if a.single else 3
root = tempfile.mkdtemp(prefix="failing-")


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


serve, inner = [port() for _ in range(count)], [port() for _ in range(count)]


def start(i):
    cmd = [a.binary, "--data", f"{root}/{i}", "--listen", f"127.0.0.1:{serve[i]}"]
    if not a.single:
        cmd += ["--node-id", str(i + 1), "--cluster", f"127.0.0.1:{inner[i]}", "--nodes", "3"]
        # Every node but itself: one started again asks those that are up.
        cmd += ["--seeds", ",".join(f"127.0.0.1:{p}" for j, p in enumerate(inner) if j != i)] if i or again else []
    return subprocess.Popen(cmd, stdout=open(f"{root}/{i}.log", "a"), stderr=subprocess.STDOUT)


def connect(i):
    return psycopg.connect(host="127.0.0.1", port=serve[i], user="dovy", dbname="dovy", autocommit=True, connect_timeout=3)


again = False
procs = []
for i in range(count):
    procs.append(start(i))
    time.sleep(1)
time.sleep(4 if count > 1 else 0)
with connect(0) as c:
    c.execute("create table t (n bigint primary key, v text)")
acked, stop = set(), threading.Event()


def write(k):
    n, c = k, None
    while not stop.is_set():
        try:
            if c is None:
                c = connect((k + n // 30) % count)
                c.execute("set statement_timeout = '3s'")
            c.execute("insert into t values (%s, %s)", (n, "x" * 500))
            acked.add(n)
        except psycopg.Error:
            if c is not None:
                c.close()
            c = None
            time.sleep(0.1)
        n += 30


threads = [threading.Thread(target=write, args=(k,), daemon=True) for k in range(6)]
for t in threads:
    t.start()
time.sleep(3)
problems = []
before = len(acked)
calls = {"sync": "fsync,fdatasync", "write": "pwrite64", "both": "fsync,fdatasync,pwrite64"}[a.fault]
victim = procs[a.node]
tracer = subprocess.Popen(["strace", "-f", "-p", str(victim.pid), "-o", "/dev/null", "-e", f"trace={calls}", "-e", f"inject={calls}:error=EIO"],
                          stderr=subprocess.DEVNULL)
began = time.time()
try:
    code = victim.wait(20)
    print(f"node {a.node} ended after {time.time() - began:.1f} s with {code}")
    if code == 0:
        problems.append("it ended as if all was well")
except subprocess.TimeoutExpired:
    problems.append("the server with the failing disk still runs after 20 s")
    victim.kill()
    victim.wait()
tracer.kill()
tracer.wait()
time.sleep(5)
print(f"{before} rows acknowledged before, {len(acked) - before} since")
if count > 1:
    now = len(acked)
    time.sleep(2)
    if len(acked) == now:
        problems.append("the other nodes do not go on")
again = True
procs[a.node] = start(a.node)
for i in range(count):
    began = time.time()
    while True:
        try:
            with connect(i) as c:
                c.execute("select 1 from t where n = %s", (min(acked),))
            break
        except psycopg.Error as e:
            if time.time() - began > 40:
                problems.append(f"node {i} does not serve: {e}")
                break
            time.sleep(0.2)
time.sleep(1)
stop.set()
for t in threads:
    t.join(15)
for i in range(count):
    if not problems:
        with connect(i) as c:
            lost = acked - {r[0] for r in c.execute("select n from t")}
        if lost:
            problems.append(f"node {i} lacks {len(lost)} acknowledged rows")
for p in procs:
    p.kill()
    p.wait()
with open(f"{root}/{a.node}.log") as f:
    print("".join(line for line in f if "disk" in line or "failed" in line or "cannot" in line).strip()[:600])
print("FAIL: " + "; ".join(problems) + f"; logs in {root}" if problems else "PASS")
if not problems:
    shutil.rmtree(root)
raise SystemExit(1 if problems else 0)
