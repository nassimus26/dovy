#!/usr/bin/env python3
"""Instruction counts (callgrind Ir) and .text comparison for the binaries
compare.py left in WORK/<name>. usage: ir.py WORK OUT.json [--only a,b] [--jobs N] [--cols main,before,c]"""
import sys, os, re, json, subprocess, hashlib, tomllib, concurrent.futures as cf
work, out = sys.argv[1], sys.argv[2]
opt = dict(zip(sys.argv[3::2], sys.argv[4::2]))
only = set(filter(None, opt.get("--only", "").split(",")))
jobs = int(opt.get("--jobs", "3"))
cols = opt.get("--cols", "main,before,c").split(",")
ROOT = opt.get("--bench", "/opt/w/new/bench")
m = tomllib.load(open(ROOT + "/manifest.toml", "rb"))["bench"] + tomllib.load(open(ROOT + "/whole.toml", "rb"))["bench"]
m = [b for b in m if b.get("compare", True) and (not only or b["name"] in only)]

def text(path):
    tmp = path + ".text"
    subprocess.run(["objcopy", "-O", "binary", "--only-section=.text", path, tmp], check=True)
    d = open(tmp, "rb").read(); os.remove(tmp)
    return hashlib.sha256(d).hexdigest()[:16], len(d)

def ir(cmd, cwd):
    p = subprocess.run(["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null"] + cmd, cwd=cwd,
                       stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    g = re.search(r"Collected : (\d+)", p.stderr)
    if p.returncode != 0 or not g:
        return {"error": p.stderr[-400:], "status": p.returncode}
    return int(g.group(1))

def one(b):
    name = b["name"]; d = os.path.join(work, name)
    size = b.get("compare_size", b["size"])
    c = next((os.path.join(d, f) for f in ("best_c", "reference_c") if os.path.exists(os.path.join(d, f))), None)
    # compare.py: best_of() decides; the newest of the two is the one it built
    cs = [os.path.join(d, f) for f in ("best_c", "reference_c") if os.path.exists(os.path.join(d, f))]
    if cs: c = max(cs, key=os.path.getmtime)
    r = {"name": name, "size": size}
    bins = {"main": [os.path.join(d, "dovy_main")], "before": [os.path.join(d, "dovy_before")], "c": [c, str(size)] if c else None}
    for k in ("main", "before"):
        if os.path.exists(bins[k][0]):
            r["text_" + k] = text(bins[k][0])
    r["text_same"] = r.get("text_main") == r.get("text_before")
    for k in cols:
        if bins.get(k) and os.path.exists(bins[k][0]):
            r["ir_" + k] = ir(bins[k], d)
    print(name, {k: v for k, v in r.items() if k.startswith("ir") or k == "text_same"}, file=sys.stderr, flush=True)
    return r

with cf.ThreadPoolExecutor(jobs) as ex:
    res = list(ex.map(one, m))
old = json.load(open(out)) if os.path.exists(out) else []
prev = {x["name"]: x for x in old}
for r in res:
    for k, v in prev.get(r["name"], {}).items(): r.setdefault(k, v)   # counts not taken again are kept
keep = [x for x in old if x["name"] not in {r["name"] for r in res}]
json.dump(keep + res, open(out, "w"), indent=1)
