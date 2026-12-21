# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite: the larger transformer language model of large.dovy in
PyTorch, from the same primitive operations (no nn layers): token and
positional embeddings of 512, four pre-norm blocks of causal attention with
8 heads and a GELU feed-forward of 2048, a final LayerNorm, a linear head
over 32 characters, cross-entropy, Adam with the same settings.

Environment: AI_DATA, AI_STEPS (6), AI_BATCH (8), AI_THREADS,
LARGE_NORM=manual|builtin (builtin: torch.nn.functional.layer_norm),
LARGE_SIZE (512), LARGE_LAYERS (4), LARGE_LENGTH (256)."""
import math
import os
import time

import numpy as np
import torch
import torch.nn.functional as F

threads = os.environ.get("AI_THREADS")
if threads:
    torch.set_num_threads(int(threads))
torch.manual_seed(1)

VOCAB, HEADS = 32, 8
DATA = os.environ.get("AI_DATA", "target/ai-data")
steps = int(os.environ.get("AI_STEPS", "6"))
batch = int(os.environ.get("AI_BATCH", "8"))
size = int(os.environ.get("LARGE_SIZE", "512"))
layers = int(os.environ.get("LARGE_LAYERS", "4"))
length = int(os.environ.get("LARGE_LENGTH", "256"))
builtin = os.environ.get("LARGE_NORM", "manual") == "builtin"
data = torch.from_numpy(np.load(f"{DATA}/lm-train.npy")).long()


def manual_norm(x, g, b):
    centered = x - x.mean(-1, keepdim=True)
    variance = (centered * centered).mean(-1, keepdim=True)
    return centered / (variance + 1e-5).sqrt() * g + b


def norm(x, g, b):
    return F.layer_norm(x, (x.shape[-1],), g, b, 1e-5) if builtin else manual_norm(x, g, b)


def weight(*shape):
    return (torch.randn(*shape) * 0.02).requires_grad_()


def initial():
    ps = [weight(VOCAB, size), weight(length, size)]
    for _ in range(layers):
        ps += [torch.ones(size), torch.zeros(size)]
        ps += [weight(size, size) for _ in range(4)]
        ps += [torch.ones(size), torch.zeros(size)]
        ps += [weight(size, 4 * size), torch.zeros(4 * size), weight(4 * size, size), torch.zeros(size)]
    ps += [torch.ones(size), torch.zeros(size), weight(size, VOCAB), torch.zeros(VOCAB)]
    return [p.detach().requires_grad_() for p in ps]


mask = torch.triu(torch.full((length, length), -1e9), 1)
width = size // HEADS
scale = 1.0 / math.sqrt(width)


def lm_loss(ps, ids, targets):
    x = (ps[0][ids].reshape(batch, length, size) + ps[1]).reshape(batch * length, size)
    for l in range(layers):
        p = 2 + 12 * l
        h = norm(x, ps[p], ps[p + 1])
        q = (h @ ps[p + 2]).reshape(batch, length, HEADS, width).transpose(1, 2)
        k = (h @ ps[p + 3]).reshape(batch, length, HEADS, width).transpose(1, 2)
        v = (h @ ps[p + 4]).reshape(batch, length, HEADS, width).transpose(1, 2)
        scores = (q @ k.transpose(-2, -1)) * scale + mask
        attended = (scores.softmax(-1) @ v).transpose(1, 2).reshape(batch * length, size)
        x = x + attended @ ps[p + 5]
        f = norm(x, ps[p + 6], ps[p + 7])
        x = x + F.gelu(f @ ps[p + 8] + ps[p + 9]) @ ps[p + 10] + ps[p + 11]
    last = 2 + 12 * layers
    logits = norm(x, ps[last], ps[last + 1]) @ ps[last + 2] + ps[last + 3]
    # Cross-entropy against one-hot targets, as ml.crossEntropyLoss writes it.
    return -(targets * logits.softmax(-1).log()).sum(-1).mean()


ps = initial()
optimizer = torch.optim.Adam(ps, lr=3e-4, betas=(0.9, 0.999), eps=1e-8)
span = len(data) - length - 1
times = []
loss = 0.0
for step in range(steps):
    started = time.perf_counter()
    starts = [((step * batch + b) * 7919) % span for b in range(batch)]
    ids = torch.stack([data[s:s + length] for s in starts]).reshape(-1)
    nxt = torch.stack([data[s + 1:s + length + 1] for s in starts]).reshape(-1)
    targets = F.one_hot(nxt, VOCAB).float()
    optimizer.zero_grad()
    l = lm_loss(ps, ids, targets)
    l.backward()
    optimizer.step()
    times.append((time.perf_counter() - started) * 1000)
    loss = l.item()
    if os.environ.get("LARGE_TRACE"):
        print(f"step {step} loss {loss}")
print(f"first_step_ms {times[0]}")
rest = sorted(times[1:]) or times
print(f"step_ms {rest[len(rest) // 2]}")
print(f"items_per_step {batch * length}")
print(f"loss {loss}")
