# AI suite: Dovy-AI against PyTorch

The AI suite of [27.9](../../spec/27-performance.md#279-benchmark-gates):
three reference models written three times, with Dovy's `ml` package
(`dovy/`), with PyTorch (`torch/`, the originals) and with JAX and optax
(`jax/`, each step one jitted function), trained on the same data with the
same optimizer, batch size and number of steps. After training, each
program times inference: a forward pass on one example (median of 200)
and on the whole held-out batch (median of 20).

| Model | Shape | Data | Steps |
|---|---|---|---|
| `mlp` | 784-256-128-10, ReLU, Adam 1e-3 | 8,192 samples of 784 features in 10 Gaussian clusters | 192 batches of 128 |
| `cnn` | conv 3x3 (8), pool, conv 3x3 (16), pool, linear; Adam 1e-3 | 4,096 28x28 images of 10 classes (smoothed templates shifted by up to 3 pixels, with noise) | 128 batches of 64 |
| `lm` | decoder-only transformer on characters: embeddings of 64, 2 pre-norm blocks with 4 causal heads and a GELU feed-forward of 256; AdamW 3e-3, clipping at 1 | 32,000 characters of text from a small grammar | 200 batches of 16 windows of 64 tokens |

`data.py` writes the data as `.npy` files from a fixed seed, so both sides
read the same bytes. The Dovy programs start from PyTorch's default
initialization (weights and biases uniform in ±1/sqrt(fan in), attention's
input projections Glorot-uniform, embeddings normal), drawn from Dovy's
own generator. Loaded with PyTorch's own initial weights, the transformer
gives PyTorch's losses to six digits; the accuracies left differ by the
draw, and both sides vary by a few points across seeds. Each program prints the time of its first step, the
median step after it, its last loss and its accuracy on held-out data;
`run.py` runs each program several times, takes the medians, records the
peak memory of each process, and writes the JSON and Markdown in
`bench/results/` and the charts in `assets/bench/ai-*.svg`.

```sh
python3 -m venv /opt/torchenv && /opt/torchenv/bin/pip install torch numpy jax optax
cargo build --release -p dovy_cli
python3 bench/ai/run.py --python /opt/torchenv/bin/python --runs 3 \
    --out bench/results/$(date +%F)-ai-cpu-linux-x64
```

Dovy builds with `--cpu native` (PyTorch chooses AVX-512 at run time;
`--cpu` is the build-time choice, 23.4). PyTorch runs twice: on one thread
and on every core. JAX runs on every core; its first step includes
compiling the step, which is what a JAX program waits for. Its peak memory includes the libraries it loads, which
is what a training process costs. Runs happen in the cloud, never on a
developer's machine.

## Training memory

`memory/` trains larger models one step at a time beside their PyTorch
originals and records each process's peak memory: five 3x3 convolutions
over a batch of 8 images of 3x128x128, and two pre-norm transformer
blocks of width 512 over a batch of 8 sequences of 256 tokens. PyTorch's
line also shows what `import torch` alone takes.

```sh
python3 bench/ai/memory/run.py --python /opt/torchenv/bin/python
```

On 20 December, on the 4-core cloud machine:

| Model | Runtime | Step (ms) | Peak memory (MB) |
|---|---|---|---|
| Five convolutions, batch 8 of 3x128x128 | Dovy | 1402 | 889 |
| Five convolutions, batch 8 of 3x128x128 | PyTorch | 440 | 935 (624 for `import torch`) |
| Two transformer blocks, batch 8 of 256 tokens | Dovy | 749 | 392 |
| Two transformer blocks, batch 8 of 256 tokens | PyTorch | 225 | 1058 (624 for `import torch`) |

When `Conv2d` kept its unfolded input, the convolutions took 2414 ms a
step and peaked at 1774 MB. Without it and one image at a time they
peaked at 475 MB but took 2414 ms; with parts of the batch on every core
(within `unfoldLimit`, 256 MB of unfolded input by default) they take
1402 ms at 889 MB. A smaller `unfoldLimit` gives the 475 MB back at the
first figure's speed. Dovy loses on time: 3.2 times PyTorch's step on the
convolutions and 3.3 times on the transformer blocks.

## `learn` against scikit-learn

`learn/` compares the `learn` package with scikit-learn: `scikit.py`
writes the data (6,000 samples of 20 features for classification and
regression, 20,000 points in 6 blobs) and fits scikit-learn's linear,
ridge and logistic regression, decision trees, random forests and
k-means; `learn.dovy` fits `learn`'s with the same parameters on the same
data. Both run on one thread and on every core; `run.py` writes the fit
times and held-out scores to `bench/results/` and the chart
`assets/bench/learn-fit-time.svg`.

```sh
/opt/torchenv/bin/pip install scikit-learn
python3 bench/ai/learn/run.py --python /opt/torchenv/bin/python \
    --out bench/results/$(date +%F)-learn-cpu-linux-x64
```

## Training on a GPU

`gpu/` times the training steps of the three models, of a GRU of two
layers over 50 steps, and of two larger ones with `--large` (a perceptron of 4096 units, a transformer of 6 blocks
of 512), on the GPU of the machine it runs on: Dovy (`train.dovy`) beside
PyTorch (`train.py`, on CUDA or MPS), and both on the CPU. One command, on
a Mac with Apple silicon or a machine with an NVIDIA or AMD GPU:

```sh
sh bench/ai/gpu/run.sh
```

It builds what it needs and prints one table; `PYTHON` names a Python with
torch. The losses Dovy prints on the GPU and on the CPU must agree: both
start from the same parameters. On a Mac, `gpu/compare.py` runs each model in
a process of its own beside PyTorch, in `f32` and in mixed precision, with the
peak memory, and `gpu/mixed.dovy` times single products in both.

The CPU was the first target; Metal's numbers are in `bench/results/2026-12-28-gpu-mixed-macos-arm64.md`, and CUDA's follow when a machine with one has run it.
The results are published with the cases Dovy loses.

---

The programs are licensed MIT OR Apache-2.0, like the code.
