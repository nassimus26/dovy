# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# pipeline in Python, written as main.dovy is, with map, filter and
# functools.reduce.

import sys
from functools import reduce


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    xs = []
    for _ in range(size):
        x = x * 48271 % 2147483647
        xs.append(x % 100000)
    result = 0
    for rnd in range(1, 11):
        r = reduce(lambda a, b: (a + b) % 1000000007,
                   map(lambda v: v // 2, filter(lambda v: v % 2 == 0, map(lambda v: v * rnd + 1, xs))), 0)
        result = (result + r) % 1000000007
    print(result)


main()
