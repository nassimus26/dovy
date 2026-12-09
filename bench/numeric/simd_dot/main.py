# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The f32 dot product in Python, written as main.dovy is. Python has no
# 32-bit float: the array module stores f32, and each product is rounded
# to f32 through it, as main.dovy computes.

import array
import sys


def dot(a, b):
    acc = array.array("f", [0.0])
    for i in range(len(a)):
        acc[0] = acc[0] + a[i] * b[i]
    return acc[0]


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    a = array.array("f", [(i % 7) * 0.5 for i in range(n)])
    b = array.array("f", [(i % 5) * 0.25 for i in range(n)])
    total = 0.0
    for _ in range(200):
        total += dot(a, b)
    print(repr(total))


main()
