# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Draws the AI suite's charts from run.py's JSON, in the style of
bench/chart.py (bars from the Dovy = 1x line on a log axis, light and dark):

  assets/bench/ai-step-time.svg  PyTorch's and JAX's step time relative to Dovy's
  assets/bench/ai-memory.svg     their peak memory relative to Dovy's
  assets/bench/ai-first-step.svg, ai-infer-one.svg, ai-infer-batch.svg
                                 the time of the first step and of inference

    python3 bench/ai/chart.py bench/results/<run>.json [--out assets/bench]
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import chart as base  # noqa: E402

# Ticks below 1x as fractions: "1/16x" reads better than "0.0625x".
base.tick_text = lambda t: f"1/{round(1 / t)}×" if t < 1 else f"{t:g}×"

SERIES = [("PyTorch, 1 thread", "s-C"), ("PyTorch, N threads", "s-Rust"), ("JAX, N threads", "s-Go")]


def series_of(model, key="step_ms"):
    """The other runtimes' results of a model in SERIES order (N = the core
    count), those that measured `key`."""
    out = []
    for label, cls in SERIES:
        lib, _, threads = label.partition(", ")
        for k, v in model["results"].items():
            if not k.startswith(lib + ", ") or key not in v:
                continue
            if k == label or (threads == "N threads" and k != f"{lib}, 1 thread"):
                out.append((k, cls, v))
                break
    return out


class WideAxis(base.Axis):
    """bench/chart.py's log axis, reaching down to 1/64: PyTorch can be
    many times faster than Dovy here."""

    def __init__(self, lo, hi, x0, x1):
        steps = [1 / 64, 1 / 32, 1 / 16, 0.125, 0.25, 0.5, 1, 2, 4, 8, 16, 32, 64]
        self.lo = max([t for t in steps if t <= lo] or [steps[0]])
        self.hi = min([t for t in steps if t >= hi] or [steps[-1]])
        self.ticks = [t for t in steps if self.lo <= t <= self.hi]
        self.x0, self.x1 = x0, x1


def draw(data, key, title, subtitle, faster, slower, fmt):
    width, left, right = 760, 230, 90
    top = 92 + 18
    row_h, bar_h, gap = 22, 14, 14
    rows = []
    for m in data["models"]:
        d = m["results"]["Dovy"][key]
        rows.append((m, [(k, cls, v[key] / d, v[key]) for k, cls, v in series_of(m, key)]))
    # Room on both sides of the line, for its captions.
    ratios = [r for _, s in rows for _, _, r, _ in s] + [0.5, 2]
    height_rows = sum(row_h * len(s) + gap + 18 for _, s in rows)
    bottom = top + height_rows
    axis = WideAxis(min(ratios), max(ratios), left, width - right)
    grid, line = base.axis_layer(axis, top - 2, bottom, faster, slower)
    body = [grid]
    # Legend, one row above the plot.
    x = left
    for label, cls in SERIES:
        name = next((k for _, s in rows for k, c, _, _ in s if c == cls), label)
        body.append(f'<rect class="{cls}" x="{x}" y="{top - 40}" width="10" height="10" rx="2"/>')
        body.append(f'<text class="label" x="{x + 16}" y="{top - 31}">{base.esc(name)}</text>')
        x += 175
    y = top
    for m, s in rows:
        body.append(f'<text class="group" x="20" y="{y + 13}">{base.esc(m["title"])}</text>')
        y += 18
        dovy = m["results"]["Dovy"][key]
        for k, cls, ratio, value in s:
            body.append(f'<g><title>{base.esc(k)}: {fmt(value)} ({base.fmt_ratio(ratio)} Dovy\'s {fmt(dovy)})</title>')
            body.append(f'<text class="label" x="{left - 10}" y="{y + 15}" text-anchor="end">{base.esc(k)}</text>')
            body.append(base.bar(axis(1), axis(ratio), y + (row_h - bar_h) / 2, bar_h, cls))
            # A bar left of the line gets its value right of the line, clear
            # of the labels.
            vx = axis(ratio) + 6 if ratio >= 1 else axis(1) + 6
            anchor = "start"
            body.append(f'<text class="value" x="{vx:.1f}" y="{y + 15}" text-anchor="{anchor}">{base.fmt_ratio(ratio)}</text></g>')
            y += row_h
        y += gap
    body.append(line)
    height = bottom + 50
    return base.frame(width, height, title, subtitle, "".join(body))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("json")
    ap.add_argument("--out", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "bench"))
    args = ap.parse_args()
    data = json.load(open(args.json))
    v = data["versions"]
    jax = f" and JAX {v['jax']}" if v.get("jax") else ""
    sub = [f"{v['dovy']} against PyTorch {v['pytorch']}{jax}, CPU, {data['machine']}, {data['date']}",
           "Same models, data, optimizer and steps; medians of the runs; Dovy built with --cpu " + data.get("dovy_cpu", "native")]
    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "ai-step-time.svg"), "w") as f:
        f.write(draw(data, "step_ms", "Training step time, relative to Dovy", sub,
                     "Faster than Dovy", "Slower than Dovy", lambda ms: f"{ms:.1f} ms"))
    with open(os.path.join(args.out, "ai-memory.svg"), "w") as f:
        f.write(draw(data, "peak_mb", "Peak memory of training, relative to Dovy", sub,
                     "Less than Dovy", "More than Dovy", lambda mb: f"{mb:.0f} MB"))
    others = [
        ("ai-first-step.svg", "first_step_ms", "Time of the first training step, relative to Dovy",
         "slower to start", lambda ms: f"{ms:.1f} ms"),
        ("ai-infer-one.svg", "infer_one_ms", "Inference on one example, relative to Dovy",
         "slower", lambda ms: f"{ms:.3f} ms"),
        ("ai-infer-batch.svg", "infer_batch_ms", "Inference on a whole held-out batch, relative to Dovy",
         "slower", lambda ms: f"{ms:.1f} ms"),
    ]
    for name, key, title, slower, fmt in others:
        if all(key in m["results"]["Dovy"] for m in data["models"]):
            with open(os.path.join(args.out, name), "w") as f:
                f.write(draw(data, key, title, sub, "Faster than Dovy", slower.capitalize() + " than Dovy" if slower != "slower" else "Slower than Dovy", fmt))


if __name__ == "__main__":
    main()
