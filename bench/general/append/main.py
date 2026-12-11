# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# append in Python, written as main.dovy is: a string grown with +=.

import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    text = ""
    for i in range(size):
        text += f"x{i},"
    sevens = 0
    for c in text:
        if c == "7":
            sevens += 1
    print(len(text), sevens)


main()
