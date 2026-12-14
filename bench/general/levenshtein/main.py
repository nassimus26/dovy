# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# levenshtein in Python, written as main.dovy is.

import sys


def distance(a, b):
    s, t = (a, b) if len(a) <= len(b) else (b, a)
    m, n = len(s), len(t)
    prev = list(range(m + 1))
    curr = [0] * (m + 1)
    for i in range(1, n + 1):
        curr[0] = i
        c = t[i - 1]
        for j in range(1, m + 1):
            cost = 0 if s[j - 1] == c else 1
            curr[j] = min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost)
        prev, curr = curr, prev
    return prev[m]


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 60
    letters = ["a", "b", "c", "d"]
    words = []
    x = 1
    for _ in range(size):
        x = x * 48271 % 2147483647
        n = 8 + x % 57
        w = []
        for _ in range(n):
            x = x * 48271 % 2147483647
            w.append(letters[x % 4])
        words.append("".join(w))
    total = 0
    pairs = 0
    for i in range(len(words)):
        for j in range(i + 1, len(words)):
            total += distance(words[i], words[j])
            pairs += 1
    print(pairs, total)


main()
