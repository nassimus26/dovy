# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Frozen dataclasses and dicts: equality, repr, get with a default,
# grouping and dict equality regardless of order.

from dataclasses import dataclass


@dataclass(frozen=True)
class Point:
    x: int
    y: float


a = Point(1, 2.5)
print(a, a == Point(1, 2.5), a == Point(1, 3.0))
stock = {"apples": 3, "pears": 0}
print(stock.get("figs", 0), stock.get("apples", 0), "pears" in stock)
stock["figs"] = 7
print(stock)
by_letter = {}
for word in ["ant", "bee", "asp", "cat", "bat"]:
    by_letter.setdefault(word[0], []).append(word)
print(by_letter)
print({"x": 1, "y": 2} == {"y": 2, "x": 1}, {"x": 1} != {"x": 2})
print(sorted(stock.items(), key=lambda kv: -kv[1]))
