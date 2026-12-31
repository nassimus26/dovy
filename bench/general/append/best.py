# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# append in Python at its best: the pieces joined, and the sevens counted by the
# text itself.

import sys


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    text = "".join([f"x{i}," for i in range(size)])
    print(len(text), text.count("7"))


main()
