#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""One program that is not there for a while, and one that is told to stop.

    dovy build --release -o flow-check
    python3 flow_stop.py ./flow-check DATABASE SECOND [RUNS] [SECONDS]

Both databases are new and empty, such as SQLite files. First the only
program is
killed in the middle of its steps and stays away for SECONDS: the runs wait,
go on when it is back, and the dates of the schedule that passed are made
up for. Then, on the second, two programs with a lease of 30 s are asked to
stop in turn (SIGTERM) while they work: what one had goes on at once in the
other, not 30 s later.
"""

import os
import signal
import subprocess
import sys
import tempfile
import time

exe, database, second = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3]
runs = sys.argv[4] if len(sys.argv) > 4 else "40"
away = float(sys.argv[5]) if len(sys.argv) > 5 else 10
log = open(tempfile.gettempdir() + "/flow-stop.log", "ab")


def work(lease):
    return subprocess.Popen([exe, "work", database, str(lease)], stdout=log, stderr=log)


def check(limit):
    """Seconds until all of it is right."""
    begun = time.time()
    while True:
        r = subprocess.run([exe, "check", database, runs], capture_output=True, text=True)
        if r.returncode == 0:
            return time.time() - begun, r.stdout.strip()
        if time.time() - begun > limit:
            print(r.stdout + r.stderr)
            sys.exit(1)
        time.sleep(0.2)


going = []
try:
    subprocess.run([exe, "tables", database], check=True)
    going = [work(1000)]
    asking = subprocess.Popen([exe, "start", database, runs])
    time.sleep(1.5)
    going[0].send_signal(signal.SIGKILL)
    going[0].wait()
    asking.wait()
    assert asking.returncode == 0, "runs can be asked for while no program works on them"
    time.sleep(away)
    going = [work(1000)]
    took, said = check(120)
    print(f"away for {away:.0f} s, then {said}; {took:.1f} s after it was back")

    going[0].kill()
    going[0].wait()
    going = []

    database = second
    subprocess.run([exe, "tables", database], check=True)
    going = [work(30000), work(30000)]
    asking = subprocess.Popen([exe, "start", database, runs])
    begun, stops, longest = time.time(), 0, 0
    while asking.poll() is None or stops < 6:
        time.sleep(0.7)
        i = stops % 2
        at = time.time()
        going[i].send_signal(signal.SIGTERM)
        assert going[i].wait(20) == 0, "it did not end by itself"
        longest = max(longest, time.time() - at)
        going[i] = work(30000)
        stops += 1
    took, said = check(20)
    assert ", 0 of them lost" in said, said
    print(f"{stops} asked to stop, each ended within {longest:.1f} s; {said}; {time.time() - begun:.1f} s")
finally:
    for p in going:
        p.kill()
        p.wait()
