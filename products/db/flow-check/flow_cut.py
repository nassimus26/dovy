#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Flows on several machines, one of them cut off now and then.

    dovy build --release -o flow-check
    sudo python3 flow_cut.py ./flow-check DATABASE [RUNS] [SEED] [SKEW]

Linux only. Each worker is in a network namespace of its own, a machine as
far as the network goes: a cut drops every packet both ways, with no word to
either side, for longer than the lease. The first one cut never comes back.
SKEW is by how many seconds the clocks of the others are wrong (with
`faketime`). DATABASE is a `postgres://` or `mysql://` one that answers on
10.77.0.1, or `dovydb`.
"""

import os
import random
import subprocess
import sys
import tempfile
import time

exe, database = os.path.abspath(sys.argv[1]), sys.argv[2]
runs = sys.argv[3] if len(sys.argv) > 3 else "200"
seed = int(sys.argv[4]) if len(sys.argv) > 4 else 1
skew = int(sys.argv[5]) if len(sys.argv) > 5 else 0
MACHINES = 4
rng = random.Random(seed)
log = open(f"{tempfile.gettempdir()}/flow-cut.log", "wb")


def sh(line, check=True):
    subprocess.run(line, shell=True, check=check, stderr=None if check else subprocess.DEVNULL)


def at(i, line):
    sh(f"ip netns exec flow{i} {line}")


def clean():
    for i in range(MACHINES):
        sh(f"ip link del flowv{i}", False)
        sh(f"ip netns del flow{i}", False)
    sh("ip link del flowbr", False)


going, cut = [], {}
code = 1
clean()
try:
    sh("ip link add flowbr type bridge && ip addr add 10.77.0.1/24 dev flowbr && ip link set flowbr up")
    for i in range(MACHINES):
        sh(f"ip netns add flow{i} && ip link add flowv{i} type veth peer name eth0 netns flow{i} && ip link set flowv{i} master flowbr up")
        at(i, f"ip addr add 10.77.0.1{i}/24 dev eth0")
        at(i, "ip link set eth0 up")
        at(i, "ip link set lo up")
    if database == "dovydb":
        folder = tempfile.mkdtemp(prefix="flow-cut") + "/db"
        server = subprocess.Popen([exe, "serve", folder, "5533", "10.77.0.1"], stdout=subprocess.PIPE)
        going.append(server)
        assert server.stdout.readline() == b"ready\n", "Dovy-DB did not start"
        database = "postgres://dovy@10.77.0.1:5533/dovy?sslmode=disable"
    subprocess.run([exe, "tables", database], check=True)
    for i in range(MACHINES):
        wrong = ["faketime", "-f", f"{rng.choice([-1, 1]) * skew:+d}s"] if skew and i else []
        going.append(subprocess.Popen(["ip", "netns", "exec", f"flow{i}", *wrong, exe, "work", database], stdout=log, stderr=log))
    time.sleep(0.5)
    subprocess.run([exe, "start", database, runs], check=True)
    begun = time.time()
    cuts, said = 0, ""
    while time.time() - begun < 100:
        time.sleep(rng.uniform(0.2, 0.8))
        now = time.time()
        for i in [i for i, until in cut.items() if until < now]:
            at(i, "iptables -F")
            del cut[i]
        if len(cut) < 2:
            i = rng.choice([i for i in range(MACHINES) if i not in cut])
            at(i, "iptables -A INPUT -j DROP")
            at(i, "iptables -A OUTPUT -j DROP")
            cut[i] = now + (rng.uniform(1.5, 6) if cuts else 1000)
            cuts += 1
        r = subprocess.run([exe, "check", database, runs], capture_output=True, text=True)
        said = (r.stdout + r.stderr).strip()
        if r.returncode == 0:
            code = 0
            break
    print(f"{said}; {cuts} machines cut off, clocks wrong by {skew} s, {time.time() - begun:.0f} s, seed {seed}")
finally:
    for i in range(MACHINES):
        sh(f"kill -9 $(ip netns pids flow{i})", False)
    for p in going:
        p.kill()
        p.wait()
    clean()
sys.exit(code)
