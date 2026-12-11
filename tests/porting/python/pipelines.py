# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# itertools and functools: groupby on consecutive keys, accumulate,
# chain, product, combinations, pairwise, islice over an endless count,
# reduce and a sort key built with cmp_to_key.

from functools import cmp_to_key, reduce
from itertools import accumulate, chain, combinations, count, groupby, islice, pairwise, product

words = ["apple", "avocado", "banana", "blueberry", "cherry", "apricot"]
print([(k, len(list(g))) for k, g in groupby(words, key=lambda w: w[0])])
print(list(accumulate([3, 1, 4, 1, 5])), list(accumulate([3, 1, 4, 1, 5], max)))
print(list(chain([1, 2], (3,), [4, 5])))
print(["".join(p) for p in product("ab", "xy")])
print(list(combinations([1, 2, 3, 4], 2)))
print([b - a for a, b in pairwise([1, 4, 9, 16, 25])])
print(list(islice((n * n for n in count(1) if n % 3 == 0), 4)))
print(reduce(lambda acc, x: acc * 10 + x, [1, 2, 3], 0))


def by_length_then_reverse(a, b):
    if len(a) != len(b):
        return len(a) - len(b)
    return (a < b) - (a > b)


print(sorted(words, key=cmp_to_key(by_length_then_reverse)))
