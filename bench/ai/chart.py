# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Draws the AI suite's charts from run.py's JSON, in the style of
bench/chart.py (bars from the Dovy = 1x line on a log axis, light and dark):

  assets/bench/ai-step-time.svg  PyTorch's step time relative to Dovy's
  assets/bench/ai-memory.svg     PyTorch's peak memory relative to Dovy's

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

SERIES = [("PyTorch, 1 thread", "s-C"), ("PyTorch, N threads", "s-Rust")]


def series_of(model):
    """The PyTorch results of a model in SERIES order (N = the core count)."""
    out = []
    for label, cls in SERIES:
        for k, v in model["results"].items():
            if k == label or (label.endswith("N threads") and k.startswith("PyTorch, ") and k != "PyTorch, 1 thread"):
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
        rows.append((m, [(k, cls, v[key] / d, v[key]) for k, cls, v in series_of(m)]))
    ratios = [r for _, s in rows for _, _, r, _ in s] + [1]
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
        x += 190
    y = top
    for m, s in rows:
        body.append(f'<text class="group" x="20" y="{y + 13}">{base.esc(m["title"])}</text>')
        y += 18
        dovy = m["results"]["Dovy"][key]
        for k, cls, ratio, value in s:
            body.append(f'<g><title>{base.esc(k)}: {fmt(value)} ({base.fmt_ratio(ratio)} Dovy\'s {fmt(dovy)})</title>')
            body.append(f'<text class="label" x="{left - 10}" y="{y + 15}" text-anchor="end">{base.esc(k)}</text>')
            body.append(base.bar(axis(1), axis(ratio), y + (row_h - bar_h) / 2, bar_h, cls))
            vx = axis(ratio) + (6 if ratio >= 1 else -6)
            anchor = "start" if ratio >= 1 else "end"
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
    sub = [f"{v['dovy']} against PyTorch {v['pytorch']}, CPU, {data['machine']}, {data['date']}",
           "Same models, data, optimizer and steps; medians of the runs; Dovy built with --cpu " + data.get("dovy_cpu", "native")]
    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "ai-step-time.svg"), "w") as f:
        f.write(draw(data, "step_ms", "Training step time: PyTorch relative to Dovy", sub,
                     "PyTorch faster", "PyTorch slower", lambda ms: f"{ms:.1f} ms"))
    with open(os.path.join(args.out, "ai-memory.svg"), "w") as f:
        f.write(draw(data, "peak_mb", "Peak memory of training: PyTorch relative to Dovy", sub,
                     "PyTorch smaller", "PyTorch larger", lambda mb: f"{mb:.0f} MB"))


if __name__ == "__main__":
    main()
