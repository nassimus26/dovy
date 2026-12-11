# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Python's truthiness, floor division, modulo, rounding and float printing.

def describe(values):
    return values or ["(none)"]


print(" ".join(describe([])), " ".join(describe(["a"])))
print(-7 // 2, 7 // -2, -7 % 2, 7 % -2)
print(-7.5 // 2.0, -7.5 % 2.0)
print(round(2.5), round(3.5), round(-2.5))
print(str(4.0), str(1e-05), str(1e16), str(0.1 + 0.2))
