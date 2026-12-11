# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# A program for the test of `dovy migrate`: translations/ holds what a
# model answers for each unit, and fake_model.py plays the model.

from dataclasses import dataclass


@dataclass(frozen=True)
class Item:
    name: str
    price: float


def describe(name, prices):
    return f"{name}: {total(prices):.2f}"


def total(prices):
    return sum(price_with_tax(p) for p in prices)


def price_with_tax(price, rate=0.2):
    return price * (1 + rate)


def label(name, code=None):
    if code is None:
        return name
    return f"{name} ({code})"


def restock(stock, name):
    stock[name] = stock.get(name, 0) + 1


print(describe("basket", [1.0, 2.5]))
print(describe("empty", []))
print(label(Item("pen", 1.5).name))
print(label("gift", "G1"))
stock = {}
restock(stock, "pen")
restock(stock, "pen")
print(stock["pen"])
