# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# y = a * x + y over a list of numbers, 200 times over, in Python. Its standard
# library has no vectors; its floats have 64 bits.

import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    xs = [i % 13 * 0.25 for i in range(n)]
    ys = [float(i % 7) for i in range(n)]
    for k in range(200):
        a = 0.5 if k % 2 == 0 else -0.5
        ys = [a * x + y for x, y in zip(xs, ys)]
    print(int(sum(ys)))


main()
