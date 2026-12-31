# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The sum of a list of whole numbers, 500 times over, in Python: the built-in
# `sum`.

import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    xs = [i % 1000 - 500 for i in range(n)]
    total = 0
    for k in range(500):
        total += sum(xs) + k
    print(total)


main()
