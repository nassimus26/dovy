# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Training memory: the original of conv.dovy."""
import os, time, torch
from torch import nn
B, S = int(os.environ.get("B", "8")), int(os.environ.get("S", "128"))
torch.manual_seed(1)
m = nn.Sequential(nn.Conv2d(3, 64, 3, padding=1), nn.ReLU(), nn.Conv2d(64, 64, 3, padding=1), nn.ReLU(), nn.MaxPool2d(2),
                  nn.Conv2d(64, 128, 3, padding=1), nn.ReLU(), nn.Conv2d(128, 128, 3, padding=1), nn.ReLU(), nn.MaxPool2d(2),
                  nn.Conv2d(128, 256, 3, padding=1), nn.ReLU(), nn.MaxPool2d(2), nn.Flatten(), nn.Linear(256 * (S // 8) ** 2, 10))
opt = torch.optim.Adam(m.parameters(), lr=1e-3)
x = torch.randn(B, 3, S, S)
times = []
for i in range(3):
    t = time.perf_counter(); opt.zero_grad(); y = m(x); (y * y).mean().backward(); opt.step()
    times.append((time.perf_counter() - t) * 1000)
print("step_ms", sorted(times[1:])[0])
