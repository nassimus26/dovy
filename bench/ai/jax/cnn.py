# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite (27.9): the convolutional image classifier in JAX, as
torch/cnn.py."""
import os

import jax
import jax.numpy as jnp
import numpy as np
import optax

from common import load, train, report, inference, linear, cross_entropy

steps = int(os.environ.get("AI_STEPS", "128"))
batch = int(os.environ.get("AI_BATCH", "64"))
x, y = load("cnn-x"), load("cnn-y").astype(jnp.int32)
tx, ty = load("cnn-tx"), load("cnn-ty").astype(jnp.int32)


def conv(key, c_in, c_out):
    k1, k2 = jax.random.split(key)
    bound = 1 / np.sqrt(c_in * 9)
    return {"w": jax.random.uniform(k1, (c_out, c_in, 3, 3), minval=-bound, maxval=bound),
            "b": jax.random.uniform(k2, (c_out,), minval=-bound, maxval=bound)}


keys = jax.random.split(jax.random.PRNGKey(1), 3)
params = {"c1": conv(keys[0], 1, 8), "c2": conv(keys[1], 8, 16), "fc": linear(keys[2], 16 * 7 * 7, 10)}


def block(p, x):
    x = jax.lax.conv_general_dilated(x, p["w"], (1, 1), ((1, 1), (1, 1)), dimension_numbers=("NCHW", "OIHW", "NCHW"))
    x = jax.nn.relu(x + p["b"][None, :, None, None])
    return jax.lax.reduce_window(x, -jnp.inf, jax.lax.max, (1, 1, 2, 2), (1, 1, 2, 2), "VALID")


def forward(params, x):
    x = block(params["c2"], block(params["c1"], x))
    return x.reshape(x.shape[0], -1) @ params["fc"]["w"] + params["fc"]["b"]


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
