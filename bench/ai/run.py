# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Runs the AI suite of 27.9 on the CPU: each model of dovy/ built by
`dovy build --release` and its PyTorch original of torch/, on the same
data (data.py), and writes the step time, throughput, time of the first
step, peak memory, last loss and held-out accuracy of each as JSON and
Markdown, plus the charts.

  python3 bench/ai/run.py --dovy target/release/dovy --python /opt/torchenv/bin/python \
      --runs 3 --out bench/results/DATE-ai-cpu-linux-x64

PyTorch runs twice: on every core (its default) and on one thread. Dovy
runs on every core: its large matrix products split their rows over the
cores, the rest of a step runs on one. Each figure is the median of the
runs; peak memory is the process's maximum resident set.
"""
import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
MODELS = [
    ("mlp", "Multilayer perceptron", "samples"),
    ("cnn", "Convolutional classifier", "images"),
    ("lm", "Transformer language model", "tokens"),
]


def run(cmd, env):
    """Runs `cmd`, returning its printed figures and its peak memory in MB."""
    started = time.perf_counter()
    p = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    _, status, usage = os.wait4(p.pid, 0)
    out = p.stdout.read()
    err = p.stderr.read()
    wall = time.perf_counter() - started
    if os.waitstatus_to_exitcode(status) != 0:
        sys.exit(f"{' '.join(cmd)} failed:\n{out}\n{err}")
    figures = {}
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 2:
            figures[parts[0]] = float(parts[1])
    figures["peak_mb"] = usage.ru_maxrss / 1024
    figures["wall_s"] = wall
    return figures


def median_of(rows):
    return {k: statistics.median(r[k] for r in rows) for k in rows[0]}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dovy", default="target/release/dovy")
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--cpu", default="native", help="dovy build --cpu: PyTorch picks AVX-512 at run time, so Dovy builds for this machine")
    ap.add_argument("--data", default="target/ai-data")
    ap.add_argument("--build", default="target/ai-build")
    ap.add_argument("--out", required=True, help="path without extension")
    ap.add_argument("--only", default="", help="comma-separated models")
    args = ap.parse_args()
    only = set(filter(None, args.only.split(",")))
    os.makedirs(args.build, exist_ok=True)
    subprocess.run([args.python, os.path.join(HERE, "data.py"), args.data], check=True)
    env = dict(os.environ, AI_DATA=os.path.abspath(args.data), PYTHONPATH=os.path.join(HERE, "torch"))
    torch_version = subprocess.run([args.python, "-c", "import torch; print(torch.__version__)"],
                                   capture_output=True, text=True, check=True).stdout.strip()
    jax_version = subprocess.run([args.python, "-c", "import jax; print(jax.__version__)"],
                                 capture_output=True, text=True).stdout.strip()
    dovy_version = subprocess.run([args.dovy, "--version"], capture_output=True, text=True).stdout.strip()
    cores = os.cpu_count()
    results = {
        "date": time.strftime("%Y-%m-%d"),
        "machine": f"{platform.machine()} Linux, {cores} cores, shared cloud machine",
        "cpu": cpu_name(),
        "dovy_cpu": args.cpu,
        "versions": {"dovy": dovy_version, "pytorch": torch_version, "jax": jax_version, "python": platform.python_version()},
        "runs": args.runs,
        "models": [],
    }
    for name, title, unit in MODELS:
        if only and name not in only:
            continue
        exe = os.path.join(args.build, f"{name}")
        t0 = time.perf_counter()
        subprocess.run([args.dovy, "build", "--release", "--cpu", args.cpu, os.path.join(HERE, "dovy", f"{name}.dovy"), "-o", exe], check=True)
        build_s = time.perf_counter() - t0
        entry = {"name": name, "title": title, "unit": unit, "dovy_build_s": build_s,
                 "dovy_binary_mb": os.path.getsize(exe) / 1e6, "results": {}}
        jax_env = dict(env, PYTHONPATH=os.path.join(HERE, "jax"))
        runs = [
            ("Dovy", [exe], {}),
            ("PyTorch, 1 thread", [args.python, os.path.join(HERE, "torch", f"{name}.py")], {"AI_THREADS": "1"}),
            (f"PyTorch, {cores} threads", [args.python, os.path.join(HERE, "torch", f"{name}.py")], {"AI_THREADS": str(cores)}),
        ]
        if jax_version:
            runs.append((f"JAX, {cores} threads", [args.python, os.path.join(HERE, "jax", f"{name}.py")], {"PYTHONPATH": jax_env["PYTHONPATH"]}))
        for label, cmd, extra in runs:
            rows = [run(cmd, dict(env, **extra)) for _ in range(args.runs)]
            m = median_of(rows)
            m["items_per_s"] = m["items_per_step"] / (m["step_ms"] / 1000)
            entry["results"][label] = m
            print(f"{name:4} {label:22} step {m['step_ms']:9.2f} ms  first {m['first_step_ms']:9.2f} ms  "
                  f"peak {m['peak_mb']:7.1f} MB  infer1 {m.get('infer_one_ms', 0):7.3f} ms  "
                  f"inferN {m.get('infer_batch_ms', 0):8.2f} ms  wall {m['wall_s']:6.2f} s  "
                  f"loss {m['loss']:.4f}  acc {m['accuracy']:.4f}", flush=True)
        results["models"].append(entry)
    with open(args.out + ".json", "w") as f:
        json.dump(results, f, indent=2)
    with open(args.out + ".md", "w") as f:
        f.write(markdown(results))
    subprocess.run([sys.executable, os.path.join(HERE, "chart.py"), args.out + ".json"], check=True)


def cpu_name():
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor()


def markdown(r):
    v = r["versions"]
    out = [f"# AI suite on the CPU, {r['date']}", "",
           f"Machine: {r['machine']} ({r['cpu']}). {v['dovy']}; PyTorch {v['pytorch']}"
           + (f", JAX {v['jax']}" if v.get('jax') else "") + f" (Python {v['python']}). "
           f"Median of {r['runs']} runs. Programs: `bench/ai/`.", ""]
    for m in r["models"]:
        out += [f"## {m['title']}", "",
                f"| Runtime | Step (ms) | {m['unit'].capitalize()}/s | First step (ms) | Peak memory (MB) | "
                f"Inference, one example (ms) | Inference, {m['results']['Dovy'].get('infer_batch_items', 0):.0f} examples (ms) | "
                "Whole run (s) | Last loss | Held-out accuracy |",
                "|---|---|---|---|---|---|---|---|---|---|"]
        for label, x in m["results"].items():
            out.append(f"| {label} | {x['step_ms']:.2f} | {x['items_per_s']:.0f} | {x['first_step_ms']:.2f} | "
                       f"{x['peak_mb']:.0f} | {x.get('infer_one_ms', 0):.3f} | {x.get('infer_batch_ms', 0):.2f} | "
                       f"{x['wall_s']:.2f} | {x['loss']:.4f} | {x['accuracy']:.4f} |")
        out.append("")
        out.append(f"Dovy's program is one {m.get('dovy_binary_mb', 0):.1f} MB executable.")
        out.append("")
    return "\n".join(out)


if __name__ == "__main__":
    main()
