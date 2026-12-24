#!/usr/bin/env python3
"""The medians of a run (run.sh) as a summary, a table and bar charts.

    chart.py results.jsonl summary.json table.md charts-dir
"""
import collections
import json
import os
import statistics
import sys

NAMES = {
    "dovydb": "Dovy-DB, over SQL",
    "embedded": "Dovy-DB, in the program",
    "dovycache": "Dovy-Cache",
    "postgres": "PostgreSQL",
    "redis": "Redis",
    "redis-synced": "Redis, every write synced",
}
STYLE = (".t{font:600 16px system-ui,sans-serif;fill:#191919}.s,.n{font:13px system-ui,sans-serif;fill:#666}"
         ".l,.v{font:13px system-ui,sans-serif;fill:#191919}.g{stroke:#e0e0e0;stroke-width:1}.b{fill:#257de0}.o{fill:#8a8a8a}"
         "@media (prefers-color-scheme: dark){.t,.l,.v{fill:#efefef}.s,.n{fill:#9c9c9c}.g{stroke:#3a3a3a}.b{fill:#338ced}.o{fill:#8f8f8f}}")

# file, title, note, unit, [(target, suite, measure, name of the row or none)]
CHARTS = [
    ("queue-added", "Jobs added, one per commit", "Jobs a second, 32 clients", "/s",
     [(t, "queue", "added", None) for t in NAMES]),
    ("queue-done", "Jobs taken and ended", "Jobs a second, 32 workers that take ten at a time and end each alone", "/s",
     [(t, "queue", "done", None) for t in NAMES]),
    ("queue-latency", "From a job added to a worker holding it", "Median, 500 jobs a second, 16 workers that wait; shorter is better", "us",
     [(t, "latency", "p50", None) for t in NAMES]),
    ("cache", "A cache of 50,000 keys that live 60 s", "Operations a second, nine reads for a write, 32 clients", "/s",
     [(t, "cache", "operations", None) for t in NAMES]),
    ("counter", "One counter, 64 clients", "Increments a second; the windowed ones may lose the last 50 ms in a crash", "/s",
     [("dovydb", "counter", "increments", None), ("dovydb", "counter-window", "increments", "Dovy-DB, over SQL, windowed"),
      ("embedded", "counter", "increments", None), ("embedded", "counter-window", "increments", "Dovy-DB, in the program, windowed"),
      ("dovycache", "counter", "increments", None), ("postgres", "counter", "increments", None),
      ("redis", "counter", "increments", None), ("redis-synced", "counter", "increments", None)]),
    ("queue-size", "The queue's size after a million jobs", "MiB on disk right after the last job; held: with a transaction open all along; one run; shorter is better", "MiB",
     [("dovydb", "million", "size at the end", None), ("dovydb", "held", "size at the end", "Dovy-DB, held"),
      ("postgres", "million", "size at the end", None), ("postgres", "held", "size at the end", "PostgreSQL, held")]),
]


def shown(v, unit):
    if unit == "us":
        return f"{v / 1000:,.2f} ms"
    if unit == "MiB":
        return f"{v / 1024:,.1f} MiB"
    return f"{v:,.0f}{unit}"


def draw(title, note, unit, rows):
    left, width, row = 250, 380, 32
    top = max(v for _, _, v in rows) or 1
    height = 66 + row * len(rows)
    label = f"{title}: " + "; ".join(f"{n} {shown(v, unit)}" for _, n, v in rows)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 760 {height}" width="760" height="{height}" role="img" aria-label="{label}">',
           f"<style>{STYLE}</style>", f"<title>{title}</title>",
           f'<text class="t" x="0" y="20">{title}</text>', f'<text class="s" x="0" y="42">{note}</text>',
           f'<line class="g" x1="{left}" y1="54" x2="{left}" y2="{height - 4}"/>']
    for i, (ours, name, v) in enumerate(rows):
        y, w = 58 + i * row, max(2.0, width * v / top)
        r = min(4.0, w)
        out.append(f'<text class="l" x="{left - 10}" y="{y + 16}" text-anchor="end">{name}</text>')
        out.append(f'<path class="{"b" if ours else "o"}" d="M{left},{y} h{w - r:.1f} a{r:.1f},{r:.1f} 0 0 1 {r:.1f},{r:.1f} v{22 - 2 * r:.1f} '
                   f'a{r:.1f},{r:.1f} 0 0 1 -{r:.1f},{r:.1f} h-{w - r:.1f} z"><title>{name}: {shown(v, unit)}</title></path>')
        out.append(f'<text class="v" x="{left + w + 7:.1f}" y="{y + 16}">{shown(v, unit)}</text>')
    return "\n".join(out + ["</svg>", ""])


def main():
    source, summary, table, charts = sys.argv[1:5]
    runs = collections.OrderedDict()
    for line in open(source):
        r = json.loads(line)
        runs.setdefault((r["target"], r["suite"], r["name"], r["unit"]), []).append(r["value"])
    medians = {k: statistics.median(v) for k, v in runs.items()}
    json.dump([{"target": t, "suite": s, "name": n, "unit": u, "median": medians[(t, s, n, u)], "runs": v}
               for (t, s, n, u), v in runs.items()], open(summary, "w"), indent=1)
    with open(table, "w") as f:
        f.write("| Suite | System | Measure | Median | Lowest to highest |\n|---|---|---|---|---|\n")
        for (t, s, n, u), v in sorted(runs.items(), key=lambda kv: (kv[0][1], kv[0][2])):
            if n == "left":
                continue
            f.write(f"| {s} | {NAMES[t]} | {n} | {medians[(t, s, n, u)]:,.0f} {u} | {min(v):,.0f} to {max(v):,.0f} |\n")
    values = {(t, s, n): v for (t, s, n, _), v in medians.items()}
    os.makedirs(charts, exist_ok=True)
    for name, title, note, unit, rows in CHARTS:
        found = [(t in ("dovydb", "embedded", "dovycache"), n or NAMES[t], values[(t, s, m)]) for t, s, m, n in rows if (t, s, m) in values]
        if found:
            open(os.path.join(charts, name + ".svg"), "w").write(draw(title, note, unit, found))


if __name__ == "__main__":
    main()
