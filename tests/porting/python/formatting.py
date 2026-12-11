# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# A report printed with f-string format specifications.

rows = [("apples", 3, 0.5), ("pears", 12, 0.375), ("figs", 140, 2.675)]
print(f"{'item':<8}{'qty':>5}{'price':>8}{'total':>10}")
grand = 0.0
for name, qty, price in rows:
    total = qty * price
    grand += total
    print(f"{name:<8}{qty:>5d}{price:>8.2f}{total:>10,.2f}")
print(f"{'':-<31}")
print(f"{'sum':<21}{grand:>10,.2f}")
print(f"share of figs: {rows[2][1] * rows[2][2] / grand:.1%}, id {255:#06x}, {1e-7:.3g}")
