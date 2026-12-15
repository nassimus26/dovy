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


CLANG, RUSTC, GO, JAVAC, JAVA, NODE, PHP, PYTHON, DOTNET, ZIG, MK = (
    tool("clang", "clang"), tool("rustc", "rustc"), tool("go", "go"), tool("javac", "javac"),
    tool("java", "java"), tool("node", "node"), tool("php", "php"), tool("python", "python3"),
    tool("dotnet", "dotnet"), tool("zig", "zig"), tool("mk", "mk"))

# C# programs are one file each, built by the project file beside this
# script: a release build, run by the runtime with its defaults (tiered
# JIT, the workstation collector).
CSPROJ = os.path.join(ROOT, "csharp.csproj")

# How each language is built and run: (file, name, build, run). `build`
# and `run` are lists in which {src}, {dir} and {out} are replaced; a build
# of None means the source runs as it is.
LANGUAGES = [
    ("main.dovy", "Dovy", None, None),  # built by `dovy build --release`, below
    ("reference.c", "C", [CLANG, "-O3", "-ffp-contract=off", "{src}", "-o", "{out}", "-lm"], ["{out}"]),
    # The C reference with the overflow checks Dovy's arithmetic makes,
    # where a benchmark has one: it tells the cost of the checks from the
    # cost of the code around them.
    ("reference_checked.c", "C, checked", [CLANG, "-O3", "-ffp-contract=off", "{src}", "-o", "{out}", "-lm"], ["{out}"]),
    ("main.rs", "Rust", [RUSTC, "-C", "opt-level=3", "-C", "codegen-units=1", "-C", "panic=abort", "{src}", "-o", "{out}"], ["{out}"]),
    ("main.go", "Go", [GO, "build", "-o", "{out}", "{src}"], ["{out}"]),
    # Zig: ReleaseFast (no safety checks), libc's allocator, the baseline
    # CPU like every other column. Written for Zig 0.16 and later
    # (`std.process.Init`, `std.Io`).
    ("main.zig", "Zig", [ZIG, "build-exe", "-O", "ReleaseFast", "-mcpu=baseline", "-lc", "{src}",
                         "-femit-bin={out}", "--cache-dir", "{dir}/zig-cache"], ["{out}"]),
    # Mk (github.com/zerodayokay/Mk-Lang): its release profile, through the
    # LLVM it finds (MK_LLVM names the directory), the target's baseline CPU.
    ("main.mk", "Mk", [MK, "build", "-release", "-no-cache", "{src}", "-o", "{out}"], ["{out}"]),
    ("Main.java", "Java", [JAVAC, "-d", "{dir}", "{src}"], [JAVA, "-cp", "{dir}", "Main"]),
    ("Program.cs", "C#", [DOTNET, "build", "-c", "Release", "-o", "{dir}/cs", CSPROJ, "-p:Src={src}",
                          "-p:BaseIntermediateOutputPath={dir}/csobj/", "-p:MSBuildProjectExtensionsPath={dir}/csobj/"],
     ["{dir}/cs/bench"]),
    ("main.js", "JavaScript", None, [NODE, "{src}"]),
    ("main.php", "PHP", None, [PHP, "-d", "memory_limit=-1", "{src}"]),
    ("main.py", "Python", None, [PYTHON, "{src}"]),
]

# Settings that change what a runtime does must not leak in from the
# environment (a JVM picks up _JAVA_OPTIONS, for one).
os.environ["DOTNET_CLI_TELEMETRY_OPTOUT"] = "1"
os.environ["DOTNET_NOLOGO"] = "1"
for var in ("DOTNET_TieredPGO", "DOTNET_TieredCompilation", "DOTNET_gcServer", "DOTNET_ReadyToRun", "_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "GOFLAGS", "RUSTFLAGS", "NODE_OPTIONS", "PYTHONOPTIMIZE"):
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
        "Zig": ("zig " + first_line([ZIG, "version"], r"([\d.]+)"), "-O ReleaseFast -mcpu=baseline -lc"),
        "Mk": ("mk " + first_line([MK, "version"], r"mk ([\d.]+)") + ", LLVM " + first_line([MK, "version"], r"LLVM ([\d.]+)"),
               "mk build -release"),
        "Java": ("OpenJDK " + first_line([JAVA, "-version"], r'version "([\d.]+)'), "javac, HotSpot C2 JIT"),
        "C#": (".NET " + first_line([DOTNET, "--version"], r"([\d.]+)"), "dotnet build -c Release, tiered JIT"),
        "JavaScript": ("Node.js " + first_line([NODE, "--version"], r"v([\d.]+)"), "V8 JIT"),
        "PHP": ("PHP " + first_line([PHP, "-v"], r"PHP ([\d.]+)"), "php CLI, no JIT, no memory limit"),
        "Python": ("CPython " + first_line([PYTHON, "-V"], r"Python ([\d.]+)"), "python3"),
    }


