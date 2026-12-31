# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# spectral-norm in Python at its best: each row in one loop over the numbers,
# without a function call for each.

import math
import sys


def times(v, out):
    n = len(v)
    for i in range(n):
        s = 0.0
        d = i
        for x in v:
            s += x / (d * (d + 1) // 2 + i + 1)
            d += 1
        out[i] = s


def times_transposed(v, out):
    n = len(v)
    for i in range(n):
        s = 0.0
        d = i
        for x in v:
            s += x / (d * (d + 1) // 2 + d - i + 1)
            d += 1
        out[i] = s


def times_ata(v, out, tmp):
    times(v, tmp)
    times_transposed(tmp, out)


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 100
    u, v, tmp = [1.0] * n, [0.0] * n, [0.0] * n
    for _ in range(10):
        times_ata(u, v, tmp)
        times_ata(v, u, tmp)
    vbv = vv = 0.0
    for i in range(n):
        vbv += u[i] * v[i]
        vv += v[i] * v[i]
    print(repr(math.sqrt(vbv / vv)))


main()
