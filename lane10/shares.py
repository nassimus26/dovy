#!/usr/bin/env python3
"""Where a program's instructions go, for the memory work: lane10/shares.py BINARY [ARG]

Runs the binary under callgrind and prints, in millions of instructions and
as a share of the whole:
  made      blocks taken from the pool by generated code (events x 12: the
            pool's address, the list's head, the count, the two header words)
  freed     blocks given back by generated code (events x 8)
  drop      the program's own `drop$$` functions (they walk an object's fields)
  rt alloc  the runtime's functions that make or grow blocks
  rt free   the runtime's functions that free, release or collect
  rt other  the rest of the runtime
The events are the executions of the `incq` on the pool's counters
(`allocs` at 0x198, `frees` at 0x220, one word a size class).
"""
import os, re, subprocess, sys, tempfile

exe, rest = sys.argv[1], sys.argv[2:]
tmp = tempfile.mkdtemp()
out = os.path.join(tmp, "cg.out")
subprocess.run(["valgrind", "--tool=callgrind", "--dump-instr=yes", "--callgrind-out-file=" + out, exe] + rest, capture_output=True)
cost, cur, total = {}, 0, 0
skip = False
for line in open(out):
    if line.startswith("calls="):
        skip = True
        continue
    m = re.match(r"^(0x[0-9a-f]+|\+\d+|-\d+|\*) (\S+) (\d+)", line)
    if not m:
        continue
    a = m.group(1)
    if a.startswith("0x"):
        cur = int(a, 16)
    elif a[0] == "+":
        cur += int(a[1:])
    elif a[0] == "-":
        cur -= int(a[1:])
    if skip:
        skip = False
        continue
    cost[cur] = cost.get(cur, 0) + int(m.group(3))
    total += int(m.group(3))
dis = subprocess.run(["objdump", "-d", "--no-show-raw-insn", exe], capture_output=True, text=True).stdout
lines, fn, fns = [], None, {}
for l in dis.splitlines():
    m = re.match(r"^[0-9a-f]+ <(.*)>:$", l)
    if m:
        fn = m.group(1)
        continue
    m = re.match(r"\s+([0-9a-f]+):\s+(.*)", l)
    if m:
        lines.append((int(m.group(1), 16), m.group(2), fn))
best = max((0x108000, 0, 0x400000), key=lambda off: sum(1 for a, _, _ in lines if a + off in cost))
made = freed = 0
for a, t, f in lines:
    c = cost.get(a + best, 0)
    if not c:
        continue
    fns[f] = fns.get(f, 0) + c
    m = re.match(r"incq\s+0x([0-9a-f]+)\(%r", t)
    if m and (f or "").startswith(("_DV", "dovy_entry")):
        off = int(m.group(1), 16)
        if 0x198 <= off < 0x220:
            made += c
        elif 0x220 <= off < 0x2a8:
            freed += c
inside = sum(fns.values())
drop = sum(c for f, c in fns.items() if f and "drop$$" in f)
rt = {f: c for f, c in fns.items() if f and not f.startswith(("_DV", "dovy_entry"))}
alloc = sum(c for f, c in rt.items() if re.search(r"alloc|refill|grow|reserve|4take|resize|push", f) and not re.search(r"dealloc|free", f))
free = sum(c for f, c in rt.items() if re.search(r"dealloc|free|release|drop|cycles|collect|spill", f))
other = sum(rt.values()) - alloc - free
def row(name, v):
    print("%-9s %9.1f %5.1f%%" % (name, v / 1e6, 100 * v / total))
print("%-9s %9.1f" % ("all", total / 1e6))
row("made", made * 12); row("freed", freed * 8); row("drop", drop)
row("rt alloc", alloc); row("rt free", free); row("rt other", other)
print("blocks made inline %d, freed inline %d" % (made, freed))
top = sorted(rt.items(), key=lambda x: -x[1])[:8]
for f, c in top:
    if c > total / 200:
        print("   %9.1f %s" % (c / 1e6, f[:90]))
