#!/usr/bin/env python3
"""Joins the run JSONs and the instruction counts into the results JSON and tables.
usage: report.py OUT.json TABLE.md run.json [more.json ...]   (later files replace programs of earlier ones)
       env IR=/opt/m/r/ir.json"""
import sys, json, math, os
out, table, files = sys.argv[1], sys.argv[2], sys.argv[3:]
B = "Dovy 0.5.7"
progs, order, meta = {}, [], None
for f in files:
    d = json.load(open(f))
    meta = meta or d
    for b in d["benchmarks"]:
        if b["name"] not in progs: order.append(b["name"])
        b["runs"] = d["runs"]; progs[b["name"]] = b
ir = {r["name"]: r for r in json.load(open(os.environ.get("IR", "/opt/m/r/ir.json")))} if os.path.exists(os.environ.get("IR", "/opt/m/r/ir.json")) else {}
code = {r["name"]: r for r in json.load(open("/opt/m/r/code.json"))} if os.path.exists("/opt/m/r/code.json") else {}
FORMS = {"matmul_while", "matmul_helper", "matmul_value", "matmul_fiber"}
def sec(b, l):
    r = next((r for r in b["results"] if r["language"] == l), None)
    return r and r["seconds"]
def spread(b, l):
    r = next((r for r in b["results"] if r["language"] == l), None)
    s = sorted(r.get("samples", [])) if r else []
    if len(s) < 4: return None
    q = lambda p: s[int(p * (len(s) - 1) + 0.5)]
    return (q(.75) - q(.25)) / q(.5)
gm = lambda v: math.exp(sum(map(math.log, v)) / len(v)) if v else float("nan")
ms = lambda s: "" if s is None else (f"{s*1000:,.1f}" if s < 0.1 else f"{s*1000:,.0f}")
def irs(n, k):
    v = ir.get(n, {}).get("ir_" + k)
    return f"{v/1e6:,.0f}" if isinstance(v, int) else ""
rows = []
for n in order:
    b = progs[n]; o, w, c = sec(b, B), sec(b, "Dovy"), sec(b, "C")
    rows.append(dict(name=n, size=b["size"], suite=b["suite"], runs=b["runs"], before=o, now=w, c=c, plain=sec(b, "Dovy, plain"),
                     spread_before=spread(b, B), spread_now=spread(b, "Dovy"), spread_c=spread(b, "C"),
                     ir_before=ir.get(n, {}).get("ir_before"), ir_now=ir.get(n, {}).get("ir_main"), ir_c=ir.get(n, {}).get("ir_c"),
                     code_changed=code[n]["program_code_changed"] if n in code else None, functions=code[n]["own_functions"] if n in code else None,
                     functions_changed=(len(code[n]["own_changed"]) + len(code[n]["own_only_before"]) + len(code[n]["own_only_now"])) if n in code else None))
L = ["| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |", "|---|---|---|---|---|---|---|---|---|---|---|---|"]
def line(r):
    f = lambda a, b: f"{a/b:.3f}" if a and b else ""
    ch = "" if r["code_changed"] is None else (f"{r['functions_changed']} of {r['functions']}" if r["code_changed"] else "no")
    ii = f(r["ir_now"], r["ir_before"]) if isinstance(r["ir_now"], int) and isinstance(r["ir_before"], int) else ""
    return f"| {r['name']} | {r['runs']} | {ms(r['before'])} | {ms(r['now'])} | {ms(r['c'])} | {f(r['now'], r['before'])} | {f(r['now'], r['c'])} | {irs(r['name'],'before')} | {irs(r['name'],'main')} | {irs(r['name'],'c')} | {ii} | {ch} |"
kern = [r for r in rows if r["suite"] != "apps" and r["name"] not in FORMS]
apps = [r for r in rows if r["suite"] == "apps"]
forms = [r for r in rows if r["name"] in FORMS]
L += [line(r) for r in kern] + [line(r) for r in apps]
M = ["| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |", "|---|---|---|---|---|"]
means = {}
for title, rs in (("All 38", kern + apps), ("25 kernels", kern), ("13 whole programs", apps)):
    a = gm([r["now"] / r["before"] for r in rs]); b = gm([r["now"] / r["c"] for r in rs]); c = gm([r["before"] / r["c"] for r in rs])
    iv = [r["ir_now"] / r["ir_before"] for r in rs if isinstance(r["ir_now"], int) and isinstance(r["ir_before"], int)]
    means[title] = {"now/0.5.7": a, "now/C": b, "0.5.7/C": c, "programs": len(rs), "instructions now/0.5.7": gm(iv) if iv else None}
    M.append(f"| {title} ({len(rs)}) | {a:.3f} | {b:.3f} | {c:.3f} | {gm(iv):.3f} |" if iv else f"| {title} ({len(rs)}) | {a:.3f} | {b:.3f} | {c:.3f} | |")
F = L[:2] + [line(r) for r in forms]
S = ["| Program | Dovy 0.5.7 | Dovy now | C |", "|---|---|---|---|"] + [
    f"| {r['name']} | " + " | ".join("" if r[k] is None else f"{100*r[k]:.1f}" for k in ("spread_before", "spread_now", "spread_c")) + " |" for r in kern + apps + forms]
open(table, "w").write("\n".join(["<!--table-->"] + L + ["<!--means-->"] + M + ["<!--forms-->"] + F + ["<!--spread-->"] + S) + "\n")
json.dump({"date": meta["date"], "machine": meta["machine"], "commit": meta["commit"], "before": "c1ca1edb8 (0.5.7)", "figure": "median",
           "versions": {k: v for k, v in meta["versions"].items() if k in ("Dovy", "Dovy, plain", "C", B)},
           "means": means, "programs": rows,
           "runs": {n: {"runs": progs[n]["runs"], "results": progs[n]["results"]} for n in order}}, open(out, "w"), indent=1)
for r in sorted(kern + apps + forms, key=lambda r: -r["now"] / r["before"]):
    print(f"{r['name']:16} {r['now']/r['before']:.3f}  nowC {r['now']/r['c']:.3f}  spread {100*(r['spread_now'] or 0):.1f} {100*(r['spread_before'] or 0):.1f}", "CHG" if r["code_changed"] else "")
print("\n".join(M))
