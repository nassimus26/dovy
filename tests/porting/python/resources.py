# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# A context manager closed on every way out, try/finally, and a hierarchy
# of exception classes caught by their base class.


class Session:
    def __init__(self, name):
        self.name = name

    def __enter__(self):
        print("open", self.name)
        return self

    def __exit__(self, kind, value, trace):
        print("close", self.name)
        return False


class InventoryError(Exception):
    pass


class OutOfStock(InventoryError):
    def __init__(self, item, wanted):
        super().__init__(f"{item}: {wanted} wanted")
        self.item = item


class UnknownItem(InventoryError):
    pass


stock = {"pen": 2}


def take(item, n):
    with Session(item):
        if item not in stock:
            raise UnknownItem(item)
        if stock[item] < n:
            raise OutOfStock(item, n)
        stock[item] -= n
        return stock[item]


for item, n in [("pen", 1), ("pen", 5), ("ink", 1)]:
    try:
        print("left", take(item, n))
    except OutOfStock as e:
        print("out of stock:", e, e.item)
    except InventoryError as e:
        print(type(e).__name__, e)
    finally:
        print("done", item)
