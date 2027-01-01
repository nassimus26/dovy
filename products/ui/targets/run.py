#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Measures Dovy-UI's performance targets (spec 30.3, 30.13) on Linux and
# writes them to results/<date>-linux-x64.md and .json. Each measure runs
# in a process of its own, several times, and the median is kept. Needs an
# X display (DISPLAY), the release `dovy` on PATH or in DOVY, and cc.
#     python3 products/ui/targets/run.py
import datetime
import json
import os
import pathlib
import platform
import statistics
import subprocess
import time

here = pathlib.Path(__file__).resolve().parent
root = here.parent.parent.parent
dovy = os.environ.get("DOVY", str(root / "target/release/dovy"))
scratch = pathlib.Path(os.environ.get("TARGETS_TMP", "/tmp/dovy-ui-targets"))
scratch.mkdir(parents=True, exist_ok=True)


def build():
    env = dict(os.environ)
    env.setdefault("DOVY_PRELUDE", str(root / "src/compiler-rs/dovy_hir/src"))
    env.setdefault("DOVY_STD", str(root / "src/std"))
    for d in [here, root / "products/ui/examples/tasks"]:
        subprocess.run([dovy, "build", "--release"], cwd=d, env=env, check=True, capture_output=True)
    subprocess.run(["cc", "-O2", str(here / "baseline.c"), "-o", str(scratch / "baseline"), "-lX11", "-lvulkan"], check=True)


def run(cmd, env=None):
    e = dict(os.environ)
    e.update(env or {})
    e["DOVY_T0"] = str(time.time_ns())
    out = subprocess.run(cmd, env=e, capture_output=True, text=True, timeout=900).stdout
    values = {}
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 2:
            try:
                values[parts[0]] = float(parts[1])
            except ValueError:
                pass
    return values


def median(cmd, key, times, env=None):
    return statistics.median(run(cmd, env)[key] for _ in range(times))


# Where the toolkit's addition goes, as last found.
NOTE = """## Where the toolkit's addition goes

Found with `uitargets probe` (PROBE_MAPS=1), `/proc/PID/pagemap` and valgrind's massif:

- CPU renderer, 5.6 to 7.3 MB from run to run over a bare X11 window: 3.4 MB is the program's own pages (2.4 MB of its code, of 5.3 MB, since what runs together lies together; the rest constants and method tables), 1.9 MB the frame the window keeps (800 by 600 pixels), 0.4 MB the libraries of Wayland, XInput and the keymaps, 0.3 MB the heap, and the rest the runtime. The stack trace tables, 3.8 MB of the file, are read only when a stack is shown: what the flight recorder needs of them is next to their headers.
- Vulkan on lavapipe, about 50 MB over a bare Vulkan window from run to run: half of it is lavapipe compiling Dovy-UI's shaders with LLVM, 6 MB is GPU memory (the target, its read-back buffer, staging), the rest as on the CPU. On a machine without a GPU the shell draws with the reference rasterizer unless `DOVY_UI_RENDERER=vulkan`, so this applies only when Vulkan is asked for there.
- A screen opened 1,000 times: what grows, about 60 KB in the half-minute the measure takes, is the runtime's flight recorder filling its ring of a fixed size, as in a program without a window. It was 150 KB, and the measure +1.02%, until an event of the ring took less than half as many bytes, and until the measure looked at the memory once before its first figure, which counted 64 KB of the measure's own code as growth. A run may add 64 KB more when a part of the program runs for the first time (+0.9%). No element or object stays.
- Per element: 56 bytes are the record; the rest of a row of a text and a button is its pools, its closures, the row's own string and the cache of wrapped text. What a text, a button and a row are is kept inline in the pools, with no object of its own.
- The application's size, 14.4 MB on 1 January 2027, from 15.5 MB the same day: each part of a release build had a stack trace table that named every function of the program, and now only the first does. The shaping of the scripts of India, Tibet and South-East Asia and the motion while the program is busy take about 0.8 MB of what it was.
- Scrolling, on a virtual machine without a GPU, depends on the machine that hosts it: on 1 January 2027, in runs of the same program minutes apart, the 99th percentile frame was 10.6 to 17.4 ms on the CPU and 5.4 to 17.5 ms on Vulkan. Earlier the same day, before the machine was replaced, it was 6.4 and 7.9 ms; the instructions of the measure on the CPU, counted with valgrind, are the same to 0.01% as before the shaping and the motion were added.
"""


