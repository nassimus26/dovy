# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes the datasets of the AI suite (27.9) as .npy files, the same for
Dovy and PyTorch: seeded, so every run trains on the same bytes.

  mlp: 784 features in 10 Gaussian clusters (the size of MNIST)
  cnn: 1x28x28 images, 10 classes, each a smoothed template moved by up to
       3 pixels with noise added
  lm:  token ids of text from a small grammar, 32 symbols
"""
import os
import sys

import numpy as np


def mlp(rng, train, test):
    centres = rng.normal(0, 1, (10, 784)).astype(np.float32)
    def draw(n):
        y = rng.integers(0, 10, n)
        x = centres[y] * 0.35 + rng.normal(0, 1, (n, 784)).astype(np.float32)
        return x.astype(np.float32), y.astype(np.float32)
    return draw(train), draw(test)


def cnn(rng, train, test):
    raw = rng.normal(0, 1, (10, 34, 34)).astype(np.float32)
    # A 5x5 box blur, so the templates have shapes rather than pixels.
    k = np.ones(5, np.float32) / 5
    smooth = np.apply_along_axis(lambda r: np.convolve(r, k, "same"), 1, raw)
    smooth = np.apply_along_axis(lambda r: np.convolve(r, k, "same"), 2, smooth)
    smooth /= smooth.std()
    def draw(n):
        y = rng.integers(0, 10, n)
        dx = rng.integers(0, 7, n)
        dy = rng.integers(0, 7, n)
        x = np.empty((n, 1, 28, 28), np.float32)
        for i in range(n):
            x[i, 0] = smooth[y[i], dy[i]:dy[i] + 28, dx[i]:dx[i] + 28]
        x += rng.normal(0, 1.0, x.shape).astype(np.float32)
        return x, y.astype(np.float32)
    return draw(train), draw(test)


def lm(rng, tokens):
    # Sentences from a grammar: subject verb object, numbers that count up,
    # so the next token depends on more than the current one.
    words = ["the cat", "a dog", "my bird", "his fish"]
    verbs = ["sees", "likes", "chases", "finds"]
    things = ["a ball", "the moon", "some milk", "two hats"]
    out = []
    n = 0
    while len(out) < tokens:
        s = f"{words[rng.integers(0, 4)]} {verbs[rng.integers(0, 4)]} {things[rng.integers(0, 4)]} {n % 10}{(n + 1) % 10}. "
        n += 1
        out.extend(s)
    alphabet = sorted(set("".join(words + verbs + things) + "0123456789. "))
    assert len(alphabet) <= 32, len(alphabet)
    ids = np.array([alphabet.index(c) for c in out[:tokens]], np.float32)
    return ids


def main(out):
    os.makedirs(out, exist_ok=True)
    rng = np.random.default_rng(2026)
    (xt, yt), (xv, yv) = mlp(rng, 8192, 2048)
    np.save(f"{out}/mlp-x.npy", xt); np.save(f"{out}/mlp-y.npy", yt)
    np.save(f"{out}/mlp-tx.npy", xv); np.save(f"{out}/mlp-ty.npy", yv)
    (xt, yt), (xv, yv) = cnn(rng, 4096, 1024)
    np.save(f"{out}/cnn-x.npy", xt); np.save(f"{out}/cnn-y.npy", yt)
    np.save(f"{out}/cnn-tx.npy", xv); np.save(f"{out}/cnn-ty.npy", yv)
    ids = lm(rng, 40000)
    np.save(f"{out}/lm-train.npy", ids[:32000]); np.save(f"{out}/lm-test.npy", ids[32000:])


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "target/ai-data")
