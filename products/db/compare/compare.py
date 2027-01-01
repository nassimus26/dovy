#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compares two files of answers, line by line, and prints what differs.

    compare.py <questions> <reference answers> <Dovy-DB's answers>

Answers are the same when their text is, or when each number is within
2e-6 of the reference for full text (PostgreSQL's ranks have six decimals)
and within 1e-7 for geometry (of 1, for smaller numbers). Areas on the
sphere are also checked against Girard's theorem, which shares nothing with
either program's formula. Exits with 1 when an answer differs.
"""
import collections
import math
import re
import sys


def lines(path):
    with open(path, encoding="utf-8") as f:
        return f.read().split("\n")[:-1]


def same(want, got, geometry):
    if want == got:
        return True
    a, b = want.split("|"), got.split("|")
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if x == y:
            continue
        try:
            x, y = float(x), float(y)
        except ValueError:
            return False
        if not abs(x - y) <= (1e-7 * max(1.0, abs(x)) if geometry else 2e-6 * abs(x)):
            return False
    return True


def girard(question):
    """The area of a triangle on the sphere, from its angles."""
    ring = re.search(r"\(\((.*?)\)\)", question)[1].split(",")[:3]

    def vector(text):
        x, y = (math.radians(float(v)) for v in text.split())
        return (math.cos(y) * math.cos(x), math.cos(y) * math.sin(x), math.sin(y))

    def dot(a, b):
        return sum(x * y for x, y in zip(a, b))

    def angle(p, a, b):
        u = [x - dot(a, p) * y for x, y in zip(a, p)]
        w = [x - dot(b, p) * y for x, y in zip(b, p)]
        return math.acos(dot(u, w) / math.sqrt(dot(u, u) * dot(w, w)))

    a, b, c = (vector(t) for t in ring)
    return (angle(a, b, c) + angle(b, c, a) + angle(c, a, b) - math.pi) * 6371008.8**2


def main():
    questions, reference, ours = (lines(p) for p in sys.argv[1:4])
    if not len(questions) == len(reference) == len(ours):
        sys.exit(f"{len(questions)} questions, {len(reference)} and {len(ours)} answers: they do not line up")
    kinds = collections.Counter()
    areas = [0, 0.0, 0.0]
    for q, want, got in zip(questions, reference, ours):
        geometry = "::geo" in q
        if q.startswith("select st_area(") and "geography" in q:
            true = girard(q)
            areas[0] += 1
            areas[1] = max(areas[1], abs(float(want) / true - 1))
            areas[2] = max(areas[2], abs(float(got) / true - 1))
        if same(want, got, geometry):
            continue
        kind = re.sub(r"'[^']*'", "", q)[:60]
        kinds[kind] += 1
        if kinds[kind] <= 6:
            print(f"{q[:400]}\n  reference {want[:300]}\n  Dovy-DB   {got[:300]}")
    differ = sum(kinds.values())
    print(f"{len(questions) - differ} of {len(questions)} the same")
    for kind, n in kinds.most_common():
        print(f"{n:6} differ: {kind}")
    if areas[0]:
        print(f"{areas[0]} areas on the sphere, furthest from Girard's theorem: "
              f"reference {areas[1]:.1e}, Dovy-DB {areas[2]:.1e}")
    sys.exit(1 if differ else 0)


main()
