#!/usr/bin/env python3
"""Which functions of a program differ between two builds, with addresses taken out.
usage: codediff.py WORK OUT.json [A B]   (binary names inside WORK/<name>, default dovy_before dovy_main)"""
import sys, os, re, json, subprocess, hashlib
work, out = sys.argv[1], sys.argv[2]
A, Bn = (sys.argv[3], sys.argv[4]) if len(sys.argv) > 4 else ("dovy_before", "dovy_main")
def funcs(path):
    p = subprocess.run(["objdump", "-d", "--no-show-raw-insn", "-j", ".text", path], capture_output=True, text=True).stdout
    fs, cur = {}, None
    for line in p.splitlines():
        g = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if g:
            cur = g.group(1); fs[cur] = []; continue
        if cur is None or ":" not in line: continue
        ins = line.split(":", 1)[1].strip()
        if not ins or ins.startswith(("nop", "data16", "cs nopw", "xchg   %ax,%ax", "int3")): continue  # padding
        ins = re.sub(r"-?0x[0-9a-f]+\(%rip\)(\s*#.*)?", "RIP", ins)
        ins = re.sub(r"\b[0-9a-f]+ <([^>+]+)(\+0x[0-9a-f]+)?>", lambda m: "<" + m.group(1) + (m.group(2) or "") + ">" if m.group(1) == cur else "<" + m.group(1) + ">", ins)
        ins = re.sub(r"<\.L[^>]*>|<[^>]*\.rodata[^>]*>|<anon[^>]*>", "<D>", ins)
        fs[cur].append(ins)
    return {k: hashlib.sha1("\n".join(v).encode()).hexdigest() for k, v in fs.items()}
own = lambda s: s.startswith("_DV") or s == "dovy_entry"
res = []
for name in sorted(os.listdir(work)):
    a, b = os.path.join(work, name, A), os.path.join(work, name, Bn)
    if not (os.path.exists(a) and os.path.exists(b)): continue
    fa, fb = funcs(a), funcs(b)
    oa, ob = {k for k in fa if own(k)}, {k for k in fb if own(k)}
    # jump targets inside a function are relative offsets, which move when code before them changes: fine, that is a change
    diff = sorted(k for k in oa & ob if fa[k] != fb[k])
    ra, rb = {k for k in fa if not own(k)}, {k for k in fb if not own(k)}
    rdiff = [k for k in ra & rb if fa[k] != fb[k]]
    r = {"name": name, "own_functions": len(oa | ob), "own_changed": diff, "own_only_before": sorted(oa - ob), "own_only_now": sorted(ob - oa),
         "runtime_functions": len(ra | rb), "runtime_changed": len(rdiff) + len(ra ^ rb)}
    r["program_code_changed"] = bool(diff or (oa ^ ob))
    res.append(r)
    print(name, r["program_code_changed"], len(diff), len(oa - ob), len(ob - oa), "of", r["own_functions"], "| runtime", r["runtime_changed"], "of", r["runtime_functions"], flush=True)
json.dump(res, open(out, "w"), indent=1)
