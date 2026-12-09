# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# dispatch in Python, written as main.dovy is: classes with one method.

import sys


class Circle:
    __slots__ = ("r",)

    def __init__(self, r):
        self.r = r

    def area(self):
        return 3.141592653589793 * self.r * self.r


class Square:
    __slots__ = ("side",)

    def __init__(self, side):
        self.side = side

    def area(self):
        return self.side * self.side


class Rect:
    __slots__ = ("w", "h")

    def __init__(self, w, h):
        self.w, self.h = w, h

    def area(self):
        return self.w * self.h


def total(shapes):
    s = 0.0
    for shape in shapes:
        s += shape.area()
    return s


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    shapes = []
    for _ in range(size):
        x = x * 48271 % 2147483647
        d = (x % 100) / 10.0
        k = x % 3
        shapes.append(Circle(d) if k == 0 else Square(d) if k == 1 else Rect(d, d / 2.0))
    s = 0.0
    for _ in range(10):
        s += total(shapes)
    print(repr(s))


main()
