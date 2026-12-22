# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite (27.9): the small transformer language model, the original of
dovy/lm.dovy."""
import os

import torch
from torch import nn

from common import load, train, report, inference

VOCAB, SIZE, LENGTH = 32, 64, 64
steps = int(os.environ.get("AI_STEPS", "200"))
ids = load("lm-train").long()
held = load("lm-test").long()
batch = int(os.environ.get("AI_BATCH", "16"))


class Attention(nn.Module):
    def __init__(self):
        super().__init__()
        self.norm = nn.LayerNorm(SIZE)
        self.attn = nn.MultiheadAttention(SIZE, 4, batch_first=True)
        self.register_buffer("mask", torch.triu(torch.ones(LENGTH, LENGTH, dtype=torch.bool), 1))

    def forward(self, x):
        h = self.norm(x)
        return x + self.attn(h, h, h, attn_mask=self.mask, need_weights=False)[0]


class FeedForward(nn.Module):
    def __init__(self):
        super().__init__()
        self.net = nn.Sequential(nn.LayerNorm(SIZE), nn.Linear(SIZE, 4 * SIZE), nn.GELU(), nn.Linear(4 * SIZE, SIZE))

    def forward(self, x):
        return x + self.net(x)


class Model(nn.Module):
    def __init__(self):
        super().__init__()
        self.tokens = nn.Embedding(VOCAB, SIZE)
        self.positions = nn.Parameter(torch.randn(LENGTH, SIZE) * 0.02)
        self.blocks = nn.Sequential(Attention(), FeedForward(), Attention(), FeedForward())
        self.norm = nn.LayerNorm(SIZE)
        self.head = nn.Linear(SIZE, VOCAB)

    def forward(self, x):
        return self.head(self.norm(self.blocks(self.tokens(x) + self.positions)))


def windows(data, starts):
    x = torch.stack([data[s:s + LENGTH] for s in starts])
    y = torch.stack([data[s + 1:s + LENGTH + 1] for s in starts])
    return x, y


model = Model()
optimizer = torch.optim.AdamW(model.parameters(), lr=3e-3, weight_decay=0.01)
loss_fn = nn.CrossEntropyLoss()
span = len(ids) - LENGTH - 1


def step(i):
    x, y = windows(ids, [((i * batch + b) * 7919) % span for b in range(batch)])
    optimizer.zero_grad()
    loss = loss_fn(model(x).reshape(-1, VOCAB), y.reshape(-1))
    loss.backward()
    torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
    optimizer.step()
    return loss.item()


times, loss = train(steps, batch * LENGTH, step)
with torch.no_grad():
    tx, ty = windows(held, [i * (LENGTH + 1) for i in range(32)])
    accuracy = (model(tx).argmax(-1) == ty).float().mean().item()
inference(model, tx)
report(times, batch * LENGTH, loss, accuracy)
