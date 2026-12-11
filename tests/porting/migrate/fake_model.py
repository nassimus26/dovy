# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Plays the model for the test of `dovy migrate`: reads a prompt, finds
# the unit it asks for, and prints the translation kept for it, in a
# Markdown fence as models often answer. It also checks the dependency
# order: a unit's prompt must carry the Dovy of the units it uses.

import os
import re
import sys

prompt = sys.stdin.read()
unit = re.search(r"^Unit: \S+ \((\w+) ([^)]+)\)$", prompt, re.M)
name = "module" if unit.group(1) == "module" else unit.group(2)
needs = {"describe": "fun total(", "total": "fun priceWithTax("}
if name in needs and needs[name] not in prompt:
    sys.exit(f"the prompt for {name} lacks the Dovy of what it uses")
here = os.path.dirname(os.path.abspath(__file__))
# FAKE_BREAK names a unit whose first answer does not compile, and
# FAKE_WRONG one whose first answer computes something else, so the
# retries of `dovy migrate` are tested.
again = "Your previous answer for this unit was:" in prompt
if not again and name == os.environ.get("FAKE_BREAK"):
    print("internal fun total(prices: List<f64>): f64 = prices.count + \"x\"")
    sys.exit(0)
if not again and name == os.environ.get("FAKE_WRONG"):
    print("internal fun priceWithTax(price: f64, rate: f64 = 0.2): f64 = price * (2.0 + rate)")
    sys.exit(0)
# FAKE_DEPART names units whose first answer compiles and passes but
# departs from the analyses of 16.3: a value written as a class, a
# nullable parameter written without `?`.
departing = {
    "Item": "internal class Item(pub name: String, pub price: f64)",
    "label": 'internal fun label(name: String, code: String = ""): String = if code == "" { name } else { "${name} (${code})" }',
}
if name in departing and not again and name in os.environ.get("FAKE_DEPART", "").split(","):
    if "Facts from the analyses" not in prompt:
        sys.exit(f"the prompt for {name} lacks the analyses' facts")
    print(departing[name])
    sys.exit(0)
if again and "failed" not in prompt:
    sys.exit("a retry prompt must carry the failure")
with open(os.path.join(here, "translations", name + ".dovy"), encoding="utf-8") as f:
    code = [l for l in f.read().splitlines() if not l.startswith(("// Copyright", "// SPDX"))]
    print("```dovy")
    print("\n".join(code).strip())
    print("```")
