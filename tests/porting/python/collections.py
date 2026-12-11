# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Lists, dicts, comprehensions, enumerate, zip, sorted with a key, slices.

words = ["pear", "fig", "apple", "kiwi", "banana"]
lengths = {w: len(w) for w in words}
print(sorted(words, key=lambda w: (len(w), w)))
print([w.upper() for w in words if len(w) > 3])
for i, w in enumerate(words[1:4]):
    print(i, w)
print(list(zip(words[::2], range(3))))
print(sum(lengths.values()), max(words, key=len), words[-1])
counts = {}
for w in words:
    counts[w[0]] = counts.get(w[0], 0) + 1
print(sorted(counts.items()))
