# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# sort in Python, written as main.dovy is, with the standard stable sort.

import sys
from typing import NamedTuple


class Record(NamedTuple):
    id: int
    score: int


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    records = []
    numbers = []
    for i in range(size):
        x = x * 48271 % 2147483647
        records.append(Record(i, x % 1000))
        numbers.append(x)
    by_score = sorted(records, key=lambda r: r.score)
    check = 0
    for r in by_score:
        check = (check * 31 + r.id) % 1000000007
    s = sorted(numbers)
    print(check, s[0], s[size // 2], s[size - 1])


main()
