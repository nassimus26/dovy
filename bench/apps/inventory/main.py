# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# inventory in Python, written as main.dovy is: an order book over the
# usual collections. A thousand products sit in a map keyed by their name
# ("sku-K"); SIZE orders from a Lehmer generator each look their product
# up by name, sell from its stock or reject the order and take the
# product off the shelf, which the next order for it puts back (restock).
# Sales go to a map of revenue per name, a map from customer to the list
# of their order totals, and a set of (customer, product) pairs. At the
# end it sorts the products by revenue, finds the best customer and the
# median of their orders, and prints the counts.

import sys

PRODUCTS = 1000


class Product:
    __slots__ = ("price", "stock")

    def __init__(self, price, stock):
        self.price = price
        self.stock = stock


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    customers = size // 10 + 1
    shelf = {}
    for k in range(PRODUCTS):
        shelf[f"sku-{k}"] = Product(1 + k % 97, 50 + k % 50)
    revenue = {}
    orders = {}
    pairs = set()
    rejected = removed = restocks = 0
    x = 1
    for _ in range(size):
        x = x * 48271 % 2147483647
        c = x % customers
        k = x // 13 % PRODUCTS
        qty = 1 + x // 7 % 5
        name = f"sku-{k}"
        p = shelf.get(name)
        if p is None:
            shelf[name] = Product(1 + k % 97, 100)
            restocks += 1
            continue
        if p.stock < qty:
            rejected += 1
            del shelf[name]
            removed += 1
            continue
        p.stock -= qty
        total = qty * p.price
        revenue[name] = revenue.get(name, 0) + total
        orders.setdefault(c, []).append(total)
        pairs.add(c * PRODUCTS + k)
    ranked = sorted(revenue.items(), key=lambda e: (-e[1], e[0]))
    for name, r in ranked[:3]:
        print(name, r)
    best = -1
    best_spent = -1
    for c, totals in orders.items():
        spent = sum(totals)
        if spent > best_spent or (spent == best_spent and c < best):
            best, best_spent = c, spent
    mine = sorted(orders[best])
    stock_left = sum(p.stock for p in shelf.values())
    print(len(orders), best, best_spent, mine[len(mine) // 2])
    print(len(pairs), rejected, removed, restocks, stock_left)


main()
