# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# dispatch in Python at its best: a shape is a tuple, its kind before its
# numbers, and the kinds are told apart where the areas are added.

import sys

CIRCLE, SQUARE, RECT = range(3)


def total(shapes):
    s = 0.0
    for kind, a, b in shapes:
        if kind == CIRCLE:
            s += 3.141592653589793 * a * a
        elif kind == SQUARE:
            s += a * a
        else:
            s += a * b
    return s


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    shapes = []
    for _ in range(size):
        x = x * 48271 % 2147483647
        d = (x % 100) / 10.0
        shapes.append((x % 3, d, d / 2.0))
    s = 0.0
    for _ in range(10):
        s += total(shapes)
    print(repr(s))


main()
