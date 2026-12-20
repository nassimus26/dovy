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

The CPU is the first target; CUDA and Metal follow with the `gpu` package.
The results are published with the cases Dovy loses.

---

The programs are licensed MIT OR Apache-2.0, like the code.
