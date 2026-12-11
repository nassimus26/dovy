# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# typing generics: a generic stack, a bounded type variable, a generic
# function over a callable, Optional results and a generic pair.

from typing import Callable, Generic, Optional, TypeVar

T = TypeVar("T")
U = TypeVar("U")
N = TypeVar("N", int, float)


class Stack(Generic[T]):
    def __init__(self) -> None:
        self._items: list[T] = []

    def push(self, item: T) -> None:
        self._items.append(item)

    def pop(self) -> Optional[T]:
        return self._items.pop() if self._items else None

    def peek(self) -> Optional[T]:
        return self._items[-1] if self._items else None

    def __len__(self) -> int:
        return len(self._items)


def mapped(items: list[T], f: Callable[[T], U]) -> list[U]:
    return [f(x) for x in items]


def largest(items: list[N]) -> N:
    best = items[0]
    for x in items:
        if x > best:
            best = x
    return best


class Pair(Generic[T, U]):
    def __init__(self, first: T, second: U) -> None:
        self.first = first
        self.second = second

    def swapped(self) -> "Pair[U, T]":
        return Pair(self.second, self.first)


s: Stack[str] = Stack()
for w in ["a", "bb", "ccc"]:
    s.push(w)
print(s.pop(), s.peek(), len(s))
empty: Stack[int] = Stack()
print(empty.pop())
print(mapped([1, 2, 3], lambda x: x * 10), mapped(["x", "yy"], len))
print(largest([3, 9, 4]), largest([2.5, -1.0]))
p = Pair("one", 1).swapped()
print(p.first, p.second)
