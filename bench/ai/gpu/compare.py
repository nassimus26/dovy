# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Training steps on a Mac's GPU, Dovy beside PyTorch, in `f32` and in mixed
precision: each model in a process of its own, the four taking turns so that
other work on the machine meets them all. Prints, as Markdown, the median of
the rounds' median steps, the first step, and the peak memory of the process
as macOS counts it (its physical footprint, the GPU's memory included).

    dovy build --release bench/ai/gpu/train.dovy -o train
    python3 bench/ai/gpu/compare.py --train ./train --python VENV/bin/python
"""
import argparse
import os
import re
import statistics
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
# Steps in a run: enough for a run to last some tens of milliseconds.
STEPS = {"mlp": 50, "cnn": 50, "gru": 10, "lm": 40, "mlp-large": 10, "lm-large": 4}


def run(cmd, model, mixed, runs):
    env = dict(os.environ, BENCH_MODELS=model, BENCH_DEVICES="best", BENCH_STEPS=str(STEPS[model]),
               BENCH_RUNS=str(runs), BENCH_MIXED="1" if mixed else "0")
    out = subprocess.run(["/usr/bin/time", "-l", *cmd], env=env, capture_output=True, text=True, check=True)
    line = [l.split("\t") for l in out.stdout.splitlines() if l.startswith(model + "\t")][0]
    peak = int(re.search(r"(\d+)\s+peak memory footprint", out.stderr).group(1))
    return float(line[2]), float(line[3]), float(line[4]), peak / 2**20


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--train", required=True)
    ap.add_argument("--python", required=True)
    ap.add_argument("--models", default=",".join(STEPS))
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--runs", type=int, default=5)
    args = ap.parse_args()
    dovy, torch = [args.train], [args.python, "-B", os.path.join(HERE, "train.py")]
    sides = [("Dovy", dovy, False), ("PyTorch", torch, False), ("Dovy, mixed", dovy, True), ("PyTorch, mixed", torch, True)]
    print("| Model | | Step, ms | The rounds | First step, ms | Peak memory, MB | Loss |")
    print("|---|---|---|---|---|---|---|")
    for model in args.models.split(","):
        got = {name: [] for name, _, _ in sides}
        for r in range(args.rounds):
            for name, cmd, mixed in sides[r % 4:] + sides[:r % 4]:
                got[name].append(run(cmd, model, mixed, args.runs))
        for name, _, _ in sides:
            first, step, loss, peak = (list(x) for x in zip(*got[name]))
            print(f"| {model} | {name} | {statistics.median(step):.3f} | {min(step):.3f} to {max(step):.3f} "
                  f"| {statistics.median(first):.0f} | {statistics.median(peak):.0f} | {loss[0]:.4f} |", flush=True)


main()
