# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# matmul in Python at its best: a list for each row, and the rows of `b` added
# four at a time in one list comprehension.

import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 20
    a = [[float((i * n + j) % 7 + 1) for j in range(n)] for i in range(n)]
    b = [[float((i * n + j) % 5 - 1) for j in range(n)] for i in range(n)]
    c = []
    for row in a:
        out = [0.0] * n
        k = 0
        while k + 4 <= n:
            x0, x1, x2, x3 = row[k:k + 4]
            out = [o + x0 * b0 + x1 * b1 + x2 * b2 + x3 * b3
                   for o, b0, b1, b2, b3 in zip(out, b[k], b[k + 1], b[k + 2], b[k + 3])]
            k += 4
        while k < n:
            x = row[k]
            out = [o + x * y for o, y in zip(out, b[k])]
            k += 1
        c.append(out)
    total = 0.0
    for row in c:
        for v in row:
            total += v
    trace = 0.0
    for i in range(n):
        trace += c[i][i]
    print(int(total), int(trace))


main()
