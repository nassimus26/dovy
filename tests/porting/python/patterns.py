# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# re: fullmatch, search with groups and named groups, findall, sub with
# group references and a function, split, and flags.

import re

DATE = re.compile(r"(\d{4})-(\d{2})-(?P<day>\d{2})")
print(bool(DATE.fullmatch("2026-12-11")), bool(DATE.fullmatch("2026-12-1")))
m = DATE.search("due 2026-12-11, paid 2027-01-02")
print(m.group(0), m.group(1), m.group("day"), m.start(), m.end())
print([x.group(0) for x in DATE.finditer("due 2026-12-11, paid 2027-01-02")])
print(re.findall(r"\b\w{5}\b", "the quick brown foxes jumped"))
print(DATE.sub(r"\g<day>/\2/\1", "on 2026-12-11."))
print(re.sub(r"\d+", lambda m: str(int(m.group(0)) * 2), "a1 b22 c333"))
print(re.split(r",\s*", "a, b,c,   d"))
print(bool(re.search(r"(?i)hello", "Say HELLO")), re.search(r"z", "abc") is None)
