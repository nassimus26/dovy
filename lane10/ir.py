#!/usr/bin/env python3
"""Instructions executed (callgrind) by the benchmark programs, per compiler.

    lane10/ir.py OUT TAG=path/to/dovy [TAG=...] [-- name name ...]

Builds every program of lane10/sizes.txt with each compiler into
OUT/TAG/NAME/ (kept: delete the folder to build again), builds the C form
once into OUT/C/NAME, runs all under callgrind, four at a time, and prints
millions of instructions, C first, then each compiler and its ratio to the
first one. A program whose output differs from the first compiler's shows
BAD. Set CLANG to name the clang for C (the Dovy builds take the one on PATH,
or DOVY_CLANG). `TAG=path@nocow,norc` builds through lane10/abl/clang, which
rewrites the program's IR first: `nocow` no list is ever shared, `norc` no
counting of holders and no freeing, `nonull` a list read or written by index
is never the empty one. These are upper bounds of what the checks cost, not
builds anyone may ship.
"""
import concurrent.futures as cf, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
BENCH = os.path.join(os.path.dirname(HERE), "bench")
CLANG = os.environ.get("CLANG", "clang")


def programs(only):
    out = []
    for line in open(os.path.join(HERE, "sizes.txt")):
        p = line.split("#")[0].split()
        if p and (not only or p[0] in only):
            out.append((p[0], p[1], p[2], p[3] if len(p) > 3 else "best"))
    return out


def build(out, tag, dovy, prog):
    name, d, size, form = prog
    folder = os.path.join(out, tag, name)
    exe = os.path.join(folder, "run")
    if os.path.exists(exe):
        return exe
    os.makedirs(folder, exist_ok=True)
    src = os.path.join(BENCH, d)
    if tag == "C":
        c = os.path.join(src, "best.c")
        c = c if os.path.exists(c) else os.path.join(src, "reference.c")
        r = subprocess.run([CLANG, "-O3", "-march=x86-64-v3", c, "-o", exe, "-lm", "-lpthread"], capture_output=True, text=True)
    else:
        f = os.path.join(src, "best.dovy")
        f = f if form == "best" and os.path.exists(f) else os.path.join(src, "main.dovy")
        text = re.sub(r"const SIZE: Int = \d+", f"const SIZE: Int = {size}", open(f).read(), count=1)
        open(os.path.join(folder, "main.dovy"), "w").write(text)
        env = dict(os.environ)
        if "@" in dovy:
            dovy, env["ABL"] = dovy.split("@", 1)
            env["DOVY_CLANG"] = os.path.join(HERE, "abl", "clang")
            env["ABL_LOG"] = os.path.join(folder, "abl.log")
        r = subprocess.run([dovy, "build", "--release", "--cpu", "x86-64-v3", os.path.join(folder, "main.dovy"), "-o", exe], capture_output=True, text=True, env=env)
    if not os.path.exists(exe):
        sys.stderr.write(f"{tag} {name}: build failed\n{r.stderr[-600:]}\n")
        return None
    return exe


def count(exe, size, is_c):
    if exe is None:
        return None, None
    cmd = ["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null", exe] + ([size] if is_c else [])
    r = subprocess.run(cmd, capture_output=True, text=True)
    m = re.search(r"Collected : (\d+)", r.stderr)
    return (int(m.group(1)) if m else None), r.stdout


def main():
    args = sys.argv[1:]
    only = set()
    if "--" in args:
        only = set(args[args.index("--") + 1:])
        args = args[:args.index("--")]
    out = os.path.abspath(args[0])
    tags = [a.split("=", 1) for a in args[1:]]
    progs = programs(only)
    jobs = [("C", None, p) for p in progs] + [(t, d, p) for t, d in tags for p in progs]

    def job(j):
        tag, dovy, p = j
        return (tag, p[0]), count(build(out, tag, dovy, p), p[2], tag == "C")

    with cf.ThreadPoolExecutor(int(os.environ.get("JOBS", "4"))) as ex:
        res = dict(ex.map(job, jobs))
    print("%-20s %9s " % ("millions", "C") + " ".join("%9s %6s" % (t[:9], "ratio") for t, _ in tags))
    for p in progs:
        n = p[0]
        c = res[("C", n)][0]
        base, text = res[(tags[0][0], n)]
        row = "%-20s %9s " % (n, "%.1f" % (c / 1e6) if c else "n/a")
        for t, _ in tags:
            v, o = res[(t, n)]
            if v is None:
                row += "       n/a        "
            elif o != text:
                row += "       BAD        "
            else:
                row += "%9.1f %6.3f " % (v / 1e6, v / base if base else 0)
        print(row, flush=True)


main()
