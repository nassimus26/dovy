# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""What the JAX programs of the AI suite share with the PyTorch ones: the
data, the clock and the lines they print. Each step is one jitted
function (forward, backward and the optimizer); its time includes
waiting for the result, and the first step includes compiling it."""
import os
import statistics
import time

import numpy as np

DATA = os.environ.get("AI_DATA", "target/ai-data")
threads = os.environ.get("AI_THREADS")
if threads:
    # XLA's CPU client: one intra-op thread when asked for one.
    os.environ["XLA_FLAGS"] = os.environ.get("XLA_FLAGS", "") + (
        " --xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1" if threads == "1" else "")

import jax  # noqa: E402
import jax.numpy as jnp  # noqa: E402


def load(name):
    return jnp.asarray(np.load(f"{DATA}/{name}.npy"))


def train(steps, step):
    times, loss = [], 0.0
    for i in range(steps):
        started = time.perf_counter()
        loss = float(step(i))
        times.append((time.perf_counter() - started) * 1000)
    return times, loss


inferred = None


def inference(forward, x):
    """As the PyTorch programs: a forward pass on one example, 200 times,
    and on all of `x`, 20 times (each shape compiled before timing)."""
    global inferred
    forward(x[0:1]).block_until_ready()
    forward(x).block_until_ready()
    one, whole = [], []
    for i in range(200):
        row = x[i % x.shape[0]:i % x.shape[0] + 1]
        started = time.perf_counter()
        forward(row).block_until_ready()
        one.append((time.perf_counter() - started) * 1000)
    for _ in range(20):
        started = time.perf_counter()
        forward(x).block_until_ready()
        whole.append((time.perf_counter() - started) * 1000)
    inferred = (statistics.median(one), statistics.median(whole), x.shape[0])


def report(times, items, loss, accuracy):
    if inferred:
        print(f"infer_one_ms {inferred[0]}")
        print(f"infer_batch_ms {inferred[1]}")
        print(f"infer_batch_items {inferred[2]}")
    print(f"first_step_ms {times[0]}")
    print(f"step_ms {sorted(times[1:])[len(times[1:]) // 2]}")
    print(f"items_per_step {items}")
    print(f"loss {loss}")
    print(f"accuracy {accuracy}")


def linear(key, n_in, n_out):
    """PyTorch's default initialisation of nn.Linear."""
    k1, k2 = jax.random.split(key)
    bound = 1 / np.sqrt(n_in)
    return {"w": jax.random.uniform(k1, (n_in, n_out), minval=-bound, maxval=bound),
            "b": jax.random.uniform(k2, (n_out,), minval=-bound, maxval=bound)}


def cross_entropy(logits, labels):
    return -jnp.mean(jnp.take_along_axis(jax.nn.log_softmax(logits), labels[:, None], axis=1))
