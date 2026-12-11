# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# words in Python, written as main.dovy is, with a list of pieces joined
# once and a dict.

import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    syllables = ["ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"]
    pieces = []
    x = 1
    for _ in range(size):
        x = x * 48271 % 2147483647
        parts = 1 + x % 3
        y = x
        for _ in range(parts):
            pieces.append(syllables[y % 12])
            y //= 12
        pieces.append(" ")
    words = "".join(pieces).strip().split(" ")
    counts = {}
    for w in words:
        counts[w] = counts.get(w, 0) + 1
    best = once = 0
    for word, n in counts.items():
        if n > best:
            best = n
        if n == 1:
            once += len(word)
    upper = sum(1 for w in words if w.upper().startswith("KA"))
    print(len(words), len(counts), best, once, upper)


main()
