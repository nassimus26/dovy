# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The original of seq_train.dovy: the same shapes, random data, AdamW,
clipping at 1."""
import os
import statistics
import time

import torch
import torch.nn as nn

VOCAB, SIZE, HEADS, LAYERS, BATCH, LENGTH, MEM, GRU_STEPS = 700, 104, 4, 4, 24, 96, 260, 160
steps = int(os.environ.get("BENCH_STEPS", "6"))
which = os.environ.get("BENCH", "all")
torch.set_num_threads(int(os.environ.get("AI_THREADS", "4")))
torch.manual_seed(0)


def report(name, times, loss):
    print(f"{name} first_step_ms {times[0]:.1f}")
    print(f"{name} step_ms {statistics.median(times[1:]):.1f}")
    print(f"{name} loss {loss:.4f}")


if which in ("all", "decoder"):
    emb = nn.Embedding(VOCAB, SIZE)
    blocks = nn.ModuleList([
        nn.TransformerDecoderLayer(SIZE, HEADS, 4 * SIZE, 0.0, "gelu", batch_first=True, norm_first=True)
        for _ in range(LAYERS)])
    norm, head = nn.LayerNorm(SIZE), nn.Linear(SIZE, VOCAB)
    params = [p for m in (emb, blocks, norm, head) for p in m.parameters()]
    opt = torch.optim.AdamW(params, lr=1e-4, weight_decay=0.01)
    mask = nn.Transformer.generate_square_subsequent_mask(LENGTH)
    times = []
    for step in range(steps):
        ids = torch.randint(0, VOCAB, (BATCH, LENGTH))
        memory = torch.randn(BATCH, MEM, SIZE)
        labels = torch.randint(0, VOCAB, (BATCH * LENGTH,))
        t0 = time.perf_counter()
        x = emb(ids)
        for b in blocks:
            x = b(x, memory, tgt_mask=mask, tgt_is_causal=True)
        loss = nn.functional.cross_entropy(head(norm(x)).reshape(-1, VOCAB), labels)
        opt.zero_grad()
        loss.backward()
        torch.nn.utils.clip_grad_norm_(params, 1.0)
        opt.step()
        times.append((time.perf_counter() - t0) * 1000)
    report("decoder", times, loss.item())
if which in ("all", "gru"):
    gru = nn.GRU(SIZE, SIZE, batch_first=True)
    opt = torch.optim.AdamW(gru.parameters(), lr=1e-4, weight_decay=0.01)
    times = []
    for step in range(steps):
        x = torch.randn(BATCH, GRU_STEPS, SIZE)
        t0 = time.perf_counter()
        y, _ = gru(x)
        loss = (y * y).mean()
        opt.zero_grad()
        loss.backward()
        torch.nn.utils.clip_grad_norm_(gru.parameters(), 1.0)
        opt.step()
        times.append((time.perf_counter() - t0) * 1000)
    report("gru", times, loss.item())
