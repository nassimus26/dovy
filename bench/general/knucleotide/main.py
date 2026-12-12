# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# k-nucleotide in Python, written as main.dovy is, with a dict.

import sys


def count(seq, k):
    counts = {}
    mask = (1 << (2 * k)) - 1
    key = 0
    for i, c in enumerate(seq):
        key = ((key << 2) | c) & mask
        if i >= k - 1:
            counts[key] = counts.get(key, 0) + 1
    return counts


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    seq = []
    x = 1
    for _ in range(size):
        x = x * 48271 % 2147483647
        seq.append(x // 8 % 4)
    target = [2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3]
    for k in (1, 2, 3, 4, 6, 12, 18):
        counts = count(seq, k)
        best = max(counts.values())
        key = 0
        for j in range(k):
            key = (key << 2) | target[j]
        print(k, len(counts), best, counts.get(key, 0))


main()
