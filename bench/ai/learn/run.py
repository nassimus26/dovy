# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compares Dovy's `learn` package with scikit-learn: scikit.py writes the
datasets and fits scikit-learn's models, learn.dovy (built with
`dovy build --release`) fits learn's on the same data, each on one
thread and on every core (DOVY_THREADS, LEARN_THREADS). Writes the fit
times and held-out scores as JSON and Markdown, and the chart
assets/bench/learn-fit-time.svg.

  python3 bench/ai/learn/run.py --python /opt/torchenv/bin/python \
      --out bench/results/DATE-learn-cpu-linux-x64
"""
import argparse
import json
import os
import platform
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
import importlib.util  # noqa: E402

# bench/ai/chart.py, which imports bench/chart.py as `chart`.
_spec = importlib.util.spec_from_file_location("aichart", os.path.join(HERE, "..", "chart.py"))
aichart = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(aichart)

base = aichart.base


def lines(cmd, env):
    out = subprocess.run(cmd, env=env, check=True, capture_output=True, text=True).stdout
    rows = {}
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 3:
            rows[parts[0]] = {"fit_ms": float(parts[1]), "score": float(parts[2])}
    return rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dovy", default="target/release/dovy")
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--data", default="target/learn-data")
    ap.add_argument("--cpu", default="native")
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    cores = os.cpu_count()
    exe = os.path.abspath("target/learn-bench")
    subprocess.run([args.dovy, "build", os.path.join(HERE, "learn.dovy"), "-o", exe, "--release", "--cpu", args.cpu], check=True)
    version = subprocess.run([args.dovy, "--version"], capture_output=True, text=True).stdout.strip()
    sk = subprocess.run([args.python, "-c", "import sklearn, sys; print(sklearn.__version__, sys.version.split()[0])"],
                        capture_output=True, text=True, check=True).stdout.split()
    runs = {}
    for threads in (1, cores):
        env = dict(os.environ, LEARN_THREADS=str(threads), OMP_NUM_THREADS=str(threads))
        runs[f"scikit-learn, {threads} thread" + ("s" if threads > 1 else "")] = lines([args.python, os.path.join(HERE, "scikit.py"), args.data], env)
        env = dict(os.environ, LEARN_DATA=args.data, DOVY_THREADS=str(threads))
        runs[f"Dovy, {threads} thread" + ("s" if threads > 1 else "")] = lines([exe], env)
    models = []
    for name in runs["Dovy, 1 thread"]:
        models.append({"title": name, "results": {label: r[name] for label, r in runs.items()}})
    result = {"date": time.strftime("%Y-%m-%d"), "machine": f"{platform.system()} {platform.machine()}, {cores} cores",
              "cpu": aichart_cpu(), "dovy_cpu": args.cpu, "cores": cores,
              "versions": {"dovy": version, "scikit_learn": sk[0], "python": sk[1]}, "models": models}
    with open(args.out + ".json", "w") as f:
        json.dump(result, f, indent=2)
    with open(args.out + ".md", "w") as f:
        f.write(markdown(result))
    draw_chart(result, os.path.join(HERE, "..", "..", "..", "assets", "bench", "learn-fit-time.svg"))
    print(markdown(result))


def aichart_cpu():
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor()


def markdown(r):
    v = r["versions"]
    out = [f"# `learn` against scikit-learn, {r['date']}", "",
           f"Machine: {r['machine']} ({r['cpu']}). {v['dovy']} (`--cpu {r['dovy_cpu']}`); scikit-learn {v['scikit_learn']} "
           f"(Python {v['python']}). Fit times are medians of 3 fits. Programs: `bench/ai/learn/`.", "",
           "| Model | " + " | ".join(f"{k} (ms)" for k in r["models"][0]["results"]) + " | Score, Dovy | Score, scikit-learn |",
           "|---" * (len(r["models"][0]["results"]) + 3) + "|"]
    for m in r["models"]:
        res = m["results"]
        sk = next(v for k, v in res.items() if k.startswith("scikit"))
        out.append(f"| {m['title']} | " + " | ".join(f"{x['fit_ms']:.1f}" for x in res.values())
                   + f" | {res['Dovy, 1 thread']['score']:.4f} | {sk['score']:.4f} |")
    out.append("")
    return "\n".join(out)


def draw_chart(data, path):
    """scikit-learn's fit time relative to Dovy's at the same thread count."""
    width, left, right = 760, 230, 90
    top = 110
    row_h, bar_h, gap = 22, 14, 14
    cores = data["cores"]
    pairs = [("1 thread", "s-C"), (f"{cores} threads", "s-Rust")]
    rows = []
    for m in data["models"]:
        res = m["results"]
        rows.append((m["title"], [(f"scikit-learn, {t}", cls, res[f"scikit-learn, {t}"]["fit_ms"] / res[f"Dovy, {t}"]["fit_ms"],
                                    res[f"scikit-learn, {t}"]["fit_ms"], res[f"Dovy, {t}"]["fit_ms"]) for t, cls in pairs]))
    ratios = [r for _, s in rows for _, _, r, _, _ in s] + [1]
    bottom = top + sum(row_h * len(s) + gap + 18 for _, s in rows)
    axis = aichart.WideAxis(min(ratios), max(ratios), left, width - right)
    grid, line = base.axis_layer(axis, top - 2, bottom, "scikit-learn faster", "scikit-learn slower")
    body = [grid]
    x = left
    for t, cls in pairs:
        body.append(f'<rect class="{cls}" x="{x}" y="{top - 40}" width="10" height="10" rx="2"/>')
        body.append(f'<text class="label" x="{x + 16}" y="{top - 31}">{base.esc("Both on " + t)}</text>')
        x += 190
    y = top
    for title, s in rows:
        body.append(f'<text class="group" x="20" y="{y + 13}">{base.esc(title)}</text>')
        y += 18
        for k, cls, ratio, value, dovy in s:
            body.append(f'<g><title>{base.esc(k)}: {value:.1f} ms ({base.fmt_ratio(ratio)} Dovy\'s {dovy:.1f} ms)</title>')
            body.append(f'<text class="label" x="{left - 10}" y="{y + 15}" text-anchor="end">{base.esc(k)}</text>')
            body.append(base.bar(axis(1), axis(ratio), y + (row_h - bar_h) / 2, bar_h, cls))
            vx = axis(ratio) + (6 if ratio >= 1 else -6)
            anchor = "start" if ratio >= 1 else "end"
            body.append(f'<text class="value" x="{vx:.1f}" y="{y + 15}" text-anchor="{anchor}">{base.fmt_ratio(ratio)}</text></g>')
            y += row_h
        y += gap
    body.append(line)
    v = data["versions"]
    sub = [f"{v['dovy']} against scikit-learn {v['scikit_learn']}, {data['machine']}, {data['date']}",
           "Same data and parameters; median of 3 fits; Dovy built with --cpu " + data["dovy_cpu"]]
    with open(path, "w") as f:
        f.write(base.frame(width, bottom + 50, "Fit time: scikit-learn relative to Dovy's learn", sub, "".join(body)))


if __name__ == "__main__":
    main()
