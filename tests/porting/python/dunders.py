# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Properties with a validating setter, ordering and hashing through
# __eq__, __lt__ and __hash__, and arithmetic through __add__, __mul__
# and __bool__.


class Temperature:
    def __init__(self, celsius):
        self.celsius = celsius

    @property
    def celsius(self):
        return self._celsius

    @celsius.setter
    def celsius(self, value):
        if value < -273.15:
            raise ValueError(f"below absolute zero: {value}")
        self._celsius = value

    @property
    def fahrenheit(self):
        return self._celsius * 9 / 5 + 32


t = Temperature(25.0)
print(t.fahrenheit)
t.celsius = 100.0
print(t.fahrenheit)
try:
    t.celsius = -300.0
except ValueError as e:
    print("rejected:", e)
print(t.celsius)


class Version:
    def __init__(self, major, minor):
        self.major = major
        self.minor = minor

    def __eq__(self, other):
        return (self.major, self.minor) == (other.major, other.minor)

    def __lt__(self, other):
        return (self.major, self.minor) < (other.major, other.minor)

    def __hash__(self):
        return hash((self.major, self.minor))

    def __str__(self):
        return f"{self.major}.{self.minor}"


versions = [Version(1, 10), Version(1, 2), Version(0, 9), Version(1, 2)]
print([str(v) for v in sorted(versions)])
print(len(set(versions)), str(max(versions)), Version(1, 2) == Version(1, 2))
names = {Version(1, 2): "stable", Version(2, 0): "next"}
print(names[Version(1, 2)], Version(3, 0) in names)


class Money:
    def __init__(self, cents):
        self.cents = cents

    def __add__(self, other):
        return Money(self.cents + other.cents)

    def __mul__(self, times):
        return Money(self.cents * times)

    def __bool__(self):
        return self.cents != 0

    def __str__(self):
        return f"${self.cents // 100}.{self.cents % 100:02d}"


total = sum([Money(250), Money(199)], Money(0)) * 3
print(str(total), bool(Money(0)), bool(total))
if not Money(0):
    print("nothing owed")
