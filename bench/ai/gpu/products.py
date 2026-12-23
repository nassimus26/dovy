# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The products of products.dovy in PyTorch, timed the same three ways, on the
GPU here (CUDA, ROCm or MPS) and, waited for only, on the CPU."""

import os
import statistics
import time

import torch

SHAPES = (
    "64x64x64,128x128x128,256x256x256,512x512x512,1024x1024x1024,"
    "2304x512x512,2304x512x2048,2304x2048x512,2304x512x18432,2304x18432x512,768x512x2048"
)


def rate(work, most, run):
    run(1)
    at = time.perf_counter()
    run(1)
    times = max(1, min(most, int(0.05 / max(time.perf_counter() - at, 1e-6))))
    rates = []
    for _ in range(5):
        at = time.perf_counter()
        run(times)
        rates.append(work * times / (time.perf_counter() - at) / 1e9)
    return statistics.median(rates)


def measure(shape, device, wait):
    m, k, n = (int(s) for s in shape.split("x"))
    work = m * k * n
    x = (torch.arange(m * k) * 37 % 101).float().mul(0.02).sub(1).reshape(m, k)
    y = (torch.arange(k * n) * 53 % 101).float().mul(0.02).sub(1).reshape(k, n)

    def cpu(times):
        for _ in range(times):
            x @ y

    print(f"{shape}\ttorch cpu\tcpu\t{rate(work, 1000, cpu)}")
    if device is None:
        return
    a, b = x.to(device), y.to(device)

    def queued(times):
        for _ in range(times):
            a @ b
        wait()

    def waited(times):
        for _ in range(times):
            a @ b
            wait()

    def moved(times):
        for _ in range(times):
            (x.to(device) @ y.to(device)).cpu()

    rates = [rate(work, 200, queued), rate(work, 200, waited), rate(work, 20, moved)]
    print(f"{shape}\ttorch {device}\t{device}\t" + "\t".join(str(r) for r in rates))


device, wait = None, None
if torch.cuda.is_available():
    device, wait = "cuda", torch.cuda.synchronize
elif torch.backends.mps.is_available():
    device, wait = "mps", torch.mps.synchronize
with torch.no_grad():
    for shape in os.environ.get("BENCH_SHAPES", SHAPES).split(","):
        measure(shape.strip(), device, wait)
