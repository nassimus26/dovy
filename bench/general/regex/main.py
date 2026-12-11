# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# regex in Python, written as main.dovy is, with the `re` module.

import re
import sys

size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
pieces = []
x = 1
for i in range(size):
    x = x * 48271 % 2147483647
    k = x % 7
    if k == 0:
        pieces.append(f"user{x % 1000}@mail{x % 50}.example.com ")
    elif k == 1:
        pieces.append(f"2026-12-{10 + x % 20} ")
    elif k == 2:
        pieces.append(f"call +33 6 {1000 + x % 9000} now ")
    else:
        pieces.append(f"lorem ipsum dolor {x % 100000} sit amet ")
text = "".join(pieces)
mails = 0
mail_bytes = 0
for m in re.finditer(r"[a-z0-9]+@[a-z0-9]+\.[a-z.]+", text):
    mails += 1
    mail_bytes += len(m.group(0))
days = 0
for m in re.finditer(r"([0-9]{4})-([0-9]{2})-([0-9]{2})", text):
    days += int(m.group(3))
words = 0
digits = 0
for m in re.finditer(r"(lorem|dolor|amet) ([0-9]+)", text):
    words += 1
    digits += len(m.group(2))
print(len(text), mails, mail_bytes, days, words, digits)
