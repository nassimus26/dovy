# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# stencil in Python, written as main.dovy is, with two lists of rows.

import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 20
    grid = [[float((i * 31 + j * 17) % 10) for j in range(n)] for i in range(n)]
    nxt = [[0.0] * n for _ in range(n)]
    for _ in range(20):
        for i in range(1, n - 1):
            for j in range(1, n - 1):
                nxt[i][j] = (grid[i - 1][j] + grid[i + 1][j] + grid[i][j - 1] + grid[i][j + 1] + grid[i][j]) * 0.2
        grid, nxt = nxt, grid
    total = 0.0
    for row in grid:
        for v in row:
            total += v
    print(repr(total))
    print(repr(grid[n // 2][n // 2]))


main()
