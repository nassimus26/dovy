# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""PyTorch's side of blas.dovy: the same shapes, the same three figures."""
import os, time, torch

if os.environ.get("AI_THREADS"):
    torch.set_num_threads(int(os.environ["AI_THREADS"]))
print("# torch")
for way, m, k, n in [
    ("a@b.t", 2304, 512, 512), ("a@b.t", 2304, 512, 2048), ("a@b.t", 2304, 2048, 512), ("a@b.t", 2304, 512, 18432),
    ("a@b", 2304, 18432, 512), ("a@b", 2304, 2048, 512), ("a.t@b", 512, 2304, 512), ("a.t@b", 512, 2304, 2048),
    ("a@b.t", 768, 512, 2048), ("a@b.t", 256, 512, 512), ("a@b.t", 128, 256, 256), ("a.t@b", 256, 128, 256),
]:
    a = torch.randn(k, m).t() if way == "a.t@b" else torch.randn(m, k)
    b = torch.randn(n, k).t() if way == "a@b.t" else torch.randn(k, n)
    work = m * k * n
    rounds = max(7, min(400, int(4e10 / work)))
    times, busy, started = [], time.process_time(), time.perf_counter()
    for _ in range(rounds):
        t = time.perf_counter(); a @ b; times.append(time.perf_counter() - t)
    cores = (time.process_time() - busy) / (time.perf_counter() - started)
    times.sort()
    print(f"{m}x{k}x{n} {way} {work / times[0] / 1e9:.1f} {work / times[rounds // 2] / 1e9:.1f} {cores:.1f}")
