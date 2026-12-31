# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Clamping a list of numbers between two bounds, 200 times over, in Python.
# Its standard library has no vectors; its floats have 64 bits.

import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    xs = [i % 23 - 11.0 for i in range(n)]
    total = 0.0
    for k in range(200):
        hi = 10.0 - k % 10
        lo = -hi
        xs = [lo if x < lo else hi if x > hi else x for x in xs]
        total += xs[k % n]
    print(f"{total:g}")
    print(f"{sum(xs):g}")


main()
