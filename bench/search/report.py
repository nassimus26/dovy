# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""The tables and charts of README.md, from the files run.py writes.

    python3 bench/search/report.py bench/search/results/DATE

The folder holds dovy-gin.json, dovy-bm25.json, postgres.json and
elastic.json.
"""

import json
import sys

ENGINES = [
    ("dovy-bm25", "bm25", "Dovy-DB, `search` index"),
    ("elastic", "bm25", "Elasticsearch"),
    ("dovy-gin", "gin", "Dovy-DB, `gin`"),
    ("postgres", "gin", "PostgreSQL, `gin`"),
]
ROWS = [
    ("any", "Any word of a question, ranked"),
    ("all", "All of three words, ranked"),
    ("phrase", "A phrase, ranked"),
    ("prefix", "A prefix, ranked"),
    ("count", "Count of all of three words"),
]


def main():
    got = {e: json.load(open(f"{sys.argv[1]}/{e}.json")) for e, _, _ in ENGINES}
    part = {e: got[e][k] for e, k, _ in ENGINES}
    print("| | " + " | ".join(n for _, _, n in ENGINES) + " |")
    print("|---|" + "---|" * len(ENGINES))

    def row(name, value):
        print(f"| {name} | " + " | ".join(value(e) for e, _, _ in ENGINES) + " |")

    load = {e: part[e].get("load_s", got[e].get("load_s")) for e, _, _ in ENGINES}
    row("Load, in batches of 500 (s)", lambda e: f"{load[e]:.1f}")
    row("Documents a second", lambda e: f"{got[e]['docs'] / load[e]:,.0f}")
    row("Updates a second, one at a time", lambda e: f"{part[e].get('updates_per_s', got[e].get('updates_per_s')):,.0f}")
    row("On disk (MB)", lambda e: f"{got[e]['store_bytes'] / 1e6:.0f}" if "store_bytes" in got[e] else "")
    row("Server memory after the run (MiB)", lambda e: f"{got[e]['memory_mib']:.0f}" if "memory_mib" in got[e] else "")
    row("nDCG@10", lambda e: f"{part[e]['ndcg10']:.4f}" if "ndcg10" in part[e] else "")
    for k, name in ROWS:
        row(f"{name}: p50 / p95 (ms)", lambda e: f"{part[e][k]['p50_ms']:.2f} / {part[e][k]['p95_ms']:.2f}" if k in part[e] else "")
    row("An empty request: p50 (ms)", lambda e: f"{got[e]['ping']['p50_ms']:.2f}")

    pairs = list(zip(part["dovy-gin"]["top"], part["postgres"]["top"]))
    print(f"\n`ts_rank` gave the same ten posts in the same order for {sum(a == b for a, b in pairs)} of {len(pairs)} questions.")
    pairs = list(zip(part["dovy-bm25"]["top"], part["elastic"]["top"]))
    print(f"\nThe two BM25 lists share {sum(len(set(a) & set(b)) for a, b in pairs) / len(pairs):.1f} of ten posts on average.\n")

    def chart(title, axis, engines, value):
        names = ", ".join(f'"{n.replace("`", "")}"' for _, _, n in engines)
        nums = [value(e) for e, _, _ in engines]
        print("```mermaid\nxychart-beta horizontal")
        print(f'    title "{title}"\n    x-axis [{names}]\n    y-axis "{axis}" 0 --> {max(nums) * 1.1:.0f}')
        print(f"    bar [{', '.join(str(round(n, 2)) for n in nums)}]\n```\n")

    chart("Loading 57,638 posts (lower is better)", "Seconds", ENGINES, lambda e: load[e])
    chart("The ten best posts for any word of a question, p50 (lower is better)", "Milliseconds", ENGINES, lambda e: part[e]["any"]["p50_ms"])


main()
