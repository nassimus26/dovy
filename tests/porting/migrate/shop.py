# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# A program for the test of `dovy migrate`: translations/ holds what a
# model answers for each unit, and fake_model.py plays the model.


def describe(name, prices):
    return f"{name}: {total(prices):.2f}"


def total(prices):
    return sum(price_with_tax(p) for p in prices)


def price_with_tax(price, rate=0.2):
    return price * (1 + rate)


print(describe("basket", [1.0, 2.5]))
print(describe("empty", []))
