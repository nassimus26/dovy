# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Dict and set comprehensions, set operations, grouping, inverting a dict,
# sorting by a compound key and counting.

words = ["apple", "bob", "kayak", "level", "dovy", "apple"]
lengths = {w: len(w) for w in words}
print(lengths)
palindromes = {w for w in words if w == w[::-1]}
print(sorted(palindromes))
a = {1, 2, 3, 4}
b = {3, 4, 5}
print(sorted(a | b), sorted(a & b), sorted(a - b), 3 in a, 9 in b)
by_len = {}
for w in sorted(set(words)):
    by_len.setdefault(len(w), []).append(w)
print(by_len)
inverted = {v: k for k, v in {"x": 1, "y": 2}.items()}
print(inverted)
print(sorted(words, key=lambda w: (-len(w), w)))
counts = {}
for c in "banana":
    counts[c] = counts.get(c, 0) + 1
print(counts, max(counts, key=counts.get))
