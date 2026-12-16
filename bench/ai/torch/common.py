# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""What the PyTorch programs of the AI suite share: the data, the clock
and the lines they print, the same as the Dovy programs'."""
import os
import statistics
import time

import numpy as np
import torch

DATA = os.environ.get("AI_DATA", "target/ai-data")
threads = os.environ.get("AI_THREADS")
if threads:
    torch.set_num_threads(int(threads))
torch.manual_seed(1)


def load(name):
    return torch.from_numpy(np.load(f"{DATA}/{name}.npy"))


def train(steps, items, step):
    """Runs `step(i)` (returning the loss) `steps` times and records the time
    of each, as the Dovy programs do."""
    times = []
    loss = 0.0
    for i in range(steps):
        started = time.perf_counter()
        loss = step(i)
        times.append((time.perf_counter() - started) * 1000)
    return times, loss


def report(times, items, loss, accuracy):
    print(f"first_step_ms {times[0]}")
    print(f"step_ms {sorted(times[1:])[len(times[1:]) // 2]}")
    print(f"items_per_step {items}")
    print(f"loss {loss}")
    print(f"accuracy {accuracy}")
