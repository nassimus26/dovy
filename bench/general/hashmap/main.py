# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# hashmap in Python, written as main.dovy is, with a dict.

import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    rng = size // 2 + 1
    counts = {}
    x = 1
    for _ in range(size):
        x = x * 48271 % 2147483647
        k = x % rng
        counts[k] = counts.get(k, 0) + 1
    hits = total = 0
    for k in range(rng):
        c = counts.get(k)
        if c is not None:
            hits += 1
            total += c * k % 1000
    print(len(counts), hits, total)


main()
