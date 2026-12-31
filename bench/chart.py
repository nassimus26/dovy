# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Draw the charts of the cross-language comparison as SVG files.

    python3 bench/chart.py bench/results/<run>.json [--out assets/bench]

Reads the JSON that `bench/compare.py --json` writes and draws:

- speed-overall.svg: geometric mean of each language's time relative to Dovy;
- speed-by-benchmark.svg: the same ratio per benchmark for the languages
  closest to Dovy (C, Rust, Go, Java);
- memory-overall.svg: geometric mean of peak memory relative to Dovy.

Every ratio is drawn as a bar from the 1x line (Dovy) on a log axis, so
"twice as slow" and "twice as fast" are the same length. The SVGs follow
the reader's light or dark setting and need no script.
"""

import argparse
import json
import math
import os

# Categorical slots, in their validated order (light, dark). Each language
# keeps its slot in every chart.
SLOTS = {
    "C": ("#257de0", "#338ced"),
    "Rust": ("#f47230", "#e76624"),
    "Go": ("#00b894", "#00a888"),
    "Java": ("#f2a600", "#d28e05"),
    "C#": ("#9c5a2c", "#c98a5a"),
    "JavaScript": ("#ee7fac", "#e24d8b"),
    "PHP": ("#008a17", "#0aac23"),
    "Python": ("#6a4ce2", "#9887ef"),
    "Zig": ("#3d5a80", "#7d9cc4"),
    "Mk": ("#8b1e3f", "#d0597e"),
    "Blood": ("#c2182b", "#ef5a63"),
}
# A language written for fewer programs than this share of the run is
# left out of the means: one program is not an average.
COVERAGE = 0.5
CLOSE = ["C", "Rust", "Go", "Zig", "Java", "C#", "Python"]


def css_key(lang):
    """A language's name as a CSS class."""
    return lang.replace("#", "Sharp")

FONT = 'system-ui, -apple-system, "Segoe UI", Helvetica, Arial, sans-serif'


def style():
    light = "".join(f".s-{css_key(k)}{{fill:{v[0]}}}" for k, v in SLOTS.items())
    dark = "".join(f".s-{css_key(k)}{{fill:{v[1]}}}" for k, v in SLOTS.items())
    return f"""<style>
text{{font-family:{FONT};fill:#191919}}
.sub,.tick,.note{{fill:#666666}}
.title{{font-size:15px;font-weight:600}}
.sub{{font-size:12px}}
.tick{{font-size:11px;font-variant-numeric:tabular-nums}}
.label{{font-size:12px}}
.value{{font-size:11px;font-variant-numeric:tabular-nums}}
.group{{font-size:12px;font-weight:600}}
.surface{{fill:#ffffff;stroke:rgba(11,11,11,0.10)}}
.grid{{stroke:#e7e7e7;stroke-width:1}}
.base{{stroke:#191919;stroke-width:1.5}}
.dovy{{fill:#191919;font-weight:600}}
{light}
@media (prefers-color-scheme: dark){{
text{{fill:#efefef}}
.sub,.tick,.note{{fill:#9c9c9c}}
.surface{{fill:#191919;stroke:rgba(255,255,255,0.10)}}
.grid{{stroke:#303030}}
.base{{stroke:#efefef}}
.dovy{{fill:#efefef}}
{dark}
}}
</style>"""


def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def geomean(values):
    return math.exp(sum(map(math.log, values)) / len(values))


def fmt_ratio(r):
    return f"{r:.2f}×" if r < 10 else f"{r:.1f}×" if r < 100 else f"{r:.0f}×"


class Axis:
    """A log axis from lo to hi mapped onto [x0, x1]."""

    def __init__(self, lo, hi, x0, x1):
        steps = [0.125, 0.25, 0.5, 1, 2, 4, 8, 16, 32, 64, 128, 256]
        self.ticks = [t for t in steps if lo * 0.999 <= t <= hi * 1.001]
        self.lo = max([t for t in steps if t <= lo] or [steps[0]])
        self.hi = min([t for t in steps if t >= hi] or [steps[-1]])
        self.ticks = [t for t in steps if self.lo <= t <= self.hi]
        self.x0, self.x1 = x0, x1

    def __call__(self, v):
        v = min(max(v, self.lo), self.hi)
        f = (math.log(v) - math.log(self.lo)) / (math.log(self.hi) - math.log(self.lo))
        return self.x0 + f * (self.x1 - self.x0)


def tick_text(t):
    return f"{t:g}×"


def bar(x_from, x_to, y, h, cls):
    """A bar from the 1x line to the value, its outer end rounded."""
    r = min(4, h / 2, abs(x_to - x_from) / 2)
    if x_to >= x_from:
        a, b = x_from, x_to
        d = f"M{a:.1f},{y:.1f}H{b - r:.1f}Q{b:.1f},{y:.1f} {b:.1f},{y + r:.1f}V{y + h - r:.1f}Q{b:.1f},{y + h:.1f} {b - r:.1f},{y + h:.1f}H{a:.1f}Z"
    else:
        a, b = x_to, x_from
        d = f"M{b:.1f},{y:.1f}H{a + r:.1f}Q{a:.1f},{y:.1f} {a:.1f},{y + r:.1f}V{y + h - r:.1f}Q{a:.1f},{y + h:.1f} {a + r:.1f},{y + h:.1f}H{b:.1f}Z"
    return f'<path class="{cls}" d="{d}"/>'


