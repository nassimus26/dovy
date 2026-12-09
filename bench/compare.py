# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Run every benchmark of manifest.toml in every language it is written in.

Each benchmark directory holds `main.dovy` and the same program in other
languages: `reference.c`, `main.rs`, `main.go`, `Main.java`, `main.py`,
`main.js`, `main.php`. This script builds each one with the usual release
settings of its language, checks that every language prints the same
results as Dovy (within the benchmark's precision), times them, records
their peak memory, and writes a Markdown report.

    python3 bench/compare.py [--quick] [--runs N] [--only name,...] [--out FILE]

A language whose tools are missing is skipped and named in the report.
Nothing is hidden: every program, its build command and its result are in
the report, losses included.
"""

import argparse
import datetime
import math
import os
import platform
import re
import shutil
import subprocess
import sys
import time
import tomllib

ROOT = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(ROOT)

# Each tool can be pointed at a specific install with an environment
# variable (BENCH_CLANG=/opt/clang-23/bin/clang, ...); the default is the
# one on PATH. Results only mean something against the latest release of
# each language, so the report names the exact version that ran.
def tool(name, default):
    return os.environ.get("BENCH_" + name.upper(), default)


CLANG, RUSTC, GO, JAVAC, JAVA, NODE, PHP, PYTHON = (
    tool("clang", "clang"), tool("rustc", "rustc"), tool("go", "go"), tool("javac", "javac"),
    tool("java", "java"), tool("node", "node"), tool("php", "php"), tool("python", "python3"))

# How each language is built and run: (file, name, build, run). `build`
# and `run` are lists in which {src}, {dir} and {out} are replaced; a build
# of None means the source runs as it is.
LANGUAGES = [
    ("main.dovy", "Dovy", None, None),  # built by `dovy build --release`, below
    ("reference.c", "C", [CLANG, "-O3", "-ffp-contract=off", "{src}", "-o", "{out}", "-lm"], ["{out}"]),
    ("main.rs", "Rust", [RUSTC, "-C", "opt-level=3", "-C", "codegen-units=1", "-C", "panic=abort", "{src}", "-o", "{out}"], ["{out}"]),
    ("main.go", "Go", [GO, "build", "-o", "{out}", "{src}"], ["{out}"]),
    ("Main.java", "Java", [JAVAC, "-d", "{dir}", "{src}"], [JAVA, "-cp", "{dir}", "Main"]),
    ("main.js", "JavaScript", None, [NODE, "{src}"]),
    ("main.php", "PHP", None, [PHP, "-d", "memory_limit=-1", "{src}"]),
    ("main.py", "Python", None, [PYTHON, "{src}"]),
]

# Settings that change what a runtime does must not leak in from the
# environment (a JVM picks up _JAVA_OPTIONS, for one).
for var in ("_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "GOFLAGS", "RUSTFLAGS", "NODE_OPTIONS", "PYTHONOPTIMIZE"):
    os.environ.pop(var, None)


def first_line(cmd, pattern):
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return "?"
    m = re.search(pattern, p.stdout + p.stderr)
    return m.group(1) if m else "?"


def versions(dovy):
    """The exact version of every toolchain, and how each is built."""
    return {
        "Dovy": (first_line([dovy, "--version"], r"dovy ([\w.\-]+)"), "dovy build --release"),
        "C": ("clang " + first_line([CLANG, "--version"], r"clang version ([\d.]+)"), "-O3 -ffp-contract=off"),
        "Rust": ("rustc " + first_line([RUSTC, "--version"], r"rustc ([\d.]+)"), "-C opt-level=3 -C codegen-units=1 -C panic=abort"),
        "Go": ("go " + first_line([GO, "version"], r"go version go([\d.]+)"), "go build"),
        "Java": ("OpenJDK " + first_line([JAVA, "-version"], r'version "([\d.]+)'), "javac, HotSpot C2 JIT"),
        "JavaScript": ("Node.js " + first_line([NODE, "--version"], r"v([\d.]+)"), "V8 JIT"),
        "PHP": ("PHP " + first_line([PHP, "-v"], r"PHP ([\d.]+)"), "php CLI, no JIT, no memory limit"),
        "Python": ("CPython " + first_line([PYTHON, "-V"], r"Python ([\d.]+)"), "python3"),
    }


def numbers(text):
    """The output as a list of tokens, numbers parsed."""
    out = []
    for tok in text.split():
        try:
            out.append(float(tok))
        except ValueError:
            out.append(tok)
    return out


def same(a, b, relative):
    a, b = numbers(a), numbers(b)
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if isinstance(x, float) and isinstance(y, float):
            if x != y and abs(x - y) > relative * max(abs(x), abs(y)):
                return False
        elif x != y:
            return False
    return True


TIMEOUT = 120


def run_once(cmd, cwd):
    """Wall time in seconds and the output."""
    start = time.perf_counter()
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        out, err = p.communicate(timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        p.kill()
        p.communicate()
        raise RuntimeError(f"took more than {TIMEOUT} s")
    status = p.returncode
    wall = time.perf_counter() - start
    if status != 0:
        raise RuntimeError(f"{' '.join(cmd)} exited with {status}: {err.decode(errors='replace')[:500]}")
    return wall, out.decode()


# A small C program that runs a command and prints its peak resident
# memory: measured from Python, a child would count the memory of the
# Python process it was forked from.
PEAK_C = r"""
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>
int main(int argc, char **argv) {
    pid_t pid = fork();
    if (pid == 0) {
        freopen("/dev/null", "w", stdout);
        execvp(argv[1], argv + 1);
        _exit(127);
    }
    int status;
    struct rusage u;
    wait4(pid, &status, 0, &u);
#ifdef __APPLE__
    printf("%ld\n", u.ru_maxrss / 1024);
#else
    printf("%ld\n", u.ru_maxrss);
#endif
    return 0;
}
"""


def peak_tool(work):
    exe = os.path.join(work, "peak")
    if not os.path.exists(exe):
        src = os.path.join(work, "peak.c")
        open(src, "w").write(PEAK_C)
        subprocess.run(["cc", "-O2", src, "-o", exe], check=True)
    return exe


def peak_memory(cmd, cwd, work):
    """Peak resident memory of one run, in MiB."""
    out = subprocess.run([peak_tool(work)] + cmd, cwd=cwd, capture_output=True, check=True).stdout
    return int(out.split()[-1]) / 1024


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--quick", action="store_true", help="the small sizes, one run each")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--only", default="")
    ap.add_argument("--out", default="")
    ap.add_argument("--json", default="", help="also write the results as JSON, for bench/chart.py")
    ap.add_argument("--render", default="", help="only write the report of an earlier run's JSON")
    ap.add_argument("--merge", default="",
                    help="a JSON of an earlier run: its benchmarks not run now are kept, and the report covers all")
    ap.add_argument("--dovy", default=os.path.join(REPO, "target", "release", "dovy"))
    args = ap.parse_args()

    with open(os.path.join(ROOT, "manifest.toml"), "rb") as f:
        manifest = tomllib.load(f)
    only = {s for s in args.only.split(",") if s}
    runs = 1 if args.quick else args.runs
    if args.render:
        import json
        old = json.load(open(args.render))
        VERSIONS.clear()
        VERSIONS.update({k: (v["version"], v["build"]) for k, v in old["versions"].items()})
        rows = [(b["name"], b["size"], [(r["language"], r["seconds"], r["mib"], r["note"]) for r in b["results"]])
                for b in old["benchmarks"]]
        report = render(rows, {}, old["runs"], old.get("date"), old.get("machine"))
        if args.out:
            with open(args.out, "w") as f:
                f.write(report)
        print(report)
        return
    VERSIONS.update(versions(args.dovy))
    work = os.path.join(REPO, "target", "bench-compare")
    os.makedirs(work, exist_ok=True)

    rows = []  # (bench, size, [(label, seconds or None, mib or None, note)])
    skipped = {}
    for bench in manifest["bench"]:
        name = bench["name"]
        if only and name not in only:
            continue
        size = bench["quick_size"] if args.quick else bench.get("compare_size", bench["size"])
        relative = bench["precision"]["relative"]
        src_dir = os.path.join(ROOT, bench["dir"])
        out_dir = os.path.join(work, name)
        os.makedirs(out_dir, exist_ok=True)
        results = []
        expected = None
        for file, label, build, run in LANGUAGES:
            src = os.path.join(src_dir, file)
            if not os.path.exists(src):
                continue
            exe = (build or run or ["dovy"])[0]
            if file != "main.dovy" and shutil.which(exe) is None:
                skipped[label] = f"`{exe}` not found"
                continue
            sub = {"{src}": src, "{dir}": out_dir, "{out}": os.path.join(out_dir, file.replace(".", "_"))}
            fill = lambda cmd: [sub.get(a, a) for a in cmd]
            try:
                if file == "main.dovy":
                    text = open(src).read()
                    sized = os.path.join(out_dir, "main.dovy")
                    text = re.sub(r"const SIZE: Int = \d+", f"const SIZE: Int = {size}", text, count=1)
                    open(sized, "w").write(text)
                    exe = os.path.join(out_dir, "dovy_main")
                    subprocess.run([args.dovy, "build", "--release", sized, "-o", exe], check=True, capture_output=True)
                    cmd = [exe]
                else:
                    if build:
                        subprocess.run(fill(build), check=True, capture_output=True, cwd=out_dir)
                    cmd = fill(run) + [str(size)]
                # One warm-up run, which also gives the output to check.
                _, out = run_once(cmd, out_dir)
                if expected is None:
                    expected = out
                elif not same(expected, out, relative):
                    results.append((label, None, None, "different result: " + " ".join(out.split())[:80]))
                    continue
                times = [run_once(cmd, out_dir)[0] for _ in range(runs)]
                results.append((label, min(times), peak_memory(cmd, out_dir, work), ""))
            except RuntimeError as e:
                if "more than" in str(e):
                    results.append((label, None, None, str(e)))
                else:
                    results.append((label, None, None, "failed: " + str(e)[:120].replace("\n", " ")))
            except subprocess.CalledProcessError as e:
                detail = getattr(e, "stderr", b"") or b""
                results.append((label, None, None, "failed: " + (detail.decode(errors="replace") or str(e))[:120].replace("\n", " ")))
            print(f"{name}: {label}: {results[-1][1] if results else ''}", file=sys.stderr)
        rows.append((name, size, results))

    if args.merge:
        import json
        old = json.load(open(args.merge))
        fresh = {name for name, _, _ in rows}
        kept = [(b["name"], b["size"], [(r["language"], r["seconds"], r["mib"], r["note"]) for r in b["results"]])
                for b in old["benchmarks"] if b["name"] not in fresh]
        order = [b["name"] for b in old["benchmarks"]]
        rows = sorted(kept + rows, key=lambda r: order.index(r[0]) if r[0] in order else len(order))
    report = render(rows, skipped, runs)
    if args.out:
        with open(args.out, "w") as f:
            f.write(report)
    print(report)
    if args.json:
        import json
        data = {"date": str(datetime.date.today()), "machine": machine_name(), "runs": runs,
                "versions": {k: {"version": v, "build": b} for k, (v, b) in VERSIONS.items()},
                "benchmarks": [{"name": n, "size": s, "results": [
                    {"language": l, "seconds": t, "mib": m, "note": note} for l, t, m, note in res]}
                    for n, s, res in rows]}
        with open(args.json, "w") as f:
            json.dump(data, f, indent=1)


def machine_name():
    cpu = "?"
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        cpu = platform.processor() or "?"
    return f"{platform.system()} {platform.machine()}, {cpu}, {os.cpu_count()} cores"


VERSIONS = {}


def render(rows, skipped, runs, date=None, machine=None):
    machine = machine or machine_name()
    date = date or datetime.date.today()
    lines = [
        f"# Benchmarks across languages",
        "",
        f"Measured on {date} ({machine}), best of {runs} runs after a warm-up run,"
        " wall time including start-up. Each program does the same work in each language and every"
        " language printed the same results as Dovy. Peak memory is the resident set of one run."
        " Generated by `bench/compare.py`; the programs are in `bench/`.",
        "",
        "Toolchains (each the latest stable release on the day of the run):",
        "",
    ] + [f"- {k}: {v} ({b})" for k, (v, b) in VERSIONS.items()] + [""]
    labels = []
    for _, _, results in rows:
        for label, *_ in results:
            if label not in labels:
                labels.append(label)
    head = lambda l: f"{l} ({VERSIONS[l][0]})" if l in VERSIONS and l != "Dovy" else l
    # Programs written in only one other language (C) are shown apart:
    # a mean over them and over the others together would compare unlike
    # sets.
    alone = [r for r in rows if len(r[2]) < 4]
    rows = [r for r in rows if len(r[2]) >= 4]
    lines.append("| Benchmark | " + " | ".join(map(head, labels)) + " |")
    lines.append("|---|" + "---|" * len(labels))
    ratios = {l: [] for l in labels}
    for name, size, results in rows:
        by = {r[0]: r for r in results}
        dovy = by.get("Dovy")
        cells = []
        for l in labels:
            r = by.get(l)
            if r is None:
                cells.append("")
            elif r[1] is None:
                cells.append(f"> {TIMEOUT} s" if "more than" in r[3] else "✗")
            else:
                rel = ""
                if dovy and dovy[1]:
                    ratio = r[1] / dovy[1]
                    ratios[l].append(ratio)
                    rel = " (1.00x)" if l == "Dovy" else f" ({ratio:.2f}x)"
                cells.append(f"{r[1]:.3f} s{rel}")
        lines.append(f"| {name} ({size}) | " + " | ".join(cells) + " |")
    lines.append(
        "| **Geometric mean, time relative to Dovy** | "
        + " | ".join(
            f"**{math.exp(sum(map(math.log, v)) / len(v)):.2f}x**" if v else "" for v in ratios.values()
        )
        + " |"
    )
    lines += ["", "A figure above 1.00x means that language took longer than Dovy."]
    if alone:
        lines += ["", "Programs measured against C only:", "", "| Benchmark | Dovy | " + head("C") + " |", "|---|---|---|"]
        for name, size, results in alone:
            by = {r[0]: r for r in results}
            d, c = by.get("Dovy"), by.get("C")
            if d and c and d[1] and c[1]:
                lines.append(f"| {name} ({size}) | {d[1]:.3f} s | {c[1]:.3f} s ({c[1] / d[1]:.2f}x) |")
    lines += ["", "Peak memory (MiB):", ""]
    lines.append("| Benchmark | " + " | ".join(labels) + " |")
    lines.append("|---|" + "---|" * len(labels))
    for name, size, results in rows:
        by = {r[0]: r for r in results}
        lines.append(f"| {name} | " + " | ".join(
            (f"{by[l][2]:.1f}" if by.get(l) and by[l][2] is not None else "") for l in labels) + " |")
    notes = [f"- {name}, {r[0]}: {r[3]}" for name, _, results in rows for r in results if r[3]]
    if notes or skipped:
        lines += ["", "Notes:", ""] + notes + [f"- {l} skipped: {why}" for l, why in skipped.items()]
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    main()
