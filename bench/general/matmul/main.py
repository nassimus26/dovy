# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# matmul in Python, written as main.dovy is, with three lists.

import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 20
    a = [float(i % 7 + 1) for i in range(n * n)]
    b = [float(i % 5 - 1) for i in range(n * n)]
    c = [0.0] * (n * n)
    for i in range(n):
        for k in range(n):
            x = a[i * n + k]
            for j in range(n):
                c[i * n + j] = c[i * n + j] + x * b[k * n + j]
    total = 0.0
    for v in c:
        total += v
    trace = 0.0
    for i in range(n):
        trace += c[i * n + i]
    print(int(total), int(trace))


main()
