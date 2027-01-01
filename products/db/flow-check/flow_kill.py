#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Flows on a real database while their workers are killed.

    dovy build --release -o flow-check
    python3 flow_kill.py ./flow-check DATABASE [RUNS] [WORKERS] [SEED]

DATABASE is an empty `postgres://...` or `mysql://...` database, a new
SQLite file, or `dovydb`, which serves one from a temporary directory and
kills it now and then too.
"""

import os
import random
import signal
import socket
import subprocess
import sys
import tempfile
import time

exe, database = sys.argv[1], sys.argv[2]
runs = sys.argv[3] if len(sys.argv) > 3 else "100"
workers = int(sys.argv[4]) if len(sys.argv) > 4 else 3
seed = int(sys.argv[5]) if len(sys.argv) > 5 else 1
rng = random.Random(seed)
kills = served = 0
server = None


def serve():
    p = subprocess.Popen([exe, "serve", folder, port], stdout=subprocess.PIPE)
    assert p.stdout.readline() == b"ready\n", "Dovy-DB did not start"
    return p


if database == "dovydb":
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = str(s.getsockname()[1])
    folder = tempfile.mkdtemp(prefix="flow-check") + "/db"
    server = serve()
    database = f"postgres://dovy@127.0.0.1:{port}/dovy?sslmode=disable"

log = open(tempfile.gettempdir() + "/flow-check.log", "ab")


def work():
    return subprocess.Popen([exe, "work", database], stdout=log, stderr=log)


going = []
code = 1
try:
    subprocess.run([exe, "tables", database], check=True)
    going = [work() for _ in range(workers)]
    time.sleep(0.3)
    subprocess.run([exe, "start", database, runs], check=True)
    begun = time.time()
    said = ""
    while time.time() - begun < 300:
        time.sleep(rng.uniform(0.05, 0.6))
        for i, p in enumerate(going):
            if p.poll() is not None:
                print("a worker stopped by itself:", p.returncode)
                sys.exit(1)
        victim = rng.randrange(workers)
        going[victim].send_signal(signal.SIGKILL)
        going[victim].wait()
        kills += 1
        if server and rng.random() < 0.3:
            server.kill()
            server.wait()
            server = serve()
            served += 1
        going[victim] = work()
        if kills % 5 == 0:
            r = subprocess.run([exe, "check", database, runs], capture_output=True, text=True)
            said = (r.stdout + r.stderr).strip()
            if r.returncode == 0:
                code = 0
                break
    print(f"{said}; {kills} workers killed, {served} databases, {time.time() - begun:.0f} s, seed {seed}")
finally:
    for p in going + ([server] if server else []):
        p.kill()
        p.wait()
sys.exit(code)
