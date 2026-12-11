# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Cooperative multiple inheritance: each base keeps state and calls super().


class Base:
    def __init__(self, **kw):
        pass

    def parts(self):
        return []


class Named(Base):
    def __init__(self, name, **kw):
        self.name = name
        super().__init__(**kw)

    def parts(self):
        return ["name=" + self.name] + super().parts()


class Sized(Base):
    def __init__(self, size, **kw):
        self.size = size
        super().__init__(**kw)

    def parts(self):
        return ["size=" + str(self.size)] + super().parts()


class Box(Named, Sized):
    def parts(self):
        return ["box"] + super().parts()


b = Box(name="crate", size=3)
print([c.__name__ for c in Box.__mro__][:-1])
print(", ".join(b.parts()))
print(isinstance(b, Sized), hasattr(b, "size"), hasattr(b, "weight"))