INTEGER = re.compile(r"[+-]?\d+")


def numbers(text):
    """The output as a list of tokens, numbers parsed: an integer stays
    an integer of any size, so that it is compared exactly."""
    out = []
    for tok in text.split():
        if INTEGER.fullmatch(tok):
            out.append(int(tok))
            continue
        try:
            out.append(float(tok))
        except ValueError:
            out.append(tok)
    return out


def same(a, b, relative):
    """Whether two outputs agree: integers and text exactly, floats within
    the benchmark's relative precision. A number that is not finite agrees
    only with the same one (NaN with NaN, an infinity with itself)."""
    a, b = numbers(a), numbers(b)
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if isinstance(x, float) or isinstance(y, float):
            if isinstance(x, str) or isinstance(y, str):
                return False
            if isinstance(x, int) and isinstance(y, int):
                return False
            x, y = float(x), float(y)
            if math.isnan(x) or math.isnan(y):
                if not (math.isnan(x) and math.isnan(y)):
                    return False
            elif math.isinf(x) or math.isinf(y):
                if x != y:
                    return False
            elif x != y and abs(x - y) > relative * max(abs(x), abs(y)):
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
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--only", default="")
    ap.add_argument("--languages", default="",
                    help="only these columns, by name (Dovy,C,Rust,Zig...); Dovy and C are always run, as the output check and the reference")
    ap.add_argument("--out", default="")
    ap.add_argument("--json", default="", help="also write the results as JSON, for bench/chart.py")
    ap.add_argument("--render", default="", help="only write the report of an earlier run's JSON")
    ap.add_argument("--merge", default="",
                    help="a JSON of an earlier run: its benchmarks not run now are kept, and the report covers all")
    ap.add_argument("--builds", default="",
                    help="time the build of every program of this JSON of an earlier run, and write the JSON and report again")
    ap.add_argument("--no-builds", action="store_true",
                    help="with --json, do not time the builds after the run (they are timed by default)")
    ap.add_argument("--dovy", default=os.path.join(REPO, "target", "release", "dovy"))
    args = ap.parse_args()

    with open(os.path.join(ROOT, "manifest.toml"), "rb") as f:
        manifest = tomllib.load(f)
    SUITES.update({b["name"]: b["suite"] for b in manifest["bench"]})
    LIBRARY_BOUND.update({b["name"]: b["library"] for b in manifest["bench"] if "library" in b})
    only = {s for s in args.only.split(",") if s}
    if args.languages:
        keep = {s.strip() for s in args.languages.split(",") if s.strip()} | {"Dovy", "C"}
        LANGUAGES[:] = [l for l in LANGUAGES if l[1] in keep]
    runs = 1 if args.quick else args.runs
    if args.builds:
        import json
        old = json.load(open(args.builds))
        time_builds(args, manifest, old)
        with open(args.builds, "w") as f:
            json.dump(old, f, indent=1)
        args.render = args.builds
    if args.render:
        import json
        old = json.load(open(args.render))
        VERSIONS.clear()
        VERSIONS.update({k: (v["version"], v["build"]) for k, v in old["versions"].items()})
        rows = [(b["name"], b["size"], [(r["language"], r["seconds"], r["mib"], r["note"]) for r in b["results"]])
                for b in old["benchmarks"]]
        keep_samples(old, set())
        keep_builds(old)
        report = render(rows, {}, old["runs"], old.get("date"), old.get("machine"), old.get("commit"),
                        old.get("figure", "best"))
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
        # The runtime and collections suites are written in Dovy and C
        # only, for the gates: they are not part of the comparison.
        if not bench.get("compare", True):
            continue
        size = bench["quick_size"] if args.quick else bench.get("compare_size", bench["size"])
        relative = bench["precision"]["relative"]
        src_dir = os.path.join(ROOT, bench["dir"])
        out_dir = os.path.join(work, name)
        os.makedirs(out_dir, exist_ok=True)
        results = []
        expected = None
        ready = []  # (label, command), built and checked
        for file, label, build, run in LANGUAGES:
            src = os.path.join(src_dir, file)
            if not os.path.exists(src):
                continue
            exe = (build or run or ["dovy"])[0]
            if file != "main.dovy" and shutil.which(exe) is None:
                skipped[label] = f"`{exe}` not found"
                continue
            sub = {"{src}": src, "{dir}": out_dir, "{out}": os.path.join(out_dir, file.replace(".", "_"))}
            def fill(cmd):
                out = []
                for a in cmd:
                    for k, v in sub.items():
                        a = a.replace(k, v)
                    out.append(a)
                return out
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
                        extra = bench.get("libs", []) if file.endswith(".c") else []
                        subprocess.run(fill(build) + extra, check=True, capture_output=True, cwd=out_dir)
                    cmd = fill(run) + [str(size)]
                # One warm-up run, which also gives the output to check.
                _, out = run_once(cmd, out_dir)
                if expected is None:
                    expected = out
                elif not same(expected, out, relative):
                    results.append((label, None, None, "different result: " + " ".join(out.split())[:80]))
                    continue
                ready.append((label, cmd))
                continue
            except RuntimeError as e:
                if "more than" in str(e):
                    results.append((label, None, None, str(e)))
                else:
                    results.append((label, None, None, "failed: " + str(e)[:120].replace("\n", " ")))
            except subprocess.CalledProcessError as e:
                detail = getattr(e, "stderr", b"") or b""
                results.append((label, None, None, "failed: " + (detail.decode(errors="replace") or str(e))[:120].replace("\n", " ")))
            print(f"{name}: {label}: {results[-1][3] if results else ''}", file=sys.stderr)
        # The timed runs take turns, one run of each language a round, so
        # that a slow minute of a shared machine falls on all of them.
        times = {label: [] for label, _ in ready}
        failed = {}
        for _ in range(runs):
            for label, cmd in ready:
                if label in failed:
                    continue
                try:
                    times[label].append(run_once(cmd, out_dir)[0])
                except RuntimeError as e:
                    failed[label] = str(e) if "more than" in str(e) else "failed: " + str(e)[:120].replace("\n", " ")
        for label, cmd in ready:
            if label in failed:
                results.append((label, None, None, failed[label]))
                continue
            SAMPLES[(name, label)] = times[label]
            # The published figure is the median (27.9): the best run
            # flatters whichever side varies more.
            results.append((label, median(times[label]), peak_memory(cmd, out_dir, work), ""))
            print(f"{name}: {label}: {median(times[label]):.3f} s", file=sys.stderr)
        order = [l for _, l, _, _ in LANGUAGES]
        results.sort(key=lambda r: order.index(r[0]))
        rows.append((name, size, results))

    if args.merge:
        import json
        old = json.load(open(args.merge))
        fresh = {name for name, _, _ in rows}
        # An earlier run that published its best runs is brought to
        # medians from its samples, so one report holds one kind of figure.
        best = old.get("figure", "best") != "median"
        middle = lambda r: median(r["samples"]) if best and r.get("samples") and r["seconds"] is not None else r["seconds"]
        kept = [(b["name"], b["size"], [(r["language"], middle(r), r["mib"], r["note"]) for r in b["results"]])
                for b in old["benchmarks"] if b["name"] not in fresh]
        keep_samples(old, fresh)
        keep_builds(old, fresh)
        order = [b["name"] for b in old["benchmarks"]]
        rows = sorted(kept + rows, key=lambda r: order.index(r[0]) if r[0] in order else len(order))
    report = render(rows, skipped, runs)
    if args.out:
        with open(args.out, "w") as f:
            f.write(report)
    print(report)
    if args.json:
        import json
        # `seconds` is the published figure, the median of the timed runs
        # (`figure` says so: results written before it was added hold the
        # best run); `samples` are all the timed runs, in the order they ran.
        data = {"date": str(datetime.date.today()), "machine": machine_name(), "runs": runs,
                "figure": "median",
                "commit": commit(),
                "versions": {k: {"version": v, "build": b} for k, (v, b) in VERSIONS.items()},
                "benchmarks": [{"name": n, "size": s, "suite": SUITES.get(n, ""), "results": [
                    {"language": l, "seconds": t, "mib": m, "note": note,
                     **({"build": BUILDS[(n, l)]} if (n, l) in BUILDS else {}),
                     **({"samples": SAMPLES[(n, l)], "median": median(SAMPLES[(n, l)])} if (n, l) in SAMPLES else {})}
                    for l, t, m, note in res]}
                    for n, s, res in rows]}
        with open(args.json, "w") as f:
            json.dump(data, f, indent=1)
        # The build times are part of every published run (the site's
        # Build time view reads them): timed now, once the timed runs are
        # over, so that no build competes with them.
        if not args.no_builds and not args.only:
            cmd = [sys.executable, os.path.abspath(__file__), "--builds", args.json, "--dovy", args.dovy]
            if args.out:
                cmd += ["--out", args.out]
            subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)


