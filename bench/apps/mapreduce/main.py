# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# mapreduce in Python, written as main.dovy is: SIZE numbers split into
# four equal ranges, one worker each. A worker tests each of its numbers
# for primality by trial division and counts the primes per bucket in a
# hash map of its own; the main program merges the four maps. Python's
# threads share one interpreter lock, so the workers are processes
# (multiprocessing), as Python programs run CPU-bound work in parallel.

import sys
from multiprocessing import Pool

WORKERS = 4
BUCKETS = 5000


def is_prime(v):
    if v < 2:
        return False
    if v % 2 == 0:
        return v == 2
    d = 3
    while d * d <= v:
        if v % d == 0:
            return False
        d += 2
    return True


def work(bounds):
    lo, hi = bounds
    counts = {}
    for i in range(lo, hi):
        x = (i + 1) * 2654435761 % 4294967291
        if is_prime(x % 100000000):
            key = x % BUCKETS
            counts[key] = counts.get(key, 0) + 1
    return counts


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    ranges = [(w * size // WORKERS, (w + 1) * size // WORKERS) for w in range(WORKERS)]
    with Pool(WORKERS) as pool:
        parts = pool.map(work, ranges)
    merged = {}
    for part in parts:
        for key, n in part.items():
            merged[key] = merged.get(key, 0) + n
    primes = sum(merged.values())
    best = max(merged.values()) if merged else 0
    check = 0
    for key in sorted(merged):
        check = (check * 31 + key * merged[key]) % 1000000007
    print(len(merged), primes, best, check)


if __name__ == "__main__":
    main()
