#!/usr/bin/env python3
"""Draws the Dovy-Cache vs Redis chart from a summary JSON (see run.sh).

Usage: chart.py SUMMARY.json > snippet.html

The snippet is an inline SVG using the site's colours (CSS variables), so it
follows the light and dark themes. Each bar is Dovy's throughput as a share
of Redis's on the same test; the dashed line is Redis.
"""
import json
import sys

PANELS = [
    ("One node", "dovy-P1", "redis-P1"),
    ("One node, 16 commands pipelined", "dovy-P16", "redis-P16"),
    ("Three nodes, one command at a time", "cl-dovy-P1", "cl-redis-P1"),
    ("Three nodes, 16 commands pipelined", "cl-dovy-P16", "cl-redis-P16"),
]
ORDER = ["SET", "GET", "INCR", "LPUSH", "RPOP", "SADD", "HSET", "ZADD", "LRANGE_100", "MSET"]


def k(n):
    return f"{n / 1000:.0f}k" if n < 1_000_000 else f"{n / 1_000_000:.2f}M"


def panel(x0, y0, title, dovy, redis):
    out = []
    label_w, bar_w, row_h = 92, 300, 22
    tests = [t for t in ORDER if t in dovy and t in redis]
    out.append(f'<text x="{x0}" y="{y0 + 16}" class="cc-title">{title}</text>')
    top = y0 + 30
    scale = bar_w / 1.0  # 100% of Redis spans bar_w
    for i, t in enumerate(tests):
        y = top + i * row_h
        ratio = dovy[t] / redis[t]
        w = max(2, min(ratio, 1.2) * scale)
        name = "LRANGE 100" if t == "LRANGE_100" else t
        tip = f"{name}: Dovy {k(dovy[t])}/s, Redis {k(redis[t])}/s ({ratio:.0%})"
        out.append(f'<text x="{x0 + label_w - 8}" y="{y + 14}" class="cc-label" text-anchor="end">{name}</text>')
        out.append(f'<g class="cc-bar"><title>{tip}</title>'
                   f'<rect x="{x0 + label_w}" y="{y}" width="{bar_w * 1.2:.0f}" height="{row_h}" fill="transparent"/>'
                   f'<rect x="{x0 + label_w}" y="{y + 4}" width="{w:.1f}" height="{row_h - 8}" rx="4" class="cc-fill"/></g>')
        out.append(f'<text x="{x0 + label_w + w + 5:.1f}" y="{y + 15}" class="cc-value">{ratio:.0%}</text>')
    base = x0 + label_w + scale
    bottom = top + len(tests) * row_h
    out.append(f'<line x1="{base}" y1="{top - 4}" x2="{base}" y2="{bottom + 2}" class="cc-redis"/>')
    out.append(f'<text x="{base}" y="{bottom + 16}" class="cc-label" text-anchor="middle">Redis = 100%</text>')
    return out, bottom + 20


def main():
    data = json.load(open(sys.argv[1]))
    parts, height, y = [], 0, 0
    # Two panels a row: one node above, three nodes below.
    for i, (title, d, r) in enumerate(PANELS):
        if i > 0 and i % 2 == 0:
            y = height + 24
        p, h = panel((i % 2) * 510, y, title, data[d], data[r])
        parts += p
        height = max(height, h)
    svg = (f'<svg class="cache-chart" viewBox="0 0 1020 {height}" role="img" '
           f'aria-label="Dovy-Cache throughput as a share of Redis 8.12.2, per command">'
           + "".join(parts) + "</svg>")
    print(svg)


if __name__ == "__main__":
    main()
