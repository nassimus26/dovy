# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite (27.9): the convolutional image classifier, the original of
dovy/cnn.dovy."""
import os

import torch
from torch import nn

from common import load, train, report, inference

steps = int(os.environ.get("AI_STEPS", "128"))
x, y = load("cnn-x"), load("cnn-y").long()
tx, ty = load("cnn-tx"), load("cnn-ty").long()
batch = int(os.environ.get("AI_BATCH", "64"))
model = nn.Sequential(
    nn.Conv2d(1, 8, 3, padding=1), nn.ReLU(), nn.MaxPool2d(2),
    nn.Conv2d(8, 16, 3, padding=1), nn.ReLU(), nn.MaxPool2d(2),
    nn.Flatten(), nn.Linear(16 * 7 * 7, 10),
)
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
