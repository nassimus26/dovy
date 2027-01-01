#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""A limit on MySQL, whose transactions see what was there at their first read.

    dovy build --release -o flow-check
    python3 flow_limits.py ./flow-check HOST PORT USER

A program takes a step under one limit, then waits for the row of another
limit of 5, while five steps begin under it elsewhere. It must not take the
sixth. Makes a database `flow_limits` anew. Needs PyMySQL.
"""

import subprocess
import sys
import time

import pymysql

exe, host, port, user = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
name = "flow_limits"
url = f"mysql://{user}@{host}:{port}/{name}?ssl-mode=DISABLED"


def connected(**more):
    c = pymysql.connect(host=host, port=port, user=user, **more)
    return c, c.cursor()


def work():
    return subprocess.Popen([exe, "work", url], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


_, root = connected(autocommit=True)
root.execute(f"drop database if exists {name}")
root.execute(f"create database {name}")
subprocess.run([exe, "tables", url], check=True)
p = work()
try:
    time.sleep(0.5)
    subprocess.run([exe, "start", url, "1"], check=True)
    for _ in range(60):
        time.sleep(0.3)
        if subprocess.run([exe, "check", url, "1"], capture_output=True).returncode == 0:
            break
    p.kill()
    p.wait()
    time.sleep(0.3)
    # A step of each limit is ready once more.
    _, now = connected(database=name, autocommit=True)
    now.execute("delete from dovy_flow_steps where run like 'ticks%'")
    now.execute("delete from dovy_flow_runs where flow = 'ticks'")
    now.execute("update dovy_flow_runs set state = 'running' where id = 'load#0' or flow = 'events'")
    now.execute("update dovy_flow_steps set state = 'ready', due = 1 where flow = 'events'")
    now.execute("update dovy_flow_steps set state = 'ready', due = 2 where run = 'load#0' and step = 'saved' and item = 0")
    other, held = connected(database=name)
    held.execute("update dovy_flow_pools set turns = turns + 1 where pool = 'old server'")
    p = work()
    time.sleep(1.5)
    far = int(time.time() * 1000) + 10**7
    for i in range(5):
        held.execute("insert into dovy_flow_steps (run, step, item, flow, version, state, pool, attempt, fence, worker, due, error, started, ended) values ('x', 'saved', %s, 'load', 0, 'running', 'old server', 1, 1, 'other', %s, '', 1, 0)", (i, far))
    other.commit()
    time.sleep(1.5)
    now.execute("select state from dovy_flow_steps where run = 'load#0' and step = 'saved' and item = 0")
    state = now.fetchone()[0]
    print(f"five run elsewhere; the sixth is {state}")
    sys.exit(state != "ready")
finally:
    p.kill()
    p.wait()
