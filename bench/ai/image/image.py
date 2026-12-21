# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The original of image.dovy: an encoder and a decoder of convolutions on
random data."""
import os
import statistics
import time

import torch
from torch import nn

torch.set_num_threads(int(os.environ.get("AI_THREADS", "4")))
steps = int(os.environ.get("AI_STEPS", "12"))
batch = int(os.environ.get("AI_BATCH", "8"))
side = int(os.environ.get("AI_SIDE", "64"))
wide = int(os.environ.get("AI_WIDTH", "32"))
torch.manual_seed(1)
x = torch.randn(batch, 3, side, side)
y = torch.randn(batch, 3, side, side)
model = nn.Sequential(
    nn.Conv2d(3, wide, 3, padding=1), nn.GroupNorm(8, wide), nn.SiLU(),
    nn.Conv2d(wide, 2 * wide, 3, stride=2, padding=1), nn.GroupNorm(8, 2 * wide), nn.SiLU(),
    nn.Conv2d(2 * wide, 2 * wide, 3, padding=1), nn.GroupNorm(8, 2 * wide), nn.SiLU(),
    nn.ConvTranspose2d(2 * wide, wide, 4, stride=2, padding=1), nn.GroupNorm(8, wide), nn.SiLU(),
    nn.Conv2d(wide, 3, 3, padding=1),
)
optimizer = torch.optim.Adam(model.parameters(), lr=1e-3)
times = []
for _ in range(steps):
    started = time.perf_counter()
    optimizer.zero_grad()
    loss = nn.functional.mse_loss(model(x), y)
    loss.backward()
    optimizer.step()
    times.append((time.perf_counter() - started) * 1000)
print("step_ms", statistics.median(times[1:]))
print("loss", loss.item())
