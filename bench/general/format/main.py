# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# format in Python, written as main.dovy is: an f-string, split, int.

import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    total = 0
    count = 0
    for i in range(size):
        line = f"item-{i}:{i * 7 % 1000}"
        count += len(line)
        fields = line.split(":")
        total += int(fields[1])
    print(total, count)


main()
