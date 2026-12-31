#!/usr/bin/env python3
"""Build every program with one compiler and count its instructions. usage: irone.py DOVY OUTDIR [--only a,b] [--jobs N]"""
import sys, os, re, json, subprocess, shutil, concurrent.futures as cf
dovy, outdir = sys.argv[1], sys.argv[2]
opt = dict(zip(sys.argv[3::2], sys.argv[4::2]))
only = set(filter(None, opt.get("--only", "").split(",")))
W = "/opt/w/new/target/bench-compare"
names = [n for n in sorted(os.listdir(W)) if os.path.exists(f"{W}/{n}/main.dovy") and (not only or n in only)]
def one(n):
    d = f"{outdir}/{n}"; os.makedirs(d, exist_ok=True)
    shutil.copy(f"{W}/{n}/main.dovy", f"{d}/main.dovy")
    p = subprocess.run([dovy, "build", "--release", "--cpu", "x86-64-v3", f"{d}/main.dovy", "-o", f"{d}/dovy_main"], capture_output=True, text=True)
    if p.returncode: return n, {"error": "build: " + p.stderr[-300:]}
    if n in ("tasks", "parcels"): return n, None
    p = subprocess.run(["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null", f"{d}/dovy_main"], cwd=d, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    g = re.search(r"Collected : (\d+)", p.stderr)
    return n, int(g.group(1)) if g and p.returncode == 0 else {"error": p.stderr[-300:]}
with cf.ThreadPoolExecutor(int(opt.get("--jobs", "2"))) as ex:
    res = dict(ex.map(one, names))
f = f"{outdir}/ir.json"
old = json.load(open(f)) if os.path.exists(f) else {}
old.update(res); json.dump(old, open(f, "w"), indent=1)
