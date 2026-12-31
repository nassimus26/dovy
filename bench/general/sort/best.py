# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# sort in Python at its best: a record is a tuple, and the key is read by the
# standard library's itemgetter.

import sys
from operator import itemgetter


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    x = 1
    records = []
    numbers = []
    for i in range(size):
        x = x * 48271 % 2147483647
        records.append((i, x % 1000))
        numbers.append(x)
    by_score = sorted(records, key=itemgetter(1))
    check = 0
    for i, _ in by_score:
        check = (check * 31 + i) % 1000000007
    s = sorted(numbers)
    print(check, s[0], s[size // 2], s[size - 1])


main()
