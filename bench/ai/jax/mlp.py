# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite (27.9): the multilayer perceptron in JAX, as torch/mlp.py."""
import os

import jax
import jax.numpy as jnp
import optax

from common import load, train, report, inference, linear, cross_entropy

steps = int(os.environ.get("AI_STEPS", "192"))
batch = int(os.environ.get("AI_BATCH", "128"))
x, y = load("mlp-x"), load("mlp-y").astype(jnp.int32)
tx, ty = load("mlp-tx"), load("mlp-ty").astype(jnp.int32)
keys = jax.random.split(jax.random.PRNGKey(1), 3)
params = [linear(keys[0], 784, 256), linear(keys[1], 256, 128), linear(keys[2], 128, 10)]


def forward(params, x):
    for layer in params[:-1]:
        x = jax.nn.relu(x @ layer["w"] + layer["b"])
    return x @ params[-1]["w"] + params[-1]["b"]


optimizer = optax.adam(1e-3)
state = optimizer.init(params)


@jax.jit
def update(params, state, xb, yb):
    loss, grads = jax.value_and_grad(lambda p: cross_entropy(forward(p, xb), yb))(params)
    changes, state = optimizer.update(grads, state, params)
    return optax.apply_updates(params, changes), state, loss


def step(i):
    global params, state
    start = (i * batch) % x.shape[0]
    if start + batch > x.shape[0]:
        start = 0
    params, state, loss = update(params, state, x[start:start + batch], y[start:start + batch])
    return loss


times, loss = train(steps, step)
predict = jax.jit(lambda v: forward(params, v))
accuracy = float(jnp.mean(predict(tx).argmax(1) == ty))
inference(predict, tx)
report(times, batch, loss, accuracy)
