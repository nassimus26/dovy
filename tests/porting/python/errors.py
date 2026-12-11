# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Exceptions that a caller handles: int() of bad text, a raised error.


def parse_all(texts):
    total = 0
    bad = []
    for t in texts:
        try:
            total += int(t)
        except ValueError as e:
            bad.append(str(e))
    return total, bad


total, bad = parse_all(["1", " 2 ", "3_000", "four", "0x10", "-5"])
print(total)
for b in bad:
    print(b)


def ratio(a, b):
    if b == 0:
        raise ZeroDivisionError("no items")
    return a / b


for b in [4, 0, 3]:
    try:
        print(ratio(1, b))
    except ZeroDivisionError as e:
        print("error:", e)
