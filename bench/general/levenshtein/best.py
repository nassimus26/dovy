# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# levenshtein in Python at its best: each row built from the one above in one
# loop over both.

import sys


def distance(a, b):
    s, t = (a, b) if len(a) <= len(b) else (b, a)
    prev = list(range(len(s) + 1))
    for i, c in enumerate(t, 1):
        left = i
        curr = [i]
        diagonal = i - 1
        for letter, up in zip(s, prev[1:]):
            if letter != c:
                diagonal += 1
            left = (left if left < up else up) + 1
            if diagonal < left:
                left = diagonal
            curr.append(left)
            diagonal = up
        prev = curr
    return prev[-1]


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
