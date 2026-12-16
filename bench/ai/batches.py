# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The largest batch that fits (27.9): each model of the AI suite trained
for a few steps at batches doubling from its usual size, by Dovy and by
PyTorch (on every core), recording each run's peak memory (maximum
resident set). The largest batch that fits in a memory budget is the
largest batch whose run stayed under it; a sweep stops at the first batch
past the largest budget, or at the size of the training data.

  python3 bench/ai/batches.py --dovy target/release/dovy --python /opt/torchenv/bin/python \
      --out bench/results/DATE-ai-batches-linux-x64

Run run.py first (it writes the data and builds the Dovy programs into
target/ai-build), or pass --build to build here.
"""
import argparse
import json
import math
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from run import run, cpu_name  # noqa: E402

# Model, usual batch, largest batch (the training rows, or 1024 windows),
# what a batch holds.
MODELS = [("mlp", 128, 8192, "samples"), ("cnn", 64, 4096, "images"), ("lm", 16, 1024, "windows of 64 tokens")]
BUDGETS_MB = [512, 1024, 2048]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dovy", default="target/release/dovy")
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--cpu", default="native")
    ap.add_argument("--data", default="target/ai-data")
    ap.add_argument("--build", default="target/ai-build")
    ap.add_argument("--rebuild", action="store_true", help="build the Dovy programs here")
    ap.add_argument("--steps", type=int, default=3)
    ap.add_argument("--out", required=True, help="path without extension")
    args = ap.parse_args()
    if not os.path.exists(os.path.join(args.data, "lm-train.npy")):
        subprocess.run([args.python, os.path.join(HERE, "data.py"), args.data], check=True)
    env = dict(os.environ, AI_DATA=os.path.abspath(args.data), PYTHONPATH=os.path.join(HERE, "torch"),
               AI_STEPS=str(args.steps), AI_THREADS=str(os.cpu_count()))
    torch_version = subprocess.run([args.python, "-c", "import torch; print(torch.__version__)"],
                                   capture_output=True, text=True, check=True).stdout.strip()
    dovy_version = subprocess.run([args.dovy, "--version"], capture_output=True, text=True).stdout.strip()
    results = {
        "date": time.strftime("%Y-%m-%d"),
        "machine": f"Linux, {os.cpu_count()} cores, shared cloud machine",
        "cpu": cpu_name(),
        "versions": {"dovy": dovy_version, "pytorch": torch_version},
        "steps": args.steps,
        "budgets_mb": BUDGETS_MB,
        "models": [],
    }
    for name, usual, most, unit in MODELS:
        exe = os.path.join(args.build, name)
        if args.rebuild or not os.path.exists(exe):
            subprocess.run([args.dovy, "build", "--release", "--cpu", args.cpu,
                            os.path.join(HERE, "dovy", f"{name}.dovy"), "-o", exe], check=True)
        entry = {"name": name, "unit": unit, "usual": usual, "sweeps": {}}
        for label, cmd in [("Dovy", [exe]), ("PyTorch", [args.python, os.path.join(HERE, "torch", f"{name}.py")])]:
            sweep = []
            batch = usual
            while batch <= most:
                m = run(cmd, dict(env, AI_BATCH=str(batch)))
                sweep.append({"batch": batch, "peak_mb": m["peak_mb"], "step_ms": m["step_ms"]})
                print(f"{name:4} {label:8} batch {batch:5}  peak {m['peak_mb']:8.1f} MB  step {m['step_ms']:9.1f} ms", flush=True)
                if m["peak_mb"] > BUDGETS_MB[-1]:
                    break
                batch *= 2
            entry["sweeps"][label] = sweep
            entry.setdefault("largest", {})[label] = {
                str(b): max([s["batch"] for s in sweep if s["peak_mb"] <= b], default=0) for b in BUDGETS_MB
            }
            entry.setdefault("capped", {})[label] = sweep[-1]["batch"] == most and sweep[-1]["peak_mb"] <= BUDGETS_MB[-1]
        results["models"].append(entry)
    with open(args.out + ".json", "w") as f:
        json.dump(results, f, indent=2)
    with open(args.out + ".md", "w") as f:
        f.write(markdown(results))
    chart(results, os.path.join(HERE, "..", "..", "assets", "bench", "ai-batch-memory.svg"))


def markdown(r):
    lines = [f"# The largest batch that fits, {r['date']}", "",
             f"{r['machine']} ({r['cpu']}); Dovy {r['versions']['dovy']}, PyTorch {r['versions']['pytorch']} on every core. "
             f"Each run trains {r['steps']} steps; peak memory is the process's maximum resident set. "
             "A batch marked + is all the training data: the model fits more.", ""]
    head = "| Model | " + " | ".join(f"{b} MB: Dovy | {b} MB: PyTorch" for b in r["budgets_mb"]) + " |"
    lines += [head, "|---" * (1 + 2 * len(r["budgets_mb"])) + "|"]
    for m in r["models"]:
        cells = []
        for b in r["budgets_mb"]:
            for who in ("Dovy", "PyTorch"):
                n = m["largest"][who][str(b)]
                last = m["sweeps"][who][-1]
                plus = "+" if m["capped"][who] and n == last["batch"] else ""
                cells.append(f"{n}{plus}" if n else "none")
        lines.append(f"| {m['name']} ({m['unit']}) | " + " | ".join(cells) + " |")
    lines += ["", "## Peak memory by batch", "", "| Model | Batch | Dovy MB | PyTorch MB | Dovy step ms | PyTorch step ms |", "|---|---|---|---|---|---|"]
    for m in r["models"]:
        d = {s["batch"]: s for s in m["sweeps"]["Dovy"]}
        p = {s["batch"]: s for s in m["sweeps"]["PyTorch"]}
        for batch in sorted(set(d) | set(p)):
            f = lambda s, k: f"{s[k]:.0f}" if s else "-"
            lines.append(f"| {m['name']} | {batch} | {f(d.get(batch), 'peak_mb')} | {f(p.get(batch), 'peak_mb')} | "
                         f"{f(d.get(batch), 'step_ms')} | {f(p.get(batch), 'step_ms')} |")
    return "\n".join(lines) + "\n"


def chart(r, path):
    """Peak memory against batch size, one panel per model: Dovy and
    PyTorch as lines over a log-2 batch axis, the budgets as rules."""
    sys.path.insert(0, os.path.join(HERE, ".."))
    import chart as base
    css = base.style().replace("</style>", ".line{fill:none;stroke-width:2}.l-dovy{stroke:#191919}.l-torch{stroke:%s}"
                               ".dot-dovy{fill:#191919}.dot-torch{fill:%s}.budget{stroke:#b0b0b0;stroke-dasharray:3 3}.note{font-size:11px}"
                               "@media (prefers-color-scheme: dark){.l-dovy{stroke:#efefef}.dot-dovy{fill:#efefef}.l-torch{stroke:%s}.dot-torch{fill:%s}}</style>"
                               % (base.SLOTS["C"][0], base.SLOTS["C"][0], base.SLOTS["C"][1], base.SLOTS["C"][1]))
    pw, ph, gap, left, top = 230, 200, 40, 56, 92
    width = left + 3 * pw + 2 * gap + 90
    height = top + ph + 60
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" role="img">',
           css, f'<rect class="surface" x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" rx="8"/>',
           f'<text class="title" x="20" y="28">Peak memory by batch size, Dovy and PyTorch {base.esc(r["versions"]["pytorch"])}</text>',
           f'<text class="sub" x="20" y="48">Maximum resident set of a training run; dashed: the 512 MB, 1 GB and 2 GB budgets. {base.esc(r["date"])}, {base.esc(r["machine"])}</text>']
    names = {"mlp": "Perceptron (samples)", "cnn": "Image classifier (images)", "lm": "Language model (windows)"}
    top_mb = 2048
    for i, m in enumerate(r["models"]):
        x0 = left + i * (pw + gap)
        batches = sorted({s["batch"] for w in m["sweeps"].values() for s in w})
        lo, hi = math.log2(batches[0]), math.log2(batches[-1])
        X = lambda b: x0 + (math.log2(b) - lo) / max(hi - lo, 1) * pw
        Y = lambda mb: top + ph - min(mb, top_mb) / top_mb * ph
        out.append(f'<text class="group" x="{x0}" y="{top - 16}">{names.get(m["name"], m["name"])}</text>')
        for mb in (0, 512, 1024, 1536, 2048):
            out.append(f'<line class="{"budget" if mb in r["budgets_mb"] else "grid"}" x1="{x0}" x2="{x0 + pw}" y1="{Y(mb):.1f}" y2="{Y(mb):.1f}"/>')
            if i == 0:
                out.append(f'<text class="tick" x="{x0 - 6}" y="{Y(mb) + 4:.1f}" text-anchor="end">{mb if mb < 1024 else f"{mb // 1024} GB" if mb % 1024 == 0 else f"{mb / 1024:.1f} GB"}{" MB" if 0 < mb < 1024 else ""}</text>')
        for b in batches:
            out.append(f'<text class="tick" x="{X(b):.1f}" y="{top + ph + 16}" text-anchor="middle">{b}</text>')
        for who, cls in (("PyTorch", "torch"), ("Dovy", "dovy")):
            pts = [(X(s["batch"]), Y(s["peak_mb"])) for s in m["sweeps"][who]]
            out.append(f'<polyline class="line l-{cls}" points="{" ".join(f"{x:.1f},{y:.1f}" for x, y in pts)}"/>')
            for x, y in pts:
                out.append(f'<circle class="dot-{cls}" cx="{x:.1f}" cy="{y:.1f}" r="4"/>')
            if i == 2:
                x, y = pts[-1]
                out.append(f'<text class="label" x="{x + 8:.1f}" y="{y + 4:.1f}">{who}</text>')
    out.append(f'<text class="note" x="{left}" y="{height - 14}">Batch size (log scale). Dovy starts at about 55 MB and PyTorch at about 780 MB; Dovy keeps more per item: past 2048 images, the image classifier needs more than PyTorch.</text>')
    out.append("</svg>")
    with open(path, "w") as f:
        f.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