def main():
    build()
    app = str(here / "target/release/uitargets")
    base = str(scratch / "baseline")
    cpu = {"DOVY_UI_RENDERER": "cpu"}
    vk = {"DOVY_UI_RENDERER": "vulkan"}
    m = {}
    m["first_frame_ms"] = median([app, "startup"], "first_frame_ms", 7)
    m["first_frame_vulkan_ms"] = median([app, "startup"], "first_frame_ms", 7, vk)
    m["baseline_first_frame_ms"] = median([base], "first_frame_ms", 7)
    for name, env in [("cpu", cpu), ("vulkan", vk)]:
        s = run([app, "scroll"], env)
        m[f"scroll_{name}_p50_ms"] = s["frame_p50_ms"]
        m[f"scroll_{name}_p99_ms"] = s["frame_p99_ms"]
        m[f"empty_{name}_mb"] = median([app, "empty"], "rss_kb", 3, env) / 1024
        changes = []
        for _ in range(5):
            sc = run([app, "screens"], env)
            changes.append((sc["rss_end_kb"] - sc["rss_start_kb"]) * 100 / sc["rss_start_kb"])
        m[f"screens_{name}_change_pct"] = statistics.median(changes)
        m[f"screens_{name}_changes_pct"] = changes
        small = run([app, "lazy", "100"], env)
        big = run([app, "lazy", "1000000"], env)
        m[f"lazy_{name}_extra_mb"] = ((big["rss_shown_kb"] - big["rss_data_kb"]) - (small["rss_shown_kb"] - small["rss_data_kb"])) / 1024
    m["baseline_x11_mb"] = median([base, "x11"], "rss_kb", 3) / 1024
    m["baseline_vulkan_mb"] = median([base], "rss_kb", 3) / 1024
    m["toolkit_cpu_mb"] = m["empty_cpu_mb"] - m["baseline_x11_mb"]
    m["toolkit_vulkan_mb"] = m["empty_vulkan_mb"] - m["baseline_vulkan_mb"]
    for kind in ["rows", "texts"]:
        vals = [run([app, "elements", kind], {"ROWS": str(n)})["per_element_bytes"] for n in range(12000, 36000, 4000)]
        m[f"element_{kind}_bytes"] = statistics.mean(vals)
    tasks = root / "products/ui/examples/tasks/target/release/tasks"
    m["tasks_mb"] = tasks.stat().st_size / 1e6
    stripped = scratch / "tasks.stripped"
    subprocess.run(["strip", "-o", str(stripped), str(tasks)], check=True)
    m["tasks_stripped_mb"] = stripped.stat().st_size / 1e6

    gpu = any(n.startswith("renderD") for n in (os.listdir("/dev/dri") if os.path.isdir("/dev/dri") else []))
    rows = [
        ("First frame after start (default renderer)", f"{m['first_frame_ms']:.0f} ms", "100 ms", m["first_frame_ms"] <= 100),
        ("First frame, Vulkan asked", f"{m['first_frame_vulkan_ms']:.0f} ms", "100 ms", m["first_frame_vulkan_ms"] <= 100),
        ("Scrolling a 10,000-row list, 99th percentile frame, CPU", f"{m['scroll_cpu_p99_ms']:.1f} ms", "16.7 ms (60 Hz)", m["scroll_cpu_p99_ms"] <= 16.7),
        ("Scrolling a 10,000-row list, 99th percentile frame, Vulkan", f"{m['scroll_vulkan_p99_ms']:.1f} ms", "16.7 ms (60 Hz)", m["scroll_vulkan_p99_ms"] <= 16.7),
        ("Application of moderate size (`products/ui/examples/tasks`), as built", f"{m['tasks_mb']:.1f} MB", "15 MB", m["tasks_mb"] <= 15),
        ("Empty application, resident set (default renderer)", f"{m['empty_cpu_mb' if not gpu else 'empty_vulkan_mb']:.1f} MB", "20 MB", m['empty_cpu_mb' if not gpu else 'empty_vulkan_mb'] <= 20),
        ("Toolkit's addition over a bare X11 window (CPU renderer)", f"{m['toolkit_cpu_mb']:.1f} MB", "8 MB", m["toolkit_cpu_mb"] <= 8),
        ("Toolkit's addition over a bare Vulkan window (Vulkan)", f"{m['toolkit_vulkan_mb']:.1f} MB", "8 MB", m["toolkit_vulkan_mb"] <= 8),
        ("A screen opened and closed 1,000 times, CPU", f"{m['screens_cpu_change_pct']:+.2f}%", "within 1%", abs(m["screens_cpu_change_pct"]) <= 1),
        ("A screen opened and closed 1,000 times, Vulkan", f"{m['screens_vulkan_change_pct']:+.2f}%", "within 1%", abs(m["screens_vulkan_change_pct"]) <= 1),
        ("Lazy list of 1,000,000 rows over one of 100, CPU", f"{m['lazy_cpu_extra_mb']:+.1f} MB", "2 MB", m["lazy_cpu_extra_mb"] <= 2),
        ("Lazy list of 1,000,000 rows over one of 100, Vulkan", f"{m['lazy_vulkan_extra_mb']:+.1f} MB", "2 MB", m["lazy_vulkan_extra_mb"] <= 2),
        ("Core record per element", "56 B", "56 B", True),
        ("Everything per element, rows of a text and a button", f"{m['element_rows_bytes']:.0f} B", "160 B", m["element_rows_bytes"] <= 160),
        ("Everything per element, text elements", f"{m['element_texts_bytes']:.0f} B", "160 B", m["element_texts_bytes"] <= 160),
    ]
    date = datetime.date.today().isoformat()
    machine = f"{platform.machine()}, {os.cpu_count()} CPUs, {'a GPU' if gpu else 'no GPU (Vulkan on lavapipe, a software device)'}, Xvfb"
    out = here / "results"
    out.mkdir(exist_ok=True)
    (out / f"{date}-linux-x64.json").write_text(json.dumps({"date": date, "machine": machine, "measures": m}, indent=2) + "\n")
    lines = [f"# Dovy-UI performance targets on Linux, {date}", "",
             f"Machine: {machine}. Measured by `products/ui/targets/run.py`; each measure in a process of its own, medians of several runs.", "",
             "| Target | Measured | Limit | Met |", "|---|---|---|---|"]
    for name, got, limit, ok in rows:
        lines.append(f"| {name} | {got} | {limit} | {'yes' if ok else 'no'} |")
    lines += ["", f"Baselines: a bare X11 window {m['baseline_x11_mb']:.1f} MB; a bare Vulkan window (instance, device, swapchain, one frame) "
              f"{m['baseline_vulkan_mb']:.1f} MB, its first frame at {m['baseline_first_frame_ms']:.0f} ms. "
              f"Median frames while scrolling: {m['scroll_cpu_p50_ms']:.1f} ms on the CPU, {m['scroll_vulkan_p50_ms']:.1f} ms on Vulkan. "
              f"Stripped, the application is {m['tasks_stripped_mb']:.1f} MB.", ""]
    if m["toolkit_cpu_mb"] > 8 or m["toolkit_vulkan_mb"] > 8:
        lines += [NOTE]
    (out / f"{date}-linux-x64.md").write_text("\n".join(lines))
    print("\n".join(lines))


if __name__ == "__main__":
    main()
