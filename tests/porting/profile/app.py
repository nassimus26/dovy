# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Profiled by `dovy migrate profile`; app.signatures is what it prints.

class Item:
    def __init__(self, name, price, tags=None):
        self.name = name
        self.price = price
        self.tags = tags or []

def total(items, discount=None):
    s = sum(i.price for i in items)
    if discount:
        s -= discount
    return s

def index(items):
    return {i.name: i for i in items}

def pairs(n):
    for i in range(n):
        yield (i, str(i))

def find_item(d, name):
    return d.get(name)

items = [Item("a", 2.5, ["x"]), Item("b", 3)]
total(items)
total(items, 1)
d = index(items)
find_item(d, "a")
find_item(d, "zz")
list(pairs(2))


def mixed(x):
    return x


mixed(1)
mixed("a")


def grow(n):
    return n * 2**64


grow(3)