def frame(width, height, title, subtitle, body):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"'
        f' role="img" aria-label="{esc(title)}">{style()}'
        f'<rect class="surface" x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" rx="8"/>'
        f'<text class="title" x="20" y="30">{esc(title)}</text>'
        + "".join(f'<text class="sub" x="20" y="{50 + 16 * i}">{esc(s)}</text>' for i, s in enumerate(subtitle))
        + body + "</svg>\n"
    )


def axis_layer(axis, top, bottom, faster, slower, top_ticks=False):
    out = []
    for t in axis.ticks:
        x = axis(t)
        if t != 1:
            out.append(f'<line class="grid" x1="{x:.1f}" y1="{top}" x2="{x:.1f}" y2="{bottom}"/>')
        out.append(f'<text class="tick" x="{x:.1f}" y="{bottom + 16}" text-anchor="middle">{tick_text(t)}</text>')
        if top_ticks and t != 1:
            out.append(f'<text class="tick" x="{x:.1f}" y="{top - 6}" text-anchor="middle">{tick_text(t)}</text>')
    one = axis(1)
    out.append(f'<text class="tick" x="{one - 6:.1f}" y="{bottom + 32}" text-anchor="end">← {esc(faster)}</text>')
    out.append(f'<text class="tick" x="{one + 6:.1f}" y="{bottom + 32}">{esc(slower)} →</text>')
    out.append(f'<text class="dovy" x="{one:.1f}" y="{top - 6}" text-anchor="middle" font-size="11">Dovy = 1×</text>')
    return "".join(out), f'<line class="base" x1="{one:.1f}" y1="{top}" x2="{one:.1f}" y2="{bottom}"/>'


def overall(data, key, title, subtitle, faster, slower):
    """One bar per language: geometric mean of its ratio to Dovy."""
    rows = []
    for lang in SLOTS:
        ratios = []
        for b in data["benchmarks"]:
            by = {r["language"]: r for r in b["results"]}
            d, r = by.get("Dovy"), by.get(lang)
            if d and r and d[key] and r[key]:
                ratios.append(r[key] / d[key])
        if ratios and len(ratios) >= COVERAGE * len(data["benchmarks"]):
            rows.append((lang, geomean(ratios)))
    rows.sort(key=lambda r: r[1])
    width, left, right = 760, 230, 70
    top = 92
    row_h, bar_h = 30, 14
    bottom = top + row_h * len(rows) + 6
    axis = Axis(min(r for _, r in rows + [("", 1)]), max(r for _, r in rows + [("", 1)]), left, width - right)
    grid, base = axis_layer(axis, top - 2, bottom, faster, slower)
    body = [grid]
    versions = data["versions"]
    for i, (lang, ratio) in enumerate(rows):
        y = top + i * row_h + (row_h - bar_h) / 2
        cy = y + bar_h / 2 + 4
        body.append(f'<text class="label" x="20" y="{cy:.1f}">{esc(lang)}</text>')
        body.append(f'<text class="sub" x="100" y="{cy:.1f}">{esc(versions[lang]["version"])}</text>')
        x1, x = axis(1), axis(ratio)
        body.append(bar(x1, x, y, bar_h, f"s-{css_key(lang)}"))
        if x >= x1:
            body.append(f'<text class="value" x="{x + 6:.1f}" y="{cy:.1f}">{fmt_ratio(ratio)}</text>')
        else:
            body.append(f'<text class="value" x="{x - 6:.1f}" y="{cy:.1f}" text-anchor="end">{fmt_ratio(ratio)}</text>')
    body.append(base)
    height = bottom + 52
    return frame(width, height, title, subtitle, "".join(body))


