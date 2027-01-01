#!/usr/bin/env python3
"""First pass of release-0.5.7: joins run A (0.5.6, C, Rust) and run B (main 9c25cef, C)."""
import json, math, sys
def load(fs):
    p = {}
    for f in fs:
        d = json.load(open(f))
        for b in d["benchmarks"]:
            b["runs"] = d["runs"]; p[b["name"]] = b
    return p
A = load(["/opt/m/r/rel-a9.json", "/opt/m/r/rel-a31.json"] + sys.argv[2:]); B = load(["/opt/m/r/rel-b9.json", "/opt/m/r/rel-b31.json", "/opt/m/r/rel-b41.json"])
sec = lambda b, l: next((r["seconds"] for r in b["results"] if r["language"] == l), None)
note = lambda b, l: next((r["note"] for r in b["results"] if r["language"] == l), "")
gm = lambda v: math.exp(sum(map(math.log, v)) / len(v)) if v else float("nan")
ms = lambda s: "" if s is None else (f"{s*1000:,.1f}" if s < 0.1 else f"{s*1000:,.0f}")
f = lambda a, b: f"{a/b:.3f}" if a and b else ""
FORMS = {"matmul_while", "matmul_helper", "matmul_value", "matmul_fiber"}
L = ["| Program | Rounds | Dovy 0.5.7, ms | Dovy 0.5.6, ms | C, ms | Rust, ms | 0.5.7 / 0.5.6 | 0.5.7 / C | 0.5.7 / Rust | 0.5.7 / main before the lanes |", "|---|---|---|---|---|---|---|---|---|---|"]
rows = []
for n, b in A.items():
    now, old, c, rs = sec(b, "Dovy"), sec(b, "Dovy 0.5.6"), sec(b, "C"), sec(b, "Rust")
    bb = B.get(n); m = (sec(bb, "Dovy"), sec(bb, "Dovy main 9c25cef")) if bb else (None, None)
    rows.append(dict(name=n, suite=b["suite"], runs=b["runs"], now=now, old=old, c=c, rust=rs, now_b=m[0], main=m[1], note_old=note(b, "Dovy 0.5.6")))
kern = [r for r in rows if r["suite"] != "apps" and r["name"] not in FORMS]; apps = [r for r in rows if r["suite"] == "apps"]; forms = [r for r in rows if r["name"] in FORMS]
for r in kern + apps + forms:
    L.append(f"| {r['name']} | {r['runs']} | {ms(r['now'])} | {ms(r['old']) or 'does not build'} | {ms(r['c'])} | {ms(r['rust'])} | {f(r['now'],r['old'])} | {f(r['now'],r['c'])} | {f(r['now'],r['rust'])} | {f(r['now_b'],r['main'])} |")
M = ["| | 0.5.7 / 0.5.6 | 0.5.7 / C | 0.5.7 / Rust | 0.5.7 / main before the lanes |", "|---|---|---|---|---|"]
for t, rs in (("All 38", kern + apps), ("25 kernels", kern), ("13 whole programs", apps)):
    g = lambda a, b: (lambda v: f"{gm(v):.3f} ({len(v)})")([r[a] / r[b] for r in rs if r[a] and r[b]])
    M.append(f"| {t} | {g('now','old')} | {g('now','c')} | {g('now','rust')} | {g('now_b','main')} |")
slow = sorted([(r["now"] / r["old"], r["name"]) for r in rows if r["now"] and r["old"] and r["now"] / r["old"] > 1.03], reverse=True)
slowm = sorted([(r["now_b"] / r["main"], r["name"]) for r in rows if r["now_b"] and r["main"] and r["now_b"] / r["main"] > 1.03], reverse=True)
open(sys.argv[1], "w").write("\n".join(["<!--table-->"] + L + ["<!--means-->"] + M) + "\n")
json.dump({"commit": "e43669aaa", "programs": rows, "runs": {"against 0.5.6, C, Rust": {n: b["results"] for n, b in A.items()}, "against main 9c25cef": {n: b["results"] for n, b in B.items()}}}, open(sys.argv[1].replace(".md", ".json"), "w"), indent=1)
print("\n".join(M)); print("slower than 0.5.6:", [(n, round(x, 3)) for x, n in slow]); print("slower than main:", [(n, round(x, 3)) for x, n in slowm])
print("no 0.5.6:", [(r["name"], r["note_old"][:80]) for r in rows if not r["old"]])
