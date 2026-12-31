#!/usr/bin/env python3
# times.py 'PROGRAM ARGUMENTS'..: wall and user time in ms of programs run in
# turn, R rounds on core CORE. C and Rust take their size as an argument; in
# Dovy's programs set `const SIZE` first.
import os, resource, subprocess, sys, time

rounds, core = int(os.environ.get("R", "31")), os.environ.get("CORE", "1")
wall, user = {}, {}
for _ in range(rounds):
    for x in sys.argv[1:]:
        before, start = resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime, time.perf_counter()
        subprocess.run(["taskset", "-c", core] + x.split(), stdout=subprocess.DEVNULL, check=True)
        wall.setdefault(x, []).append(time.perf_counter() - start)
        user.setdefault(x, []).append(resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime - before)
for x in wall:
    w, u = sorted(wall[x]), sorted(user[x])
    print(f"{x:40} wall: best {w[0]*1e3:.1f}, middle {w[len(w)//2]*1e3:.1f}; user: best {u[0]*1e3:.1f}, middle {u[len(u)//2]*1e3:.1f}")
