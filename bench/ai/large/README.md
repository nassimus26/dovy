# A larger transformer, trained with compiled gradients

`large.dovy` trains a decoder-only transformer language model whose whole
forward pass is one `@Differentiable` loss written from tensor operations,
differentiated by the compiler (chapter 27.8) and stepped by `ml.Adam`.
`large.py` is the same model in PyTorch, from the same primitive
operations, with the same optimizer settings.

| | |
|---|---|
| model | token + positional embeddings of 512, 4 pre-norm blocks, final LayerNorm, linear head |
| attention | 8 heads of 64, causal mask added to the scores, softmax |
| feed-forward | 512 -> 2048 -> 512, exact GELU |
| parameters | about 12.7 million |
| data | the characters of the AI suite (`lm-train.npy`, 32 symbols) |
| step | 8 windows of 256 tokens, cross-entropy, Adam (rate 3e-4) |

Run from the repository's root, with the data of the AI suite
(`python3 bench/ai/data.py` writes it to `target/ai-data`):

```sh
AI_DATA=target/ai-data bench/ai/large/run.sh
```

It builds the Dovy program in release mode and prints, for Dovy (all
cores and `DOVY_THREADS=1`) and PyTorch (1 and 4 threads), the median step
time, the loss, the CPU time, the cores busy on average and the peak
resident memory (`measure.py`, from `os.wait4`).

Environment: `AI_STEPS` (6), `AI_BATCH` (8), `LARGE_NORM=manual|builtin`
(LayerNorm written from tensor operations, or the library's: `ml.layerNorm`
in Dovy, `F.layer_norm` in PyTorch), and, for quick checks, `LARGE_SIZE`
(512), `LARGE_LAYERS` (4), `LARGE_LENGTH` (256).

## What the program works around

The compiled derivatives do not take these yet, so the program is written
around them:

- a `List<Int>` parameter (token indices): the embedding is a product of
  one-hot rows with the table instead of `table.rows(ids)`;
- a `Bool` parameter: the LayerNorm switch is an `Int`;
- reading a tensor's `shape`, a top-level `const`, converting an `Int` to a
  float, and any `let` of an `Int` inside the function (the generated
  pullback fails to type-check, reported at the end of the file): widths,
  head counts and the attention scale are parameters;
- `scaledSoftmax(scale, causal = true)` is not differentiated: the mask is
  added to the scores, then `softmax`;
- the feed-forward uses the tensor method `geluExact()`, whose adjoint is
  one fused pass; `ml.geluExact` is written from `erf`, element by element.

Attention and the feed-forward are `@Differentiable` functions of their
own: with the whole block written inside the loop of the loss, the
pullback became one function of 2.5 million lines of LLVM IR whose code
generation had not finished after 30 minutes; split this way the release
build took 18 minutes on a busy 4-core machine.

`ml.layerNorm` is itself written from tensor operations, so the two
LayerNorm settings compile to the same code in Dovy.

## A first measurement

Release build, `--cpu native`, a 4-core x86-64 machine with AVX-512
shared with other work (ranges over 2 to 3 runs; the median step of 6,
peak resident memory of the whole process; PyTorch 2.16 with MKL, whose
interpreter and libraries alone hold about 620 MB):

| | step | CPU per step | cores busy | peak RSS | page faults per step |
|---|---|---|---|---|---|
| Dovy, 4 carriers | 1.14-1.17 s | 2.4 s | 2.1 | 988 MB | 111 000 |
| Dovy, `DOVY_THREADS=1` | 2.1-2.5 s | 2.3 s | 1.0 | 981 MB | 112 000 |
| PyTorch, 1 thread | 1.55-1.61 s | 1.5 s | 1.0 | 1.50-1.55 GB | under 3 000 |
| PyTorch, 4 threads | 0.58-0.63 s | 2.2-2.6 s | 3.7-3.9 | 1.51-1.52 GB | under 14 000 |

Both start at a loss of 3.52-3.56 (`ln 32` is 3.47) and reach 3.07 after
6 steps. PyTorch's 4-thread time grows by tens of times when other
programs keep the cores busy.