def by_benchmark(data):
    benches = [b for b in data["benchmarks"]]
    width, left, right = 760, 200, 64
    top = 128
    bar_h, gap, group_gap = 10, 3, 16
    langs = [l for l in CLOSE if any(r["language"] == l for b in benches for r in b["results"])]
    ratios = []
    for b in benches:
        by = {r["language"]: r for r in b["results"]}
        d = by.get("Dovy")
        row = []
        for lang in langs:
            r = by.get(lang)
            row.append(r["seconds"] / d["seconds"] if d and r and d["seconds"] and r["seconds"] else None)
        ratios.append(row)
    flat = [v for row in ratios for v in row if v] + [1]
    group_h = len(langs) * (bar_h + gap) - gap
    bottom = top + len(benches) * (group_h + group_gap) - group_gap + 6
    axis = Axis(min(flat), max(flat), left, width - right)
    grid, base = axis_layer(axis, top - 2, bottom, "faster than Dovy", "slower than Dovy", top_ticks=True)
    body = [grid]
    # Legend: rows above the plot, in slot order.
    lx, ly = 20, 78
    for lang in langs:
        label = f'{lang} ({data["versions"][lang]["version"]})'
        if lx + 15 + 7 * len(label) > width:
            lx, ly = 20, ly + 18
        body.append(f'<rect class="s-{css_key(lang)}" x="{lx}" y="{ly}" width="10" height="10" rx="2"/>')
        body.append(f'<text class="sub" x="{lx + 15}" y="{ly + 9}">{esc(label)}</text>')
        lx += 22 + 7 * len(label)
    for i, (b, row) in enumerate(zip(benches, ratios)):
        gy = top + i * (group_h + group_gap)
        if i:
            body.append(f'<line class="grid" x1="20" y1="{gy - group_gap / 2:.1f}" x2="{width - 20}" y2="{gy - group_gap / 2:.1f}"/>')
        body.append(f'<text class="group" x="20" y="{gy + group_h / 2 + 4:.1f}">{esc(b["name"])}</text>')
        for j, (lang, ratio) in enumerate(zip(langs, row)):
            if ratio is None:
                continue
            y = gy + j * (bar_h + gap)
            x1, x = axis(1), axis(ratio)
            body.append(bar(x1, x, y, bar_h, f"s-{css_key(lang)}"))
            cy = y + bar_h - 1
            if x >= x1:
                body.append(f'<text class="value" x="{x + 5:.1f}" y="{cy:.1f}">{fmt_ratio(ratio)}</text>')
            else:
                body.append(f'<text class="value" x="{x - 5:.1f}" y="{cy:.1f}" text-anchor="end">{fmt_ratio(ratio)}</text>')
    body.append(base)
    height = bottom + 52
    return frame(width, height, "Time relative to Dovy, per benchmark",
                 ["Bars to the left: that language finished sooner than Dovy. Log scale.",
                  "The languages closest to Dovy; every language is in the overall chart and the full report."],
                 "".join(body))


def means(data, key):
    """Each language's geometric mean ratio to Dovy, fastest first."""
    rows = [("Dovy", 1.0)]
    for lang in SLOTS:
        ratios = []
        for b in data["benchmarks"]:
            by = {r["language"]: r for r in b["results"]}
            d, r = by.get("Dovy"), by.get(lang)
            if d and r and d[key] and r[key]:
                ratios.append(r[key] / d[key])
        if ratios and len(ratios) >= COVERAGE * len(data["benchmarks"]):
            rows.append((lang, geomean(ratios)))
    return sorted(rows, key=lambda r: r[1])


def mermaid(data):
    """Two Mermaid charts that GitHub draws in the README itself."""
    speed = means(data, "seconds")
    memory = means(data, "mib")
    def label(lang):
        v = data["versions"].get(lang, {}).get("version", "")
        return lang if lang == "Dovy" or not v else f"{lang} ({v})"

    names = lambda rows: ", ".join(f'"{label(l)}"' for l, _ in rows)
    score = [round(100 / r) for _, r in speed]
    mem = [round(r, 1) for _, r in memory]
    return (
        "```mermaid\n"
        "xychart-beta horizontal\n"
        '    title "Speed, Dovy = 100 (higher is faster; geometric mean of all programs)"\n'
        f"    x-axis [{names(speed)}]\n"
        f'    y-axis "Speed" 0 --> {max(score) + 10}\n'
        f"    bar [{', '.join(map(str, score))}]\n"
        "```\n\n"
        "```mermaid\n"
        "xychart-beta horizontal\n"
        '    title "Peak memory, Dovy = 1 (lower is better; geometric mean of all programs)"\n'
        f"    x-axis [{names(memory)}]\n"
        f'    y-axis "Memory relative to Dovy" 0 --> {math.ceil(max(mem)) + 1}\n'
        f"    bar [{', '.join(map(str, mem))}]\n"
        "```\n"
    )


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("results")
    ap.add_argument("--mermaid", action="store_true", help="print the README's Mermaid charts")
    ap.add_argument("--out", default=os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "assets", "bench"))
    args = ap.parse_args()
    data = json.load(open(args.results))
    # Programs written in only one other language are left out: means over
    # unlike sets of programs would not compare.
    data["benchmarks"] = [b for b in data["benchmarks"] if len(b["results"]) >= 4]
    if args.mermaid:
        print(mermaid(data), end="")
        return
    os.makedirs(args.out, exist_ok=True)
    n = len(data["benchmarks"])
    when = f'{data["date"]}, {data["machine"]}'
    charts = {
        "speed-overall.svg": overall(
            data, "seconds", "Time relative to Dovy (geometric mean)",
            [f"{n} programs, each doing the same work in every language. Log scale; shorter is closer to Dovy.", when],
            "faster than Dovy", "slower than Dovy"),
        "speed-by-benchmark.svg": by_benchmark(data),
        "memory-overall.svg": overall(
            data, "mib", "Peak memory relative to Dovy (geometric mean)",
            [f"Resident memory of one run of each of the {n} programs. Log scale.", when],
            "less memory than Dovy", "more memory than Dovy"),
    }
    for name, svg in charts.items():
        with open(os.path.join(args.out, name), "w") as f:
            f.write(svg)
        print(os.path.join(args.out, name))


if __name__ == "__main__":
    main()
