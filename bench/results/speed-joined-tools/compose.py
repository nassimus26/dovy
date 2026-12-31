#!/usr/bin/env python3
"""Writes bench/results/...md and SPEED-JOINED.md from /opt/m/r/t.md and the hand-written parts in /opt/m/txt."""
import os, json, sys
R = "/home/user/dovy"
t = open("/opt/m/r/t.md").read()
part = lambda a, b: t.split(f"<!--{a}-->\n")[1].split(f"<!--{b}-->")[0] if b else t.split(f"<!--{a}-->\n")[1]
tab, means, forms, spread = part("table", "means"), part("means", "forms"), part("forms", "spread"), part("spread", None)
txt = lambda n: open(f"/opt/m/txt/{n}.md").read() if os.path.exists(f"/opt/m/txt/{n}.md") else ""
head, method, regress, tail, bisect = txt("head"), txt("method"), txt("regress"), txt("tail"), txt("bisect")
LANES = {"10 objects": "richards deltablue havlak cd parcels binary-trees dispatch interpreter",
         "11 tasks and web": "tasks channels mapreduce",
         "12 checks and maps": "hashmap knucleotide inventory fannkuch int-sum montecarlo graph",
         "1 numbers": "fft levenshtein stencil nbody matmul spectral-norm dot simd-dot quantized-dot simd-clamp saxpy raytracer matmul_while matmul_helper matmul_value matmul_fiber",
         "2 text": "words format append json logs regex", "3 lists": "sort pipeline"}
owner = {p: l for l, ps in LANES.items() for p in ps.split()}
D = json.load(open(f"{R}/bench/results/2026-12-31-speed-joined-linux-x64.json"))
rows = [r for r in D["programs"] if not r["name"].startswith("matmul_")]
back = sorted([r for r in rows if r["now"] / r["c"] > 1.0], key=lambda r: -r["now"] / r["c"])
ms = lambda s: f"{s*1000:,.1f}" if s < 0.1 else f"{s*1000:,.0f}"
B = ["## Still behind C", "", "Programs whose median time is above C's, largest gap first. A gap below 1.05 is inside what this machine can tell; the instruction ratio says more there. \"Was\" is 0.5.7 against C in the same rounds.", "",
     "| Program | now / C | was | Dovy now, ms | C, ms | Instructions, now / C | Lane |", "|---|---|---|---|---|---|---|"]
for r in back:
    ii = f"{r['ir_now']/r['ir_c']:.2f}" if isinstance(r["ir_now"], int) and isinstance(r["ir_c"], int) else "not counted"
    B.append(f"| {r['name']} | {r['now']/r['c']:.2f} | {r['before']/r['c']:.2f} | {ms(r['now'])} | {ms(r['c'])} | {ii} | {owner[r['name']]} |")
B += ["", "By lane:", ""]
for l in LANES:
    ps = [f"{r['name']} {r['now']/r['c']:.2f}" for r in back if owner[r["name"]] == l]
    B.append(f"- **{l}:** " + (", ".join(ps) if ps else "none behind C") + ".")
B.append("- **4 library:** none of the 38 programs is the library's (compress, bigint, yaml, xml have their own benchmarks in `bench/library` and `bench/zlib`, not measured here).")
ahead = sorted([r for r in rows if r["now"] / r["c"] <= 1.0], key=lambda r: r["now"] / r["c"])
B += ["", "Level with C or ahead of it (now / C): " + ", ".join(f"{r['name']} {r['now']/r['c']:.2f}" for r in ahead) + ".", ""]
behind = "\n".join(B)
full = (head + "\n## Times and instructions\n\n" + method + "\n" + tab +
        "\nGeometric means. First column below 1: faster than 0.5.7. Second column above 1: slower than C.\n\n" + means +
        "\nThe four forms of `matmul` exist in Dovy and C only. They are not in the means:\n\n" + forms)
open(f"{R}/bench/results/2026-12-31-speed-joined-linux-x64.md", "w").write(
    "# `speed-joined` against Dovy 0.5.7 and C, Linux x86-64\n\nMeasured on 2026-12-31 (UTC), 16:58 to 19:35. The summary, with the programs still behind C, is in `SPEED-JOINED.md` at the root.\n\n" + (full.split("\n\n", 1)[1].replace("Measured", "Measured", 1) + "\n" + regress).replace("](bench/results/", "](").replace("Measured on", "Measured on") + "\n" + bisect +
    "\n## Spread\n\nHow far apart the middle half of the runs lie, in percent of the median.\n\n" + spread)
cur = open(f"{R}/SPEED-JOINED.md").read()
# Everything from the last `## Suites` on is lane 13's: kept as it is.
suites = cur[cur.rindex("\n## Suites"):] if "\n## Suites" in cur else "\n## Suites\n\nsee below\n"
open(f"{R}/SPEED-JOINED.md", "w").write(
    "# Speed of `speed-joined` against 0.5.7 and C\n\n" + full + "\n" + regress + "\n" + behind + "\n" + tail.rstrip("\n") + "\n" + suites)
