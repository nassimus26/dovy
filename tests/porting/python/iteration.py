# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Generators, zip, any/all, min/max with a key, sum and reversed.


def evens(limit):
    n = 0
    while n < limit:
        yield n
        n += 2


squares = [n * n for n in evens(10)]
print(squares, sum(squares))
names = ["ada", "grace", "linus"]
years = [1815, 1906, 1969]
for name, year in zip(names, years):
    print(f"{name.title()} {year}")
print(any(y > 1950 for y in years), all(y > 1800 for y in years))
print(min(names, key=len), max(zip(names, years), key=lambda p: p[1]))
print(list(reversed(names)), [n for n in evens(7) if n % 3 == 0])
total = 0
for i, n in enumerate(evens(20)):
    if n > 12:
        break
    total += i * n
print(total)
