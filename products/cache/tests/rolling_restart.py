#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""A rolling restart of a three-node Dovy-Cache cluster under writes, as an
upgrade does it: each node in turn gets SIGTERM, hands the groups it leads
to the other nodes, stops, and starts again from its Raft logs, while a
redis-py cluster client keeps writing. Every write the client was told
succeeded must read back afterwards.

    pip install redis
    python3 products/cache/tests/rolling_restart.py --bin ./dovy-cache --fsync everysec

With --old-bin, the cluster starts on that build and each node comes back
on --bin: an upgrade from one release to the next, with nodes of both
releases in the cluster in between.

    python3 products/cache/tests/rolling_restart.py --old-bin ./dovy-cache-0.2.0 --bin ./dovy-cache

Exits with status 1 if an acknowledged write is missing.
"""

import argparse
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

from redis.cluster import ClusterNode, RedisCluster
from redis.exceptions import RedisError

ap = argparse.ArgumentParser()
ap.add_argument("--bin", default="dovy-cache")
ap.add_argument("--old-bin", default=None, help="the build the cluster starts on; nodes restart on --bin")
ap.add_argument("--fsync", default="everysec", choices=["always", "everysec", "no"])
ap.add_argument("--port", type=int, default=17300, help="client ports are PORT..PORT+2, cluster ports PORT+100..")
ap.add_argument("--rounds", type=int, default=1)
opts = ap.parse_args()

data = tempfile.mkdtemp(prefix="dovy-cache-roll-")
procs = {}


def start(i, binary=None):
    seeds = ",".join(f"127.0.0.1:{opts.port + 100 + j}" for j in range(3))
    cmd = [binary or opts.bin, "--port", str(opts.port + i), "--node-id", str(i + 1),
           "--cluster", f"127.0.0.1:{opts.port + 100 + i}", "--seeds", seeds, "--nodes", "3",
           "--dir", f"{data}/n{i}"]
    # 0.2.0 has no --appendfsync: it always syncs.
    if "0.2.0" not in (binary or opts.bin):
        cmd += ["--appendfsync", opts.fsync]
    procs[i] = subprocess.Popen(cmd, stdout=open(f"{data}/n{i}.log", "a"), stderr=subprocess.STDOUT)


def ready(i):
    r = subprocess.run(["redis-cli", "-p", str(opts.port + i), "cluster", "info"], capture_output=True, text=True)
    return "cluster_state:ok" in r.stdout


def wait_ready(i, limit=60):
    end = time.time() + limit
    while time.time() < end:
        if ready(i):
            return True
        time.sleep(0.1)
    return False


acked = {}
errors = [0]
stopping = threading.Event()


def writer():
    rc = RedisCluster(startup_nodes=[ClusterNode("127.0.0.1", opts.port + i) for i in range(3)])
    n = 0
    while not stopping.is_set():
        key = f"roll:{n}"
        try:
            if rc.set(key, str(n)):
                acked[key] = str(n)
        except RedisError:
            errors[0] += 1
            time.sleep(0.05)
        n += 1


try:
    for i in range(3):
        start(i, opts.old_bin)
    if not all(wait_ready(i, 120) for i in range(3)):
        sys.exit("the cluster did not start")
    t = threading.Thread(target=writer)
    t.start()
    time.sleep(2)
    for _ in range(opts.rounds):
        for i in range(3):
            began = time.time()
            procs[i].send_signal(signal.SIGTERM)
            procs[i].wait(timeout=30)
            stopped = time.time() - began
            start(i)
            if not wait_ready(i):
                sys.exit(f"node {i + 1} did not come back")
            # In the middle of an upgrade the releases serve side by side:
            # every write so far reads back through the mixed cluster.
            if opts.old_bin and i < 2:
                mixed = RedisCluster(startup_nodes=[ClusterNode("127.0.0.1", opts.port + i)])
                lost = [k for k, v in list(acked.items()) if mixed.get(k) != v.encode()]
                mixed.close()
                if lost:
                    sys.exit(f"{len(lost)} writes missing with {i + 1} of 3 nodes upgraded")
            print(f"node {i + 1}: stopped in {stopped:.1f} s, serving again after {time.time() - began:.1f} s; "
                  f"{len(acked)} writes acknowledged, {errors[0]} client errors", flush=True)
            time.sleep(2)
    stopping.set()
    t.join()
    rc = RedisCluster(startup_nodes=[ClusterNode("127.0.0.1", opts.port)])
    missing = [k for k, v in acked.items() if rc.get(k) != v.encode()]
    print(f"{len(acked)} writes acknowledged, {errors[0]} client errors, {len(missing)} missing")
    sys.exit(1 if missing else 0)
finally:
    stopping.set()
    for p in procs.values():
        if p.poll() is None:
            p.kill()
    if os.environ.get("KEEP") is None:
        shutil.rmtree(data, ignore_errors=True)
    else:
        print("logs in", data)
