# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The models of train.dovy in PyTorch, timed the same way on the GPU here
(CUDA, ROCm or MPS) and on the CPU. The same variables choose what runs:
BENCH_MODELS, BENCH_DEVICES (best, cpu, cuda, mps), BENCH_STEPS, BENCH_RUNS;
BENCH_MIXED=1 computes under autocast in bf16;
BENCH_COMPILE=1 also runs each model through torch.compile. The parameters
are PyTorch's own draw, so the losses are near train.dovy's, not equal."""

import os
import statistics
import time

import torch
import torch.nn.functional as F
from torch import nn

SHAPES = {
    "mlp": ([128, 784], 10, 128, 0.0),
    "mlp-large": ([1024, 784], 10, 1024, 0.0),
    "cnn": ([64, 1, 28, 28], 10, 64, 0.0),
    "gru": ([32, 50, 64], 10, 32 * 50, 1.0),
    "lm": ([16, 64], 32, 16 * 64, 1.0),
    "lm-large": ([16, 256], 256, 16 * 256, 1.0),
}


class Attention(nn.Module):
    def __init__(self, size, heads):
        super().__init__()
        self.heads = heads
        self.qkv = nn.Linear(size, 3 * size)
        self.output = nn.Linear(size, size)

    def forward(self, x):
        b, t, size = x.shape
        q, k, v = self.qkv(x).view(b, t, 3, self.heads, size // self.heads).permute(2, 0, 3, 1, 4)
        y = F.scaled_dot_product_attention(q, k, v, is_causal=True)
        return self.output(y.transpose(1, 2).reshape(b, t, size))


class Block(nn.Module):
    def __init__(self, size, heads):
        super().__init__()
        self.attention = nn.Sequential(nn.LayerNorm(size), Attention(size, heads))
        self.feed = nn.Sequential(nn.LayerNorm(size), nn.Linear(size, 4 * size), nn.GELU(), nn.Linear(4 * size, size))

    def forward(self, x):
        x = x + self.attention(x)
        return x + self.feed(x)


class Transformer(nn.Module):
    def __init__(self, vocabulary, positions, size, heads, blocks):
        super().__init__()
        self.tokens = nn.Embedding(vocabulary, size)
        self.positions = nn.Parameter(torch.randn(positions, size) * 0.02)
        self.blocks = nn.Sequential(*[Block(size, heads) for _ in range(blocks)])
        self.head = nn.Sequential(nn.LayerNorm(size), nn.Linear(size, vocabulary))

    def forward(self, ids):
        return self.head(self.blocks(self.tokens(ids) + self.positions[: ids.shape[1]]))


class Recurrent(nn.Module):
    def __init__(self):
        super().__init__()
        self.gru = nn.GRU(64, 128, num_layers=2, batch_first=True)
        self.head = nn.Linear(128, 10)

    def forward(self, x):
        return self.head(self.gru(x)[0])


def model_of(name):
    if name == "mlp":
        return nn.Sequential(nn.Linear(784, 256), nn.ReLU(), nn.Linear(256, 128), nn.ReLU(), nn.Linear(128, 10))
    if name == "mlp-large":
        return nn.Sequential(nn.Linear(784, 4096), nn.ReLU(), nn.Linear(4096, 4096), nn.ReLU(), nn.Linear(4096, 10))
    if name == "cnn":
        return nn.Sequential(
            nn.Conv2d(1, 8, 3, padding=1), nn.ReLU(), nn.MaxPool2d(2), nn.Conv2d(8, 16, 3, padding=1), nn.ReLU(),
            nn.MaxPool2d(2), nn.Flatten(), nn.Linear(784, 10))
    if name == "gru":
        return Recurrent()
    return Transformer(32, 64, 64, 4, 2) if name == "lm" else Transformer(256, 256, 512, 8, 6)


def batch_of(name, i):
    shape, classes, rows, _ = SHAPES[name]
    n = 1
    for d in shape:
        n *= d
    k = (torch.arange(n, dtype=torch.int64) * 7919 + i * 104729) % 1000003
    x = k % classes if name.startswith("lm") else (k % 2001).float() / 1000 - 1
    return x.view(shape), (torch.arange(rows) * 31 + i * 17) % classes


def wait(device):
    if device == "cuda":
        torch.cuda.synchronize()
    elif device == "mps":
        torch.mps.synchronize()


def bench(name, device, steps, runs, compiled):
    torch.manual_seed(1)
    _, classes, _, clip = SHAPES[name]
    model = model_of(name).to(device)
    parameters = list(model.parameters())
    optimizer = torch.optim.AdamW(parameters, lr=3e-4, weight_decay=0.01, fused=True if device in ("cuda", "mps") else None)
    call = torch.compile(model) if compiled else model
    batches = [batch_of(name, i) for i in range(4)]
    mixed = os.environ.get("BENCH_MIXED") == "1"
    done = 0

    def step():
        nonlocal done
        x, labels = batches[done % 4]
        # `non_blocking` as a training loop would.
        with torch.autocast(device, dtype=torch.bfloat16, enabled=mixed):
            y = call(x.to(device, non_blocking=True)).view(-1, classes)
            loss = F.cross_entropy(y, labels.to(device, non_blocking=True))
        loss.backward()
        if clip > 0:
            nn.utils.clip_grad_norm_(parameters, clip)
        optimizer.step()
        optimizer.zero_grad(set_to_none=True)
        done += 1
        return loss

    begun = time.perf_counter()
    loss = step().item()
    first = (time.perf_counter() - begun) * 1000
    for _ in range(steps - 1):
        step()
    wait(device)
    times = []
    for _ in range(runs):
        at = time.perf_counter()
        for _ in range(steps - 1):
            step()
        loss = step().item()
        wait(device)
        times.append((time.perf_counter() - at) * 1000 / steps)
    on = f"pytorch {device}" + (" (torch.compile)" if compiled else "") + (", mixed" if mixed else "")
    print(f"{name}\t{on}\t{first}\t{statistics.median(times)}\t{loss}", flush=True)


def main():
    steps = int(os.environ.get("BENCH_STEPS") or 20)
    runs = int(os.environ.get("BENCH_RUNS") or 5)
    best = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else None
    for name in (os.environ.get("BENCH_MODELS") or "mlp,cnn,gru,lm").split(","):
        for on in (os.environ.get("BENCH_DEVICES") or "best,cpu").split(","):
            device = {"best": best, "metal": "mps", "rocm": "cuda"}.get(on.strip(), on.strip())
            if device not in ("cuda", "mps", "cpu"):
                continue
            for compiled in [False, True] if os.environ.get("BENCH_COMPILE") else [False]:
                bench(name.strip(), device, steps, runs, compiled)


main()
