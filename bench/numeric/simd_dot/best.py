# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# simd-dot in Python at its best: `math.sumprod`, the standard library's product of
# two lists.

import math
import sys


def dot(a, b):
    return math.sumprod(a, b)


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    a = [(i % 7) * 0.5 for i in range(n)]
    b = [(i % 5) * 0.25 for i in range(n)]
    total = 0.0
    for _ in range(200):
        total += dot(a, b)
    print(repr(total))


main()
