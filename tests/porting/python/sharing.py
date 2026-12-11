# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Lists and dicts passed around: functions that change their argument in
# place, an object that keeps the list it was given, and a copy.


def restock(stock, name, n=1):
    stock[name] = stock.get(name, 0) + n


def tag_all(items, tag):
    for i in range(len(items)):
        items[i] = items[i] + tag


class Order:
    def __init__(self, lines):
        self.lines = lines

    def add(self, line):
        self.lines.append(line)


stock = {}
restock(stock, "pen")
restock(stock, "pen", 2)
print(stock)
names = ["a", "b"]
tag_all(names, "!")
print(names)
lines = ["tea"]
order = Order(lines)
order.add("cake")
print(lines, len(order.lines))
copy = list(lines)
copy.append("jam")
print(lines, copy)
