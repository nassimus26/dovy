# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Training memory of Dovy against PyTorch: builds the Dovy programs of
this directory, runs each beside its PyTorch original, and prints the
median step and the peak resident memory of each process as Markdown.
PyTorch's line also shows the memory of a process that only imports
torch, which every PyTorch program pays before its first tensor.

    python3 bench/ai/memory/run.py --python /opt/torchenv/bin/python
"""
import argparse
import os
import resource
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def peak(cmd, env):
    """Runs `cmd` alone in a child, returning its output and peak memory in MB."""
    probe = ("import resource, subprocess, sys; p = subprocess.run(sys.argv[1:], capture_output=True, text=True); "
             "sys.stdout.write(p.stdout); sys.stderr.write(p.stderr); "
             "print('peak_mb', resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024); sys.exit(p.returncode)")
    out = subprocess.run([sys.executable, "-c", probe, *cmd], env=env, capture_output=True, text=True, check=True).stdout
    figures = {}
    for line in out.splitlines():
        words = line.split()
        for k, v in zip(words[::2], words[1::2]):
            try:
                figures[k] = float(v)
            except ValueError:
                pass
    return figures


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dovy", default="target/release/dovy")
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--build", default="target/ai-memory")
    args = ap.parse_args()
    os.makedirs(args.build, exist_ok=True)
    env = dict(os.environ)
    base = peak([args.python, "-c", "import torch"], env)["peak_mb"]
    print("| Model | Runtime | Step (ms) | Peak memory (MB) |")
    print("|---|---|---|---|")
    for name, title in [("conv", "Five convolutions, batch 8 of 3x128x128"), ("block", "Two transformer blocks, batch 8 of 256 tokens")]:
        exe = os.path.join(args.build, name)
        subprocess.run([args.dovy, "build", "--release", "--cpu", "native", os.path.join(HERE, name + ".dovy"), "-o", exe],
                       check=True, capture_output=True)
        d = peak([exe], env)
        t = peak([args.python, os.path.join(HERE, name + ".py")], env)
        print(f"| {title} | Dovy | {d['step_ms']:.0f} | {d['peak_mb']:.0f} |")
        print(f"| {title} | PyTorch | {t['step_ms']:.0f} | {t['peak_mb']:.0f} ({base:.0f} for `import torch`) |")


if __name__ == "__main__":
    main()
