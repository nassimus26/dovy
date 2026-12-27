# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes prove.txt: queries for the proof procedure of spec 32.9, with
their answers. Both compilers are tested against that file. The procedure
is written here a third time, from the chapter and with Python's exact
integers, so that neither compiler is only compared with itself.

    python3 tests/facts/prove.py > tests/facts/prove.txt

A form is ("le", k, {place: coefficient}), ("and", parts) or ("or", parts).
"""

import random
from math import gcd

PLACES, CASES, LINES = 12, 8, 64


def line(k, terms):
    return ("le", k, tuple(sorted((p, c) for p, c in terms.items() if c)))


def bounded(f):
    if f[0] == "le":
        return abs(f[1]) < 2**100 and all(abs(c) < 2**31 for _, c in f[2])
    return all(map(bounded, f[1]))


def norm_line(f):
    g = gcd(*(c for _, c in f[2])) if f[2] else 1
    return ("le", f[1] // g, tuple((p, c // g) for p, c in f[2]))


TRUE = ("and", ())


def norm(f, drop):
    if f[0] == "le":
        n = norm_line(f)
        return TRUE if (not n[2] and n[1] >= 0) or (drop and not bounded(n)) else n
    parts = []
    for p in f[1]:
        q = norm(p, drop)
        parts.extend(q[1] if q[0] == f[0] else [q])
    return parts[0] if len(parts) == 1 else (f[0], tuple(parts))


def contrary(f):
    if f[0] == "le":
        return ("le", -f[1] - 1, tuple((p, -c) for p, c in f[2]))
    return ("or" if f[0] == "and" else "and", tuple(map(contrary, f[1])))


def cases(f):
    if f[0] == "le":
        return 1
    n = 1 if f[0] == "and" else 0
    for p in f[1]:
        n = n * cases(p) if f[0] == "and" else n + cases(p)
    return n


def lines(f):
    return [f] if f[0] == "le" else [x for p in f[1] for x in lines(p)]


def names(f):
    return {p for x in lines(f) for p, _ in x[2]}


def hold(held, f, why):
    n = norm_line(f)
    if (not n[2] and n[1] >= 0) or not bounded(n):
        return
    if n[2] not in held or n[1] < held[n[2]][0]:
        held[n[2]] = (n[1], why)


def close_leaf(held):
    """The facts of a contradiction, or the limit met, or ""."""
    while True:
        if () in held:
            return held[()][1]
        if not held:
            return ""
        top = max(p for left in held for p, _ in left)
        out, up, down = {}, [], []
        for left, (k, why) in held.items():
            c = dict(left).get(top, 0)
            if c == 0:
                out[left] = (k, why)
            else:
                (up if c > 0 else down).append((left, k, why, abs(c)))
        for a, ka, wa, ca in up:
            for b, kb, wb, cb in down:
                g = gcd(ca, cb)
                sums = {}
                for left, by in ((a, cb // g), (b, ca // g)):
                    for p, c in left:
                        sums[p] = sums.get(p, 0) + c * by
                hold(out, line(ka * (cb // g) + kb * (ca // g), sums), wa | wb)
        if () not in out and len(out) > LINES:
            return "inequalities"
        held = out


def close(todo, held):
    todo, held = list(todo), dict(held)
    while todo:
        f, why = todo.pop(0)
        if f[0] == "le":
            hold(held, f, why)
        elif f[0] == "and":
            todo = [(p, why) for p in f[1]] + todo
        else:
            used = set(why)
            for p in f[1]:
                r = close([(p, why)] + todo, held)
                if isinstance(r, str):
                    return r
                used |= r
            return used
    return close_leaf(held)


class Known:
    def __init__(self):
        self.facts = []

    def add(self, f):
        f = norm(f, True)
        for p in f[1] if f[0] == "and" else [f]:
            for i, old in enumerate(self.facts):
                if p[0] == old[0] == "le" and p[2] == old[2]:
                    if p[1] < old[1]:
                        self.facts[i] = p
                    break
            else:
                self.facts.append(p)

    def prove(self, goal):
        g = norm(goal, False)
        used = set()
        for p in g[1] if g[0] == "and" else [g]:
            r = self.part(p)
            if isinstance(r, str):
                return ("not " + r).strip()
            used |= r
        return " ".join(["proved", *map(str, sorted(used))])

    def part(self, g):
        if not bounded(g):
            return "numbers"
        for i, f in enumerate(self.facts):
            if f == g or (f[0] == g[0] == "le" and f[2] == g[2] and f[1] <= g[1]):
                return {i}
        against = norm(contrary(g), False)
        if not bounded(against):
            return "numbers"
        split, places, size = cases(against), names(against), len(lines(against))
        if split > CASES:
            return "cases"
        if len(places) > PLACES:
            return "places"
        if size > LINES:
            return "inequalities"
        taken = []
        full = False
        while not full:
            reach, before = set(places), len(taken)
            for i, f in enumerate(self.facts):
                if i in taken or not names(f) & reach:
                    continue
                if (
                    len(places | names(f)) > PLACES
                    or size + len(lines(f)) > LINES
                    or split * cases(f) > CASES
                ):
                    full = True
                    break
                places |= names(f)
                size += len(lines(f))
                split *= cases(f)
                taken.append(i)
            if len(taken) == before:
                break
        return close([(against, frozenset())] + [(self.facts[i], frozenset([i])) for i in taken], {})


def text(f):
    if f[0] == "le":
        return "(" + " ".join(["<=", str(f[1]), *(f"{p}:{c}" for p, c in f[2])]) + ")"
    return "(" + " ".join([f[0], *map(text, f[1])]) + ")"


def some_line(r, places, big):
    coeffs = [1, -1, 1, -1, 2, -3, 5, -7] + ([2**31 - 1, 1 - 2**31, 2**31, 2**40] if big else [])
    ks = range(-9, 10) if not big else [0, 1, -1, 2**63 - 1, -(2**63), 2**99, -(2**100) + 1, 2**100, 2**70 + 3]
    count = r.choice([1, 2, 2, 2, 3])
    return line(r.choice(ks), {p: r.choice(coeffs) for p in r.sample(range(places), min(count, places))})


def some_form(r, places, big, depth):
    if depth == 0 or r.random() < 0.6:
        return some_line(r, places, big)
    return (r.choice(["and", "or"]), tuple(some_form(r, places, big, depth - 1) for _ in range(r.choice([2, 2, 3]))))


def ask(known, goal):
    print("goal", text(goal), "=>", known.prove(goal))


def main():
    r = random.Random(32)
    print("Written by prove.py: queries for the proof procedure of spec 32.9.")
    # Goals on each side of the limits on places and on cases.
    print()
    for n in (12, 13):
        ask(Known(), line(0, {p: 1 for p in range(n)}))
    for n in (8, 9):
        ask(Known(), ("or", (line(0, {9: 1}), ("and", tuple(line(i, {i: 1}) for i in range(n))))))
    for n in (12, 13):
        print()
        known = Known()
        for p in range(1, n):
            f = line(0, {p - 1: 1, p: -1})
            known.add(f)
            print("fact", text(f))
        ask(known, line(0, {0: 1, n - 1: -1}))
    for n in range(260):
        places, facts, depth, big = [(3, 5, 1, False), (4, 9, 2, False), (4, 7, 1, True), (15, 40, 1, False), (5, 70, 0, False)][n % 5]
        known = Known()
        print()
        for _ in range(r.randint(facts // 2, facts)):
            f = some_form(r, places, big, depth if r.random() < 0.3 else 0)
            known.add(f)
            print("fact", text(f))
        for _ in range(2):
            ask(known, some_form(r, places, big, 2))


if __name__ == "__main__":
    main()
