# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# binary-trees in Python at its best: a node is a tuple of its two children, a
# leaf one of its depth, made anew each time.

import sys


def make(depth):
    if depth == 0:
        return (depth,)
    depth -= 1
    return (make(depth), make(depth))


def check(node):
    if len(node) == 1:
        return 1
    left, right = node
    return 1 + check(left) + check(right)


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 10
    max_depth = max(size, 6)
    print(f"stretch tree of depth {max_depth + 1}\t check: {check(make(max_depth + 1))}")
    long_lived = make(max_depth)
    for depth in range(4, max_depth + 1, 2):
        iterations = 1 << (max_depth - depth + 4)
        total = 0
        for _ in range(iterations):
            total += check(make(depth))
        print(f"{iterations}\t trees of depth {depth}\t check: {total}")
    print(f"long lived tree of depth {max_depth}\t check: {check(long_lived)}")


main()
