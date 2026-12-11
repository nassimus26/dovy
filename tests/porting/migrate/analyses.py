# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The analyses of 16.3 read this file; the test checks the facts they find.

import threading
from dataclasses import dataclass


@dataclass(frozen=True)
class Point:
    x: int
    y: int


class Counter:
    def __init__(self):
        self.n = 0
        self.lock = threading.Lock()

    def add(self):
        with self.lock:
            self.n += 1


class Account:
    def __init__(self, owner):
        self.owner = owner
        self.balance = 0

    def deposit(self, amount):
        if amount <= 0:
            raise ValueError("positive amounts only")
        self.balance += amount


def find(items, name, default=None):
    for i in items:
        if i == name:
            return i
    return default


def parse(text):
    if not text:
        raise KeyError(text)
    return int(text)


try:
    Account("a").deposit(-1)
except ValueError:
    pass


def factorial(n):
    r = 1
    for i in range(2, n + 1):
        r *= i
    return r


def square(x):
    return x ** 2


def tag(tags, t):
    tags.append(t)


def tagged(tags, t):
    tags = tags + [t]
    return tags


class Basket:
    def __init__(self, items):
        self.items = items

    def put(self, item):
        self.items.append(item)
