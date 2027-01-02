# Measured: the same programs in twelve languages

38 programs, each written in Dovy, C, Rust, Go, Zig, Mk, Blood, Java, C#, JavaScript, PHP and Python, **each language at its best**: vectors, tables, views and the right containers wherever a language has them and they help. 25 are kernels that take one thing at a time, 13 are whole programs. Every program must print what Dovy's prints, or it is not timed.

How they are written, the rules, and what each language uses: [METHOD.md](METHOD.md). Every figure, with versions, flags, memory, spread and build times: [the report of 1 January 2027](results/2027-01-01-languages-linux-x64.md).

```mermaid
xychart-beta horizontal
    title "Speed, Dovy = 100 (higher is faster; geometric mean of all programs)"
    x-axis ["Dovy", "C", "Rust", "Zig", "Mk", "Blood", "Go", "C#", "Java", "JavaScript", "PHP", "Python"]
    y-axis "Speed" 0 --> 110
    bar [100, 93, 87, 86, 82, 74, 66, 52, 36, 27, 13, 4]
```

<p align="center"><img alt="Time relative to Dovy per program" src="../assets/bench/speed-by-benchmark.svg" width="760"></p>

Time relative to Dovy: below 1, the language is faster than Dovy. Dovy is 0.5.8, measured at commit `2c691d099`, before its version number was written; the release gives the code of all the programs unchanged. "Dovy, plain" is the same programs written without any care for speed.

| Language | Version | Kernels | Whole programs | All | Memory |
|---|---|---|---|---|---|
| Dovy | 0.5.8 | 1.00 | 1.00 | 1.00 | 1.0 |
| C | clang 23.1.7 | 1.13 | 0.97 | 1.07 | 0.8 |
| Rust | rustc 1.101.0 | 1.17 | 1.10 | 1.14 | 0.8 |
| Zig | zig 0.17.1 | 1.20 | 1.09 | 1.16 | 1.0 |
| Dovy, plain | 0.5.8 | 1.23 | 1.09 | 1.18 | 1.1 |
| Mk | mk 0.16.0, LLVM 21.1.8 | 1.16 | 1.33 | 1.21 | 0.8 |
| Blood | blood 0.0.28 | 1.31 | 1.42 | 1.34 | 0.9 |
| Go | go 1.27.5 | 1.54 | 1.46 | 1.51 | 1.1 |
| C# | .NET 11.0.101 | 1.81 | 2.12 | 1.91 | 4.9 |
| Java | OpenJDK 27.0.1.1 | 2.89 | 2.52 | 2.76 | 8.6 |
| JavaScript | Node.js 26.15.1 | 3.95 | 3.28 | 3.71 | 9.5 |
| PHP | PHP 8.6.1 | 6.72 | 8.97 | 7.42 | 6.4 |
| Python | CPython 3.15.3 | 26.27 | 16.95 | 22.61 | 4.6 |

## What the figures say

- **Over all programs Dovy is now in front**: C takes 1.07 of its time, Rust 1.14 and Zig 1.16. Part of that lead is three programs that measure libraries more than compilers (`regex`, `sort`, `channels`). Without them C takes 0.99, Zig 1.07 and Rust 1.08: level with C, ahead of the two others.
- **On whole programs C is still ahead**: it takes 0.97 of Dovy's time, and 0.93 in a second run with C alone on the same machine. Rust takes 1.10 and Zig 1.09. The widest gaps to C are `parcels` (0.69), `richards` (0.74), `binary-trees` (0.74) and `inventory` (0.81).
- **On most numeric loops** Dovy, C, Rust, Zig, Mk and Blood lie within a few percent of each other. Dovy trails C in `stencil` (0.91), `fft` and `levenshtein` (0.96).
- **Dovy is ahead of Go, C#, Java, JavaScript, PHP and Python** over all programs. Go is faster on `binary-trees`, `quantized-dot` and `parcels`; Java and C# on none.
- **Care pays.** The plain programs take 1.18 times as long as the best ones, and about twice as long on `format`, `append`, `fft` and `spectral-norm`.
- **Against 0.5.7**, nine programs that looked slower were timed with both versions in the same rounds: none is more than 3% slower ([the figures, and the sizes of the builds](results/2027-01-02-speed-full-against-0.5.7-linux-x64.md)).
- **Release builds** take a fifth of Rust's time, and five times C's.
- One run of nine rounds on a shared cloud machine (31 for `mapreduce`): a difference of a few percent between two languages is inside what the runs spread.

