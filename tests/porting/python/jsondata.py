# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# json round trips of dataclasses: asdict and dumps, loads back into the
# classes, missing keys and wrong types reported, documents of any shape.

import json
from dataclasses import asdict, dataclass, field


@dataclass(frozen=True)
class Item:
    name: str
    price: float
    qty: int = 1


@dataclass(frozen=True)
class Cart:
    owner: str
    items: list
    coupon: str | None = None
    tags: dict = field(default_factory=dict)


def load_cart(text):
    raw = json.loads(text)
    try:
        items = [Item(**i) for i in raw["items"]]
        for i in items:
            if not isinstance(i.price, (int, float)):
                raise TypeError(f"price of {i.name} is not a number")
        return Cart(raw["owner"], items, raw.get("coupon"), raw.get("tags", {}))
    except KeyError as e:
        return f"missing {e.args[0]}"
    except TypeError as e:
        return str(e)


cart = Cart("ada", [Item("pen", 1.5, 2), Item("ink", 3.25)], tags={"rush": 1})
text = json.dumps(asdict(cart), separators=(",", ":"))
print(text)
back = load_cart(text)
print(back == cart, back.items[1].qty, back.coupon)
print(load_cart('{"items": []}'))
print(load_cart('{"owner": "x", "items": [{"name": "y", "price": "cheap"}]}'))
doc = json.loads('{"a": [1, 2.5, "x"], "b": {"c": null}, "d": true}')
print(doc["a"][2], doc["b"]["c"] is None, doc["d"], len(doc))