# Every timed run of each program: (benchmark, language) -> seconds.
SAMPLES = {}

# How long each program takes to build: (benchmark, language) -> seconds.
BUILDS = {}
BUILT = ["Dovy", "C", "Rust", "Go", "Zig", "Mk", "Java", "C#"]
# Languages with no build: what is timed for them is a run at the smallest
# size, from launch to the output, with no cache of an earlier run (none
# of the three keeps one for a script given on the command line).
STARTED = ["JavaScript", "PHP", "Python"]


def keep_builds(old, fresh=()):
    for b in old["benchmarks"]:
        if b["name"] in fresh:
            continue
        for r in b["results"]:
            if r.get("build") is not None:
                BUILDS[(b["name"], r["language"])] = r["build"]


def time_builds(args, manifest, data):
    """Time the build of each program in the languages that have one: the
    best of two builds from the program's source alone, with the
    toolchain's own libraries already built, as after a first build on
    the machine. Nothing of an earlier build of the program is reused: a
    C# build starts without its output folders, and a Go build gets a
    source that differs by a comment, which its build cache has not seen."""
    import time
    work = os.path.join(REPO, "target", "bench-compare")
    sizes = {b["name"]: b["size"] for b in data["benchmarks"]}
    for bench in manifest["bench"]:
        name = bench["name"]
        entry = next((b for b in data["benchmarks"] if b["name"] == name), None)
        if entry is None:
            continue
        src_dir = os.path.join(ROOT, bench["dir"])
        out_dir = os.path.join(work, name, "build")
        for file, label, build, run in LANGUAGES:
            src = os.path.join(src_dir, file)
            result = next((r for r in entry["results"] if r["language"] == label), None)
            if label not in BUILT + STARTED or result is None or not os.path.exists(src):
                continue
            best = None
            for turn in range(2):
                shutil.rmtree(out_dir, ignore_errors=True)
                os.makedirs(out_dir)
                if label in STARTED:
                    cmd = [a.replace("{src}", src) for a in run] + [str(bench["quick_size"])]
                elif label == "Dovy":
                    text = re.sub(r"const SIZE: Int = \d+", f"const SIZE: Int = {sizes[name]}", open(src).read(), count=1)
                    src_now = os.path.join(out_dir, "main.dovy")
                    open(src_now, "w").write(text)
                    cmd = [args.dovy, "build", "--release", src_now, "-o", os.path.join(out_dir, "dovy_main")]
                else:
                    src_now = src
                    if label == "Go":
                        src_now = os.path.join(out_dir, "main.go")
                        open(src_now, "w").write(open(src).read() + f"\n// build {time.time_ns()}\n")
                    sub = {"{src}": src_now, "{dir}": out_dir, "{out}": os.path.join(out_dir, "program")}
                    cmd = []
                    for a in build:
                        for k, v in sub.items():
                            a = a.replace(k, v)
                        cmd.append(a)
                start = time.perf_counter()
                subprocess.run(cmd, check=True, capture_output=True, cwd=out_dir)
                took = time.perf_counter() - start
                best = took if best is None else min(best, took)
            result["build"] = round(best, 3)
            print(f"{name}: {label}: built in {best:.3f} s", file=sys.stderr)


