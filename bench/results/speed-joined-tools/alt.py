#!/usr/bin/env python3
"""Alternating rounds of several binaries: alt.py ROUNDS OUT.json name=path ..."""
import sys, time, subprocess, json, statistics as st
n, out = int(sys.argv[1]), sys.argv[2]
bins = [a.split("=", 1) for a in sys.argv[3:]]
for _, p in bins: subprocess.run([p], stdout=subprocess.DEVNULL)
s = {k: [] for k, _ in bins}
for _ in range(n):
    for k, p in bins:
        a = time.perf_counter(); subprocess.run([p], stdout=subprocess.DEVNULL, check=True); s[k].append(time.perf_counter() - a)
json.dump(s, open(out, "w"))
for k in s: print(f"{k:14} median {st.median(s[k])*1000:7.1f} ms  best {min(s[k])*1000:7.1f}  q1 {sorted(s[k])[n//4]*1000:7.1f}")
