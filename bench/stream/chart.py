#!/usr/bin/env python3
"""Summarises the raw output of run.sh and draws the Dovy-Stream vs Kafka chart.

Usage: chart.py summary RAW_DIR > SUMMARY.json
       chart.py svg SUMMARY.json > snippet.html

The summary holds, per system label (kafka-1, dovy-1, ...) and case, the
median of the three runs: records per second for throughput cases, and the
p50 and p99 latencies in ms for `lat`. The snippet is an inline SVG with the
site's colours (the ecosystem page's `.cache-chart` classes): each bar is
Dovy's result as a share of Kafka's on the same case, the dashed line is
Kafka. For latency the share is Kafka's p99 over Dovy's, so higher is better
everywhere.
"""
import glob
import json
import os
import re
import statistics
import sys

CASES = ["p100-all", "p1k-all", "p100-one", "c100", "lat"]
NAMES = {
    "p100-all": "Produce 100 B, acks=all",
    "p1k-all": "Produce 1 KiB, acks=all",
    "p100-one": "Produce 100 B, acks=1",
    "c100": "Consume 100 B",
    "lat": "Latency p99, 5k/s",
}
PANELS = [
    ("One node", "dovy-1", "kafka-1"),
    ("Three nodes, three replicas", "dovy-3", "kafka-3"),
]
PRODUCE = re.compile(r"([\d.]+) records/sec .* ([\d.]+) ms avg latency, ([\d.]+) ms max latency, (\d+) ms 50th, (\d+) ms 95th, (\d+) ms 99th")


def parse(case, text):
    if case == "c100":
        cols = [c.strip() for c in text.split(",")]
        return {"rate": float(cols[5])} if len(cols) > 5 else None
    m = PRODUCE.search(text)
    if not m:
        return None
    return {"rate": float(m.group(1)), "p50": float(m.group(4)), "p99": float(m.group(6))}


def summary(raw):
    out = {}
    for path in sorted(glob.glob(os.path.join(raw, "*.txt"))):
        base = os.path.basename(path)[:-4]
        name, run = base.rsplit("-", 1)
        case = next((c for c in CASES if name.endswith("-" + c)), None)
        if case is None:
            continue
        label = name[: -len(case) - 1]
        got = parse(case, open(path).read())
        if got:
            out.setdefault(label, {}).setdefault(case, []).append(got)
    res = {}
    for label, cases in out.items():
        res[label] = {}
        for case, runs in cases.items():
            res[label][case] = {k: statistics.median(r[k] for r in runs) for k in runs[0]}
    json.dump(res, sys.stdout, indent=1, sort_keys=True)


def k(n):
    return f"{n / 1000:.0f}k" if n < 1_000_000 else f"{n / 1_000_000:.2f}M"


def panel(x0, title, dovy, kafka):
    out = []
    label_w, bar_w, row_h = 160, 250, 22
    out.append(f'<text x="{x0}" y="16" class="cc-title">{title}</text>')
    top = 30
    cases = [c for c in CASES if c in dovy and c in kafka]
    for i, c in enumerate(cases):
        y = top + i * row_h
        if c == "lat":
            ratio = kafka[c]["p99"] / max(dovy[c]["p99"], 1)
            tip = (f"{NAMES[c]}: Dovy p50 {dovy[c]['p50']:.0f} ms, p99 {dovy[c]['p99']:.0f} ms; "
                   f"Kafka p50 {kafka[c]['p50']:.0f} ms, p99 {kafka[c]['p99']:.0f} ms")
        else:
            ratio = dovy[c]["rate"] / kafka[c]["rate"]
            tip = f"{NAMES[c]}: Dovy {k(dovy[c]['rate'])} records/s, Kafka {k(kafka[c]['rate'])} records/s ({ratio:.0%})"
        w = max(2, min(ratio, 1.2) * bar_w)
        out.append(f'<text x="{x0 + label_w - 8}" y="{y + 14}" class="cc-label" text-anchor="end">{NAMES[c]}</text>')
        out.append(f'<g class="cc-bar"><title>{tip}</title>'
                   f'<rect x="{x0 + label_w}" y="{y}" width="{bar_w * 1.2:.0f}" height="{row_h}" fill="transparent"/>'
                   f'<rect x="{x0 + label_w}" y="{y + 4}" width="{w:.1f}" height="{row_h - 8}" rx="4" class="cc-fill"/></g>')
        out.append(f'<text x="{x0 + label_w + w + 5:.1f}" y="{y + 15}" class="cc-value">{ratio:.0%}</text>')
    base = x0 + label_w + bar_w
    bottom = top + len(cases) * row_h
    out.append(f'<line x1="{base}" y1="{top - 4}" x2="{base}" y2="{bottom + 2}" class="cc-redis"/>')
    out.append(f'<text x="{base}" y="{bottom + 16}" class="cc-label" text-anchor="middle">Kafka = 100%</text>')
    return out, bottom + 20


def svg(path, version):
    data = json.load(open(path))
    parts, height = [], 0
    for i, (title, d, kf) in enumerate(PANELS):
        if d in data and kf in data:
            p, h = panel(i * 510, title, data[d], data[kf])
            parts += p
            height = max(height, h)
    print(f'<svg class="cache-chart" viewBox="0 0 1020 {height}" role="img" '
          f'aria-label="Dovy-Stream throughput and latency as a share of Apache Kafka {version}, per case">'
          + "".join(parts) + "</svg>")


if __name__ == "__main__":
    if sys.argv[1] == "summary":
        summary(sys.argv[2])
    else:
        svg(sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else "4.4.0")