def median(xs):
    xs = sorted(xs)
    mid = len(xs) // 2
    return xs[mid] if len(xs) % 2 else (xs[mid - 1] + xs[mid]) / 2


def keep_samples(old, fresh):
    """The samples of an earlier run's JSON, for the benchmarks not run now."""
    for b in old["benchmarks"]:
        if b["name"] in fresh:
            continue
        for r in b["results"]:
            if r.get("samples"):
                SAMPLES[(b["name"], r["language"])] = r["samples"]


def commit():
    """The commit of the compiler that ran, marked when the tree differs."""
    try:
        head = subprocess.run(["git", "-C", REPO, "rev-parse", "--short", "HEAD"], capture_output=True, text=True, timeout=30)
        dirty = subprocess.run(["git", "-C", REPO, "status", "--porcelain", "--untracked-files=no"],
                               capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return "?"
    if head.returncode != 0:
        return "?"
    return head.stdout.strip() + (" with local changes" if dirty.stdout.strip() else "")


def machine_name():
    cpu = "?"
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        cpu = platform.processor() or "?"
    if platform.system() == "Darwin":
        try:
            cpu = subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True,
                                 timeout=30).stdout.strip() or cpu
        except (OSError, subprocess.TimeoutExpired):
            pass
    return f"{platform.system()} {platform.machine()}, {cpu}, {os.cpu_count()} cores"


