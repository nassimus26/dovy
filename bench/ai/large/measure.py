# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Runs a command and prints its output, then its wall time, user and
system CPU time, cores busy on average (CPU time / wall time), peak
resident memory and minor page faults, from `os.wait4`."""
import os
import subprocess
import sys
import time

started = time.perf_counter()
child = subprocess.Popen(sys.argv[1:])
_, status, usage = os.wait4(child.pid, 0)
wall = time.perf_counter() - started
cpu = usage.ru_utime + usage.ru_stime
print(f"wall_s {wall:.2f}")
print(f"user_s {usage.ru_utime:.2f}")
print(f"sys_s {usage.ru_stime:.2f}")
print(f"cores_busy {cpu / wall:.2f}")
print(f"peak_rss_mb {usage.ru_maxrss / 1024:.0f}")
print(f"minor_faults {usage.ru_minflt}")
sys.exit(os.waitstatus_to_exitcode(status))
