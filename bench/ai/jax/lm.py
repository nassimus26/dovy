# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""AI suite (27.9): the small transformer language model in JAX, as
torch/lm.py: pre-norm blocks of causal attention (4 heads) and a GELU
feed-forward, AdamW 3e-3 with weight decay 0.01, clipping at 1."""
import os

import jax
import jax.numpy as jnp
import numpy as np
import optax

from common import load, train, report, inference, linear

VOCAB, SIZE, LENGTH, HEADS = 32, 64, 64, 4
steps = int(os.environ.get("AI_STEPS", "200"))
batch = int(os.environ.get("AI_BATCH", "16"))
ids = np.load(f"{os.environ.get('AI_DATA', 'target/ai-data')}/lm-train.npy").astype(np.int32)
held = np.load(f"{os.environ.get('AI_DATA', 'target/ai-data')}/lm-test.npy").astype(np.int32)


def norm():
    return {"g": jnp.ones(SIZE), "b": jnp.zeros(SIZE)}


def init(key):
    k = iter(jax.random.split(key, 16))
    blocks = []
    for _ in range(2):
        blocks.append({"n1": norm(), "qkv": linear(next(k), SIZE, 3 * SIZE), "out": linear(next(k), SIZE, SIZE),
                       "n2": norm(), "f1": linear(next(k), SIZE, 4 * SIZE), "f2": linear(next(k), 4 * SIZE, SIZE)})
    return {"tokens": jax.random.normal(next(k), (VOCAB, SIZE)), "positions": jax.random.normal(next(k), (LENGTH, SIZE)) * 0.02,
            "blocks": blocks, "norm": norm(), "head": linear(next(k), SIZE, VOCAB)}


def layer_norm(p, x):
    mean = x.mean(-1, keepdims=True)
    var = ((x - mean) ** 2).mean(-1, keepdims=True)
    return (x - mean) / jnp.sqrt(var + 1e-5) * p["g"] + p["b"]


MASK = jnp.tril(jnp.ones((LENGTH, LENGTH), dtype=bool))


def attention(p, x):
    b, t, _ = x.shape
    q, k, v = jnp.split(x @ p["qkv"]["w"] + p["qkv"]["b"], 3, axis=-1)
    heads = lambda m: m.reshape(b, t, HEADS, SIZE // HEADS).transpose(0, 2, 1, 3)
    q, k, v = heads(q), heads(k), heads(v)
    scores = q @ k.transpose(0, 1, 3, 2) / np.sqrt(SIZE // HEADS)
    scores = jnp.where(MASK[:t, :t], scores, -jnp.inf)
    out = (jax.nn.softmax(scores, -1) @ v).transpose(0, 2, 1, 3).reshape(b, t, SIZE)
    return out @ p["out"]["w"] + p["out"]["b"]


def forward(params, x):
    h = params["tokens"][x] + params["positions"][:x.shape[1]]
    for p in params["blocks"]:
        h = h + attention(p, layer_norm(p["n1"], h))
        f = jax.nn.gelu(layer_norm(p["n2"], h) @ p["f1"]["w"] + p["f1"]["b"], approximate=False)
        h = h + f @ p["f2"]["w"] + p["f2"]["b"]
    h = layer_norm(params["norm"], h)
    return h @ params["head"]["w"] + params["head"]["b"]


def loss_of(params, x, y):
    logits = forward(params, x).reshape(-1, VOCAB)
    return -jnp.mean(jnp.take_along_axis(jax.nn.log_softmax(logits), y.reshape(-1)[:, None], axis=1))


params = init(jax.random.PRNGKey(1))
optimizer = optax.chain(optax.clip_by_global_norm(1.0), optax.adamw(3e-3, weight_decay=0.01))
state = optimizer.init(params)


@jax.jit
def update(params, state, xb, yb):
    loss, grads = jax.value_and_grad(loss_of)(params, xb, yb)
    changes, state = optimizer.update(grads, state, params)
    return optax.apply_updates(params, changes), state, loss


def windows(data, starts):
    x = np.stack([data[s:s + LENGTH] for s in starts])
    y = np.stack([data[s + 1:s + LENGTH + 1] for s in starts])
    return jnp.asarray(x), jnp.asarray(y)


span = len(ids) - LENGTH - 1


def step(i):
    global params, state
    xb, yb = windows(ids, [((i * batch + b) * 7919) % span for b in range(batch)])
    params, state, loss = update(params, state, xb, yb)
    return loss


times, loss = train(steps, step)
predict = jax.jit(lambda v: forward(params, v))
tx, ty = windows(held, [i * (LENGTH + 1) for i in range(32)])
accuracy = float(jnp.mean(predict(tx).argmax(-1) == ty))
inference(predict, tx)
report(times, batch * LENGTH, loss, accuracy)
