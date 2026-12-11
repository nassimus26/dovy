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
with open(os.path.join(here, "translations", name + ".dovy"), encoding="utf-8") as f:
    code = [l for l in f.read().splitlines() if not l.startswith(("// Copyright", "// SPDX"))]
    print("```dovy")
    print("\n".join(code).strip())
    print("```")
