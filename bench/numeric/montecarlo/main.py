# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# montecarlo in Python, the loop of main.dovy.

import math
import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    inside = under = 0
    distance = 0.0
    for _ in range(size):
        x = x * 48271 % 2147483647
        u = x / 2147483647.0
        x = x * 48271 % 2147483647
        v = x / 2147483647.0
        d2 = u * u + v * v
        if d2 < 1.0:
            inside += 1
            distance += math.sqrt(d2)
        if v < u * u:
            under += 1
    pi = 4.0 * inside / size
    print(inside, repr(pi), repr(distance), under)


main()
