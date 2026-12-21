# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The original of seq.dovy: a GRU over a prompt, four transformer decoder
blocks attending to its states, on random tokens."""
import os
import statistics
import time

import torch
from torch import nn

torch.set_num_threads(int(os.environ.get("AI_THREADS", "4")))
steps = int(os.environ.get("AI_STEPS", "6"))
batch = int(os.environ.get("AI_BATCH", "24"))
prompt = int(os.environ.get("AI_PROMPT", "160"))
length = int(os.environ.get("AI_LENGTH", "96"))
SIZE, CLASSES = 104, 700
torch.manual_seed(1)
source = torch.randint(0, CLASSES, (batch, prompt))
target = torch.randint(0, CLASSES, (batch, length))
labels = torch.randint(0, CLASSES, (batch * length,))


class Model(nn.Module):
    def __init__(self):
        super().__init__()
        self.source = nn.Embedding(CLASSES, SIZE)
        self.target = nn.Embedding(CLASSES, SIZE)
        self.encoder = nn.GRU(SIZE, SIZE, batch_first=True)
        self.blocks = nn.ModuleList(
            nn.TransformerDecoderLayer(SIZE, 4, dim_feedforward=4 * SIZE, dropout=0.0, batch_first=True)
            for _ in range(4))
        self.head = nn.Linear(SIZE, CLASSES)
        self.register_buffer("mask", nn.Transformer.generate_square_subsequent_mask(length))

    def forward(self, source, target):
        memory, _ = self.encoder(self.source(source))
        x = self.target(target)
        for block in self.blocks:
            x = block(x, memory, tgt_mask=self.mask)
        return self.head(x.reshape(-1, SIZE))


model = Model()
optimizer = torch.optim.Adam(model.parameters(), lr=1e-3)
times = []
for _ in range(steps):
    started = time.perf_counter()
    optimizer.zero_grad()
    loss = nn.functional.cross_entropy(model(source, target), labels)
    loss.backward()
    optimizer.step()
    times.append((time.perf_counter() - started) * 1000)
print("step_ms", statistics.median(times[1:]))
print("loss", loss.item())
