# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""PyTorch side of small_batch.dovy: AI_THREADS sets the thread count."""
import os, time, torch
torch.set_num_threads(int(os.environ.get("AI_THREADS", "4")))

def time_it(name, a, b, rounds):
    best = 1e9
    for _ in range(rounds):
        t = time.perf_counter(); c = a @ b; best = min(best, time.perf_counter() - t)
    work = a.shape[0] * a.shape[1] * b.shape[1]
    print(f"{name} {list(a.shape)}@{list(b.shape)} {best * 1000} ms {work / best / 1e9} G/s")

for k, n in [(256, 256), (1024, 1024), (4096, 4096), (4096, 512), (512, 4096), (64, 4096), (4096, 64), (1024, 16)]:
    w = torch.randn(k, n); wt = torch.randn(n, k)
    for m in [1, 2, 4, 8, 11, 12, 16, 24]:
        x = torch.randn(m, k)
        rounds = 5 if k * n >= 4000000 else 30
        time_it("plain", x, w, rounds)
        time_it("b.t", x, wt.t(), rounds)
for m, n in [(256, 256), (1024, 1024), (4096, 4096), (4096, 512), (512, 4096)]:
    for k in [1, 2, 4, 7, 8, 16]:
        x = torch.randn(k, m); g = torch.randn(k, n); xm = torch.randn(m, k)
        rounds = 5 if m * n >= 4000000 else 30
        time_it("a.t", x.t(), g, rounds)
        time_it("fewk", xm, g, rounds)