VERSIONS = {}

# The suite of each benchmark, from the manifest. The programs of the
# suite `apps` are whole small programs; the others are kernels. The
# report gives a mean for each group and one for all.
SUITES = {}
# The programs whose time is mostly a library's choice (`library` in the
# manifest says which): the report gives a second mean without them.
LIBRARY_BOUND = {}


def render(rows, skipped, runs, date=None, machine=None, at=None, figure="median"):
    machine = machine or machine_name()
    at = at or commit()
    date = date or datetime.date.today()
    lines = [
        f"# Benchmarks across languages",
        "",
        f"Measured on {date} ({machine}), {'median' if figure == 'median' else 'best'} of {runs} runs after a warm-up run,"
        " wall time including start-up. Each program does the same work in each language and every"
        " language printed the same results as Dovy (integers exactly, floats within each benchmark's precision)."
        " The timed runs take turns, one of each language a round. Peak memory is the resident set of one run."
        f" Dovy's compiler is at commit {at}."
        " Generated by `bench/compare.py`; the programs are in `bench/`.",
        "",
        "Toolchains (the versions installed on the machine of the run):",
        "",
    ] + [f"- {k}: {v} ({b})" for k, (v, b) in VERSIONS.items()] + [""]
    labels = []
    for _, _, results in rows:
        for label, *_ in results:
            if label not in labels and label != "C, checked":
                labels.append(label)
    head = lambda l: f"{l} ({VERSIONS[l][0]})" if l in VERSIONS and l != "Dovy" else l
    # Programs written in only one other language (C) are shown apart:
    # a mean over them and over the others together would compare unlike
    # sets.
    alone = [r for r in rows if len(r[2]) < 4]
    rows = [r for r in rows if len(r[2]) >= 4]
    lines.append("| Benchmark | " + " | ".join(map(head, labels)) + " |")
    lines.append("|---|" + "---|" * len(labels))
    mean_row = lambda title, rs: (
        f"| **{title}** | "
        + " | ".join(f"**{math.exp(sum(map(math.log, v)) / len(v)):.2f}x**" if v else "" for v in rs.values())
        + " |"
    )
    apps = [r for r in rows if SUITES.get(r[0]) == "apps"]
    rows = [r for r in rows if SUITES.get(r[0]) != "apps"] + apps
    ratios = {l: [] for l in labels}
    alike = {l: [] for l in labels}
    group = {l: [] for l in labels}
    for name, size, results in rows:
        if apps and name == apps[0][0]:
            lines.append(mean_row("Geometric mean of the kernels above", group))
            group = {l: [] for l in labels}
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
                    group[l].append(ratio)
                    if name not in LIBRARY_BOUND:
                        alike[l].append(ratio)
                    rel = " (1.00x)" if l == "Dovy" else f" ({ratio:.2f}x)"
                cells.append(f"{r[1]:.3f} s{rel}")
        lines.append(f"| {name} ({size}) | " + " | ".join(cells) + " |")
    if apps:
        lines.append(mean_row("Geometric mean of the app-shaped programs above", group))
    lines.append(mean_row("Geometric mean, time relative to Dovy", ratios))
    lines += ["", "A figure above 1.00x means that language took longer than Dovy."]
    bound = [name for name, _, _ in rows if name in LIBRARY_BOUND]
    if bound:
        lines += ["", "Like for like. " + " ".join(f"`{n}`: {LIBRARY_BOUND[n]}." for n in bound)
                  + " These compare libraries more than compilers, so here is the mean without them:", "",
                  "| | " + " | ".join(map(head, labels)) + " |", "|---|" + "---|" * len(labels),
                  mean_row("Geometric mean without " + ", ".join(bound), alike)]
    if alone:
        checked = any(r[0] == "C, checked" for _, _, results in alone for r in results)
        lines += ["", "Programs measured against C only:", "",
                  "| Benchmark | Dovy | " + head("C") + " |" + (" C with overflow checks |" if checked else ""),
                  "|---|---|---|" + ("---|" if checked else "")]
        for name, size, results in alone:
            by = {r[0]: r for r in results}
            d, c, k = by.get("Dovy"), by.get("C"), by.get("C, checked")
            if d and c and d[1] and c[1]:
                last = ""
                if checked:
                    last = f" {k[1]:.3f} s ({k[1] / d[1]:.2f}x) |" if k and k[1] else " |"
                lines.append(f"| {name} ({size}) | {d[1]:.3f} s | {c[1]:.3f} s ({c[1] / d[1]:.2f}x) |{last}")
    if BUILDS:
        built = [l for l in BUILT + STARTED if l in labels]
        lines += ["", "Build time, best of two builds of the program's source alone (the toolchain's own libraries are"
                  " already built; nothing of an earlier build of the program is reused). JavaScript, PHP and Python"
                  " have no build: theirs is the time from launch to the output at the smallest size, with no cache:", "",
                  "| Benchmark | " + " | ".join(built) + " |", "|---|" + "---|" * len(built)]
        slower = {l: [] for l in built}
        for name, size, results in rows:
            d = BUILDS.get((name, "Dovy"))
            cells = []
            for l in built:
                t = BUILDS.get((name, l))
                if t is None:
                    cells.append("")
                    continue
                if d:
                    slower[l].append(t / d)
                cells.append(f"{t:.2f} s" + (f" ({t / d:.2f}x)" if d and l != "Dovy" else ""))
            lines.append(f"| {name} | " + " | ".join(cells) + " |")
        lines.append(mean_row("Geometric mean, build time relative to Dovy", slower))
    lines += ["", "Peak memory (MiB):", ""]
    lines.append("| Benchmark | " + " | ".join(labels) + " |")
    lines.append("|---|" + "---|" * len(labels))
    for name, size, results in rows:
        by = {r[0]: r for r in results}
        lines.append(f"| {name} | " + " | ".join(
            (f"{by[l][2]:.1f}" if by.get(l) and by[l][2] is not None else "") for l in labels) + " |")
    if SAMPLES:
        # The middle run of each program and how far its runs were apart.
        lines += ["", "Median of the timed runs, with their spread (slowest less fastest, as a share of the median):", ""]
        every = labels + [l for l in ["C, checked"] if l not in labels and any((n, l) in SAMPLES for n, _, _ in alone)]
        lines.append("| Benchmark | " + " | ".join(every) + " |")
        lines.append("|---|" + "---|" * len(every))
        for name, size, results in rows + alone:
            cells = []
            for l in every:
                xs = SAMPLES.get((name, l))
                if not xs:
                    cells.append("")
                    continue
                m = median(xs)
                cells.append(f"{m:.3f} s ({(max(xs) - min(xs)) / m * 100:.0f}%)" if m else "")
            lines.append(f"| {name} | " + " | ".join(cells) + " |")
    notes = [f"- {name}, {r[0]}: {r[3]}" for name, _, results in rows + alone for r in results if r[3]]
    if notes or skipped:
        lines += ["", "Notes:", ""] + notes + [f"- {l} skipped: {why}" for l, why in skipped.items()]
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    main()