<details><summary>Memory</summary>

```mermaid
xychart-beta horizontal
    title "Peak memory, Dovy = 1 (lower is better; geometric mean of all programs)"
    x-axis ["Mk", "C", "Rust", "Blood", "Zig", "Dovy", "Go", "Python", "C#", "PHP", "Java", "JavaScript"]
    y-axis "Memory relative to Dovy" 0 --> 11
    bar [0.8, 0.8, 0.8, 0.9, 1.0, 1.0, 1.1, 4.6, 4.9, 6.4, 8.6, 9.5]
```

</details>

<details><summary>Why other languages did better here than on 15 December</summary>

The comparison became stricter.

- Every language now has programs written for speed. In December they all had the plain form, written as Dovy's was, which held some back: C's `levenshtein` went from 0.61 s to 0.12.
- Everything compiled ahead of time is built for the same processor, x86-64-v3. Before, the others were built for an older one.
- Five whole programs were added that ask more of a language, and Dovy loses all five to C, Rust and Zig.

</details>

## A small web service over PostgreSQL

Requests per second, each server on one processor core ([the full report](results/2026-12-31-web-linux-x64.md), [rules and libraries](web/README.md)):

| Language | JSON | One query | 20 queries | 20 updates |
|---|---|---|---|---|
| Dovy | 186,298 | 80,617 | 26,570 | 8,075 |
| C | 280,316 | 102,913 | 23,297 | 9,672 |
| Rust | 272,884 | 95,892 | 14,813 | 6,690 |
| Go | 221,667 | 29,096 | 15,328 | 8,089 |
| Zig | 174,120 | 43,339 | 18,717 | 8,180 |
| Mk | 57,468 | 21,119 | 16,916 | 8,820 |
| Blood | 146,335 | 34,343 | 20,300 | 8,350 |
| Java | 195,329 | 62,020 | 13,025 | 5,760 |
| C# | 145,744 | 39,260 | 22,210 | 10,050 |
| JavaScript | 62,762 | 35,754 | 9,057 | 8,278 |
| PHP | 241,535 | 30,847 | 3,215 | 2,604 |
| Python | 70,274 | 16,199 | 10,123 | 7,005 |

- **With a database Dovy is near the front:** first of the twelve on 20 queries, third on one query after C and Rust. Its requests share four connections, and their statements travel together.
- **On plain JSON it is sixth**, with two thirds of Rust's rate. C didn't use its whole core there: the load was the limit.
- **On 20 updates it is eighth.** PostgreSQL is the limit there: most servers wait for it.
- **Its memory is that of a compiled language:** 14 to 23 MiB.

How each program got where it is, run by run: [results/HISTORY.md](results/HISTORY.md).

## Jobs, a cache and a counter against PostgreSQL and Redis

[`jobs/run.sh`](jobs/run.sh) runs a job queue, a cache with a time to live and a hot counter on Dovy-DB, Dovy-Cache, PostgreSQL 17.11 and Redis 8.12.2 ([results](results/2026-12-24-jobs-vs-postgres-redis-linux-arm64.md)). Its first lines say what it needs and how to choose suites.

- **A hot counter: Dovy-DB wins** against PostgreSQL when it is raised with `counter_add`, with 3.8 times the exact increments. A plain `update` of one row by many clients is slower than PostgreSQL's.
- **A queue's size after a million jobs: Dovy-DB wins**, 15 MiB against 357.
- **A queue's speed: Dovy loses.** Dovy-DB ends a third of the jobs PostgreSQL does, and Dovy-Cache fewer still.
- **A cache over SQL: Dovy loses.** PostgreSQL did 18 times the operations; Dovy-DB's have [doubled since](results/2026-12-24-log-sync-before-after-linux-arm64.md).

## Dovy-AI against PyTorch and scikit-learn

The [AI suite](ai/README.md) trains a multilayer perceptron, a convolutional image classifier and a small transformer language model written with Dovy's `ml` package beside their PyTorch 2.16.0 originals and JAX 0.12.1 ports (with optax), on the same data, on the same 4-core cloud machine (23 December 2026; full report in [`results/`](results/2026-12-23-ai-cpu-linux-x64.md)). The Dovy programs start from PyTorch's default initialization with their own random numbers: the perceptron and the image classifier reach PyTorch's accuracy. The transformer ends its short run at 0.82 held-out accuracy against PyTorch's 0.87; loaded with PyTorch's initial weights it gives PyTorch's losses to six digits and its accuracy. After training, each program also runs inference: one example at a time, and the whole held-out batch at once.

