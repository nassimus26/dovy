# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Training memory: the original of block.dovy."""
import os, time, torch
from torch import nn
B, L, D, H = int(os.environ.get("B", "8")), int(os.environ.get("L", "256")), 512, 8
torch.manual_seed(1)
class Block(nn.Module):
    def __init__(s):
        super().__init__()
        s.n1, s.n2 = nn.LayerNorm(D), nn.LayerNorm(D)
        s.attn = nn.MultiheadAttention(D, H, batch_first=True)
        s.ff = nn.Sequential(nn.Linear(D, 4 * D), nn.GELU(), nn.Linear(4 * D, D))
        s.register_buffer("mask", torch.triu(torch.ones(L, L, dtype=torch.bool), 1))
    def forward(s, x):
        h = s.n1(x)
        x = x + s.attn(h, h, h, attn_mask=s.mask, need_weights=False)[0]
        return x + s.ff(s.n2(x))
m = nn.Sequential(Block(), Block())
opt = torch.optim.AdamW(m.parameters(), lr=1e-3)
x = torch.randn(B, L, D)
times = []
for i in range(4):
    t = time.perf_counter()
    opt.zero_grad()
    y = m(x)
    (y * y).mean().backward()
    opt.step()
    times.append((time.perf_counter() - t) * 1000)
print("step_ms", sorted(times[1:])[1])
