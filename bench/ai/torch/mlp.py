# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite (27.9): the multilayer perceptron, the original of dovy/mlp.dovy."""
import os

import torch
from torch import nn

from common import load, train, report, inference

steps = int(os.environ.get("AI_STEPS", "192"))
x, y = load("mlp-x"), load("mlp-y").long()
tx, ty = load("mlp-tx"), load("mlp-ty").long()
batch = int(os.environ.get("AI_BATCH", "128"))
model = nn.Sequential(nn.Linear(784, 256), nn.ReLU(), nn.Linear(256, 128), nn.ReLU(), nn.Linear(128, 10))
optimizer = torch.optim.Adam(model.parameters(), lr=1e-3)
loss_fn = nn.CrossEntropyLoss()


def step(i):
    start = (i * batch) % x.shape[0]
    if start + batch > x.shape[0]:  # a batch past the data starts again from row 0
        start = 0
    optimizer.zero_grad()
    loss = loss_fn(model(x[start:start + batch]), y[start:start + batch])
    loss.backward()
    optimizer.step()
    return loss.item()


times, loss = train(steps, batch, step)
with torch.no_grad():
    accuracy = (model(tx).argmax(1) == ty).float().mean().item()
inference(model, tx)
report(times, batch, loss, accuracy)