- **Training speed: Dovy wins.** On every core, PyTorch takes 2.0 times Dovy's step time on each of the three models (1.9 against 0.95 ms, 5.0 against 2.5, 11.8 against 5.9), and JAX 2.7 to 3.8 times.
- **Inference: Dovy wins, but for one case.** On one example, on every core, PyTorch takes 1.7 to 3.8 times Dovy's time and JAX 2.6 to 19 times. On a whole batch PyTorch takes 1.2 times Dovy's on the perceptron and the language model and 4.1 on the image classifier; JAX is 1.1 times faster than Dovy on the perceptron's batch.
- **Memory: Dovy wins on these models.** Its peak is 52 to 157 MB, against 784 to 798 MB for PyTorch, of which about 780 is there before any model, and 320 to 473 MB for JAX. Each Dovy model is one executable of 8 MB, with no Python runtime to load. What a model itself holds is another matter: see the batches below.
- **Time to the first step: Dovy wins.** 1.7 to 10 ms, against 7 to 30 ms for PyTorch and 0.4 to 1.3 s for JAX, which compiles each step before running it.
- **A whole short run, start-up included:** 0.5 to 1.3 s under Dovy, 3.6 to 7.2 s under PyTorch and 4.7 to 11.5 s under JAX.

[A second table](results/2026-12-23-end-to-end-ai-linux-x64.md) adds larger models (an image model of convolutions, an encoder and decoder, a GRU, a 12.7-million-parameter transformer), both sides on 4 threads and on one: Dovy is ahead in 27 of its 28 rows, and the larger transformer is even with PyTorch.

<p align="center"><img alt="Training step time relative to Dovy's" src="../assets/bench/ai-step-time.svg" width="760"></p>
<p align="center"><img alt="Peak memory of training relative to Dovy's" src="../assets/bench/ai-memory.svg" width="760"></p>
<p align="center"><img alt="Time of the first training step relative to Dovy's" src="../assets/bench/ai-first-step.svg" width="760"></p>
<p align="center"><img alt="Inference on one example relative to Dovy" src="../assets/bench/ai-infer-one.svg" width="760"></p>
<p align="center"><img alt="Inference on a whole batch relative to Dovy" src="../assets/bench/ai-infer-batch.svg" width="760"></p>

The largest batch that fits ([`ai/batches.py`](ai/batches.py), [report](results/2026-12-16-ai-batches-linux-x64.md)): each model trained at batches doubling from its usual size, PyTorch on every core. Dovy starts from about 55 MB where PyTorch starts from about 780 MB, so under a 512 MB budget Dovy trains batches of all 8192 samples, 1024 images or 256 language-model windows, and PyTorch none. **Dovy keeps more memory per item, so the curves cross:** past 2048 images the image classifier needs more under Dovy (1.47 GB against 1.08 GB at 4096), and under 1 GB the two fit the same image batch (2048). Freeing activations as soon as the backward pass is past them is the next memory work.

<p align="center"><img alt="Peak memory by batch size, Dovy and PyTorch" src="../assets/bench/ai-batch-memory.svg" width="760"></p>

The native [`learn`](../ai/docs/classical-machine-learning.md) package against scikit-learn 1.10.0, fitting the same models on the same data with the same parameters ([`ai/learn`](ai/README.md), [report](results/2026-12-16-learn-cpu-linux-x64.md)): the held-out scores agree. `learn`'s decision trees fit in less than half of scikit-learn's time (scikit-learn takes 1.9x to 2.4x of Dovy's), since each node splits rows kept in order of every feature instead of sorting them again; linear and logistic regression are within 0.8x to 1.6x; random forests of regression trees are level (1.0x to 1.1x), and scikit-learn stays ahead on random forests of classifiers (0.64x to 0.76x) and on k-means (0.6x).

<p align="center"><img alt="scikit-learn's fit time relative to Dovy's learn" src="../assets/bench/learn-fit-time.svg" width="760"></p>

Full-text search in Dovy-DB against PostgreSQL and Elasticsearch, on 57,638 posts and 648 judged questions, is in [`search/`](search/README.md): Dovy-DB's BM25 index ranks as well as Elasticsearch, in similar times and a tenth of its memory, and loads 5 times slower; `ts_rank` over many matches takes a third of PostgreSQL's time, and loading its `gin` index 5 times PostgreSQL's.
