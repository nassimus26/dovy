# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The dot product of two vectors of signed bytes in Python, written as
# main.dovy is: the array module stores the bytes.

import array
import sys


def dot(a, b):
    total = 0
    for i in range(len(a)):
        total += a[i] * b[i]
    return total


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    a = array.array("b", [i % 251 - 125 for i in range(n)])
    b = array.array("b", [i % 241 - 120 for i in range(n)])
    total = 0
    for _ in range(1000):
        total += dot(a, b)
    print(total)


main()
