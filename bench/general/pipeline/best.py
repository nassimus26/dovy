# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# pipeline in Python at its best: the same steps in one loop, without the calls
# of map, filter and reduce.

import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    xs = []
    for _ in range(size):
        x = x * 48271 % 2147483647
        xs.append(x % 100000)
    result = 0
    for rnd in range(1, 11):
        r = 0
        for x in xs:
            v = x * rnd + 1
            if v % 2 == 0:
                r = (r + v // 2) % 1000000007
        result = (result + r) % 1000000007
    print(result)


main()
