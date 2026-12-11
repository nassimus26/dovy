# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Enums with values and methods, typing Protocols, abstract base
# classes and dispatch on the kind of shape.

from abc import ABC, abstractmethod
from enum import Enum
from typing import Protocol


class Color(Enum):
    RED = "#ff0000"
    GREEN = "#00ff00"
    BLUE = "#0000ff"

    def mixed_with(self, other):
        if self is other:
            return self.name.lower()
        return f"{self.name.lower()}-{other.name.lower()}"


print([c.name for c in Color], Color.GREEN.value, Color("#0000ff").name)
print(Color.RED.mixed_with(Color.BLUE), Color.RED.mixed_with(Color.RED))
print(Color.RED == Color.RED, Color.RED is Color.BLUE, len(Color))


class Shape(ABC):
    @abstractmethod
    def area(self) -> float: ...

    def describe(self):
        return f"{type(self).__name__} of area {self.area():.2f}"


class Square(Shape):
    def __init__(self, side):
        self.side = side

    def area(self):
        return self.side * self.side


class Circle(Shape):
    def __init__(self, radius):
        self.radius = radius

    def area(self):
        return 3.14159 * self.radius * self.radius


shapes = [Square(2.0), Circle(1.0), Square(1.5)]
for s in shapes:
    print(s.describe())
print(f"{sum(s.area() for s in shapes):.3f}")
print(sum(1 for s in shapes if isinstance(s, Square)))


class Sized(Protocol):
    def size(self) -> int: ...


class Crate:
    def __init__(self, items):
        self.items = items

    def size(self):
        return len(self.items)


class Word:
    def __init__(self, text):
        self.text = text

    def size(self):
        return len(self.text)


def largest(things: list[Sized]) -> int:
    return max(t.size() for t in things)


print(largest([Crate([1, 2, 3]), Word("protocol"), Crate([])]))
