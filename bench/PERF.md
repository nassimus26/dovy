# Performance log

The performance lane's running log: what was measured, what was changed,
and the numbers before and after. Newest entries are at the end. All runs
are on the 4-core cloud machine (Intel Xeon Sapphire Rapids at 2.3 GHz
nominal, AVX-512, 48 KiB L1d and 2 MiB L2 per core), never on a
developer's machine. The machine is shared and its speed swings during a
day, so each entry compares builds measured minutes apart.

**Goal.** Dovy-AI faster than PyTorch on every model of the AI suite:
training step and inference, on one thread and on every core. Then no
area (compiler, runtime, collections, JSON, HTTP, Dovy-UI, Dovy-Stream)
left with an obvious hot spot.

How to rerun:

```sh
python3 -m venv /opt/torchenv && /opt/torchenv/bin/pip install torch numpy jax optax
cargo build --release -p dovy_cli
python3 bench/ai/run.py --python /opt/torchenv/bin/python --runs 3 --out /tmp/ai   # the three models
python3 bench/ai/memory/run.py --python /opt/torchenv/bin/python                  # the two larger models
bench/ai/matmul/run.sh                                                             # matrix products by shape
```

## 2026-12-21: baseline (main at 8b65d76)

PyTorch 2.16 (its bundled MKL), JAX 0.12. Step times in ms, median of 3 runs.

| Model | Dovy | PyTorch, 1 thread | PyTorch, 4 threads | Dovy / PyTorch 4 threads |
|---|---|---|---|---|
| Perceptron, step | 2.44 | 2.33 | 1.68 | 1.45x |
| Perceptron, inference of 2048 | 9.30 | 7.38 | 3.65 | 2.5x |
| Perceptron, inference of one | 0.080 | 0.032 | 0.024 | 3.3x |
| Convolutional classifier, step | 8.39 | 8.63 | 3.37 | 2.5x |
| Convolutional classifier, inference of 1024 | 97.5 | 95.2 | 33.7 | 2.9x |
| Transformer, step | 26.2 | 15.1 | 9.93 | 2.6x |
| Transformer, inference of 32 | 17.5 | 7.93 | 3.08 | 5.7x |
| Transformer, inference of one | 1.34 | 0.48 | 0.48 | 2.8x |
| Five convolutions, batch 8 of 3x128x128, step | 1467 | | 330 | 4.4x |
| Two transformer blocks of width 512, batch 8 of 256, step | 532 | | 216 | 2.5x |

Peak memory stays far below PyTorch's (43 to 234 MB against 782 to 797 MB
on the three models). The time is the problem.

**Where the time goes** (`perf record` on the two larger models): matrix
products. Transformer blocks: `microRows` 32%, `micro` 14%, `gemmRows`
6%, the fiber scheduler's `park_locked` 12%, copies of parts of the
result 4%, `packB` 3%. Convolutions: `dot4x3` 26%, `micro` 14%,
`gemmRows` 12%, copies 5%, reference counting 4.5%, page faults 4%.

Matrix products alone, in billions of multiply-adds per second
(`bench/ai/matmul`, best of many runs):

| Shape (m x k x n) | Product | Dovy, 1 thread | PyTorch, 1 thread | Dovy, 4 threads | PyTorch, 4 threads |
|---|---|---|---|---|---|
| 2048x512x2048 | a@b | 35.8 | 68.2 | 115.9 | 236.3 |
| 2048x512x2048 | a@b.t | 36.7 | 69.4 | 113.1 | 246.9 |
| 1024x64x256 | a@b | 43.8 | 89.6 | 67.9 | 285.9 |
| 1024x64x256 | a@b.t | 40.4 | 88.7 | 62.1 | 271.5 |
| 1024x256x64 | a@b | 65.7 | 90.0 | 103.1 | 247.2 |
| 1024x256x64 | a@b.t | 64.2 | 86.3 | 100.9 | 244.5 |
| 128x784x256 | a@b | 53.6 | 94.7 | 85.0 | 204.8 |
| 128x784x256 | a@b.t | 41.1 | 86.5 | 60.1 | 216.8 |
| 128x256x128 | a@b | 59.1 | 91.6 | 64.6 | 200.1 |
| 128x256x128 | a@b.t | 41.7 | 80.0 | 49.2 | 188.9 |
| 2048x512x512 | a@b | 64.3 | 68.8 | 162.4 | 189.9 |
| 2048x512x512 | a@b.t | 63.1 | 84.3 | 121.0 | 232.3 |
| 256x256x256 | a@b | 73.2 | 90.6 | 104.2 | 264.1 |
| 256x256x256 | a@b.t | 58.6 | 89.6 | 86.3 | 246.9 |
| 64x64x64 | a@b | 33.3 | 58.6 | 20.8 | 61.0 |
| 64x64x64 | a@b.t | 23.0 | 43.8 | 16.2 | 48.2 |
| 4096x72x16 | a@b | 39.7 | 73.3 | 54.5 | 211.6 |
| 4096x72x16 | a@b.t | 39.6 | 72.1 | 52.7 | 194.9 |
| 512x512x512 | a@b | 63.1 | 86.6 | 107.2 | 255.3 |
| 512x512x512 | a@b.t | 57.3 | 85.7 | 89.9 | 241.3 |
| 1000x1000x1000 | a@b | 44.1 | 86.0 | 121.1 | 221.4 |
| 1000x1000x1000 | a@b.t | 51.9 | 84.2 | 116.1 | 216.1 |

PyTorch's products run at the processor's limit on one thread (about 88:
two fused multiply-adds of 16 lanes per cycle) and scale 2.5 to 3.5 times
on four. Dovy's reach 35 to 73 on one thread and scale 1.2 to 3 times.
What costs, in order: (1) feeding the kernel (tiles of the result loaded
and stored around every call, no prefetch, small `k` paying that per 64
steps, a transposed `b` packed by gathers); (2) sharing a product out
(each task copies its rows of the result out and back, tasks start
late, carriers park); (3) everything that is not a product, on one
thread.

Plan: pointer forms of the `Simd` loads and stores and a prefetch, so
kernels and tasks work on the result in place; a product rebuilt on them
(packing both operands into aligned buffers, a wider kernel where the
processor has 32 registers, the result written in place by every task);
then the convolution, then the smaller operations.

## 2026-12-21: LayerNorm and crossEntropy without temporaries

`LayerNorm` made eight tensors in its forward pass and ten in its backward
pass (mean, centered values, squares, variance, ...); `crossEntropy` built
a one-hot tensor one element at a time. Now two kernels on 16 lanes, one
pass per row each (`layerNormRows`, `layerNormBackRows` in `std/ml`), and
the gradient of the loss written once.

Transformer of the AI suite, one thread, old and new binaries run in turn:

| | Before | After |
|---|---|---|
| Training step (ms) | 24.4 | 20.4 |
| Inference of 32 (ms) | 16.9 | 15.1 |

After it, `perf` on one thread: matrix products 60%, zero-filling results
8.5%, exact GELU forward and backward 12%, attention's `merge` copy 4.6%,
softmax 6%, LayerNorm 3.4% (was about 12%).

## 2026-12-21: a parallel loop in the runtime

Sharing work out as tasks costs about 10 to 18 µs per round of four
(fibers made, the scheduler's lock, wake-ups), so only products of
millions of multiply-adds were shared and smaller ones ran on one core.
`dovy_rt_parallel(body, arg, count)` (spec 11.1) posts a loop that idle
carriers take indices from while they spin: no fiber, no lock.

Four parts of equal work, on the 4-core machine while another benchmark
was running (so the figures are upper bounds):

| Work per part | One thread | Four tasks | Parallel loop |
|---|---|---|---|
| 1.3 µs | 5.2 µs | 11.8 µs | 5.4 µs |
| 13 µs | 53 µs | 31 µs | 18 µs |
| 130 µs | 530 µs | 174 µs | 165 µs |
| 1.3 ms | 5.3 ms | 2.3 ms | 1.44 ms |

Nothing uses it yet: `body` works on raw addresses, so the tensor kernels
move to it with the pointer forms of `Simd` loads and stores (in
progress).

## 2026-12-21: copies of transposed tensors with short runs

`Tensor.gathered` (what `contiguous()` and `reshaped` run on a view that
is not row-major) moved its odometer and called a memory copy once per
run of the last axis. Attention's `merge`, `[batch, heads, positions,
size / heads]` back to `[batch, positions, size]`, is runs of 16 numbers:
20 ns each. The axis before the last is now a plain loop and runs of up
to 64 elements are moved in vectors.

`x.transposed(1, 2).contiguous()` on `[16, 4, 64, 16]` (the transformer's
shape): 95 µs before, 23 µs after. It was 4.6% of the transformer's step.

## 2026-12-21: element-wise kernels on 16 lanes

`exp`, `tanh`, GELU (both forms, forward and backward), softmax, and the
plain loops (`x + y`, sums, Adam's update) ran on 8 lanes whatever the
processor. They are now generic in the lane count and take 16 where the
build has AVX-512. Every element has the same bits as before; only sums
along a row add in another order on AVX-512 builds.

`[4096, 256]` f32, one thread, ms: `geluExact` 1.57 to 1.30, its backward
2.63 to 2.34, `exp` 0.89 to 0.75, `tanh` 1.56 to 1.21, `softmax` 1.88 to
1.64, `x + g` (in cache) 1.86 to 1.20 µs per 8192. With AVX2 the same
functions gained 6 to 22% from being inlined into their loops.

Not the 2x hoped for: on this Xeon a 512-bit loop of this kind is barely
faster than a 256-bit one; the gain is the halved per-vector overhead.
Found on the way, and next on the compiler's list: on 16 lanes
`Simd.min`, `max`, `abs` and `Mask.select` are lowered lane by lane and
stay calls (4 to 6 times slower until worked around with whole-vector
arithmetic in `std/tensor`). They should be lowered as whole vectors.

## 2026-12-21: paused at the owner's request

On main: LayerNorm and crossEntropy in one pass, the runtime's parallel
loop, short-run copies of transposed tensors, element-wise kernels on 16
lanes. Not on main, each on a branch, none of it through its full tests:

| Branch | What it holds | State |
|---|---|---|
| `claude/peaceful-lovelace-nbwtw0` | `Simd.loadPtr`, `storePtr` and `Ptr.prefetch` in both compilers; matrix products rebuilt on pointers (written in place by every task, wider tiles, packed rows of `a`, a transposed `b` packed four columns at a time, aligned blocks) | Five commits and one WIP commit; the selfhost tests of the intrinsics and the before/after table by shape were not run. The last experiment in the WIP commit measured worse and should be dropped first. |
| `claude/peaceful-lovelace-nbwtw0-layernorm` | LayerNorm's row groups on the parallel loop through pointers (about twice as fast on four cores as on one, same results whatever the carrier count) | Passes the `ml_` conformance programs in dev builds; waits for the intrinsics above to reach main. |
| `claude/peaceful-lovelace-nbwtw0-json` | `json.decode` reading the type straight from the text, `json.encode` into one byte buffer (the benchmark was 3.6 times the C reference) | One commit; its tests and timings were in progress. |
| `claude/peaceful-lovelace-nbwtw0-cmap` | `ConcurrentMap` on many small flat bins instead of 16 hash tries (`get` was 463 ns against 42 ns for `Map`, `set` 1790 ns) | WIP commit, untested. |

The convolution path is with its own session. Next when resumed: finish
and measure the matrix products (60% of the transformer's step), merge
the intrinsics, move the remaining element-wise kernels and the optimizer
onto the parallel loop, lower `Simd.min`/`max`/`abs`/`select` as whole
vectors in both compilers, then rerun the whole AI suite against PyTorch.

## 2026-12-21: direct convolution, relu on lanes, max pooling without branches

`Conv2d` (and `conv2d`) of stride 1 no longer unfolds its input: each image
is copied once into a buffer padded with zeros, and a kernel sums four
filters at four runs of 16 output columns in 16 registers over every
channel and tap, a few channels at a time so the input stays in the
first-level cache (`convTile`). The input gradient is the same kernel on
the output gradient with the filters turned half a turn and their channel
axes swapped; the weight gradient sums the nine taps of two filters in 18
registers (`gradTile3`), the batch in chunks or the filters in pairs as
the shapes decide, so results do not depend on the worker count. Other
strides still unfold. `relu` and its adjoint run on 16 lanes (a `Mask`
`select` is lowered lane by lane with branches, so the adjoint masks bits
instead), `ReLU` keeps its output rather than its input, and `MaxPool2d`
takes the largest of four with no branch and finds it again in the
backward pass instead of keeping an index per output.

Old (main at 8b65d76) and new binaries run in turn, ms:

| | Before | After | PyTorch, 4 threads (same hour) |
|---|---|---|---|
| Convolutional classifier, step | 11.2 | 3.9 | 4.5 to 4.9 |
| Convolutional classifier, inference of 1024 | 108 | 31 | 34.4 |
| Five convolutions, batch 8 of 3x128x128, step | 1470 | 577 | 367 |

One 3x3 convolution of 64 channels to 64 on 8 images of 128x128, 4
threads: forward 128, weight gradient 101, input gradient 117 billion
multiply-adds per second (32 to 42 on one thread). What remains on the
five convolutions: the kernels (about 65% of the time), the copies of
each task's part of the result into the whole (`writeRunF32`, until
`Simd` stores through pointers land), the padded copies, relu and pooling.

## 2026-12-21: convolution kernels, second pass

Measured on the kernels alone, with their data in the first-level cache:
the weight-gradient tile ran at 63 billion multiply-adds a second on long
runs (the processor's limit is about 67 at this clock) but paid about 700
cycles a call for 27 lane sums done out of line; its sums now stay in
lanes until the end of the task. The forward tile of 4 filters by 4 runs
peaked at 51; one of 8 filters by 3 runs (24 sums in registers, 3 loads
and 8 broadcasts for 24 fused multiply-adds) reaches 68 to 75 there, and
55 instead of 47 on a whole 64-to-64 convolution on one thread. Rows are
padded in one call (`copyRows`, zeros written with an integer mask), each
task copies the filters once (tasks sharing one list counted its
references with atomic operations at every tile: 3.5% of the time, all
in a compare-and-swap loop), and a backward pass runs the input's
gradient on tasks of its own while the filters' are summed.

Same minutes, alternating, ms:

| | Dovy | PyTorch, 4 threads |
|---|---|---|
| Convolutional classifier, step | 2.6 to 3.2 | 4.9 to 5.0 |
| Convolutional classifier, inference of 1024 | 22 to 24 | 34 to 36 |
| Five convolutions, step | 365 to 387 | 317 to 343 |
| One 3x3 convolution 64 to 64, 8 of 128x128, forward | 30 to 31 | 34 to 35 |
| Same, backward (input and weights) | 70 to 74 | 71 |

The convolutions themselves now match PyTorch's; what the five-convolution
model still spends beyond them (per layer, best of four): relu 7 ms each
way on each 128x128 layer and pooling 3 and 7 ms (fresh 33 MB buffers,
page faults, one pass each), and the last `Linear`'s backward, 4.2 ms for
two products of 5 million multiply-adds (the skinny product).

## 2026-12-21: Conv2d + ReLU fused in Sequential; paused here

`Sequential` runs a `Conv2d` followed by a `ReLU` as one layer: the ReLU
is applied as the convolution stores its sums, and the ReLU's gradient is
read through its output while the convolution's backward pass copies the
gradient into its padded buffers (`Gate`). Same bits as the layers one by
one. Alternating runs, ms:

| | Before | After | PyTorch, 4 threads (same minutes) |
|---|---|---|---|
| Convolutional classifier, step | 2.9 | 2.6 | 4.9 to 5.0 |
| Convolutional classifier, inference of 1024 | 23 | 15 | 34 to 36 |
| Five convolutions, step | 355 to 375 | 326 to 352 | 322 to 373 |

Stopped here at the owner's request. Where the five-convolution step goes
now (`perf`): the two kernels 62%; `List.store` called out of line 4.3%
(not inlined by LLVM in the tiles and row copies); row copies 7.4%;
reference counting 5.3% (`dovy_rt_release`/`retain` in the convolution
tasks' closures, shared lists counted atomically); page faults on fresh
33 MB buffers about 5% of the kernel's share; each task's copy of its part
into the result (`writeRunF32`, until `Simd` stores through pointers);
pooling 3 and 1.9%; the last `Linear`'s backward (skinny product, 4 ms).
Next steps were: those closures' shared lists made task-local, the part
copies removed once pointer stores land, then pooling fused or shared.

## 2026-12-21: matrix products on pointers, 24-row tiles, packed operands

`matmul` and `matmulTransposed` in `std/tensor/tensor.dovy` now read and
write through pointers (`Simd.loadPtr`, `storePtr`, `Ptr.prefetch`, spec
10.8), work on tiles of 24 rows, pack the rows of `a` and the transposed
`b` four columns at a time into buffers that are kept between calls, and
let each task write its part of the result in place. Big blocks from the
allocator start 32 bytes past a multiple of 64 so a 16-lane load never
straddles a cache line.

`bench/ai/matmul/run.sh`, billions of multiply-adds per second (the
hardware limit of this machine is about 88 per core):

| shape (n x k x m) | op | Dovy 1T | PyTorch 1T | Dovy 4T | PyTorch 4T |
|---|---|---|---|---|---|
| 2048x512x2048 | a@b | 66.4 | 66.3 | 254.7 | 229.5 |
| 2048x512x2048 | a@b.t | 72.7 | 66.6 | 237.6 | 253.8 |
| 1024x64x256 | a@b | 79.1 | 89.3 | 173.3 | 335.0 |
| 1024x256x64 | a@b | 85.0 | 89.0 | 187.3 | 281.9 |
| 1024x256x64 | a@b.t | 83.5 | 55.9 | 172.4 | 311.2 |
| 128x784x256 | a@b | 83.1 | 56.6 | 228.4 | 268.6 |
| 128x784x256 | a@b.t | 66.7 | 84.6 | 77.1 | 262.5 |
| 128x256x128 | a@b | 84.6 | 91.5 | 163.9 | 227.8 |
| 128x256x128 | a@b.t | 71.7 | 79.9 | 67.1 | 203.4 |
| 2048x512x512 | a@b | 72.9 | 63.9 | 207.0 | 117.7 |
| 256x256x256 | a@b | 84.6 | 90.2 | 169.3 | 301.5 |
| 64x64x64 | a@b | 63.5 | 58.4 | 37.2 | 57.6 |
| 512x512x512 | a@b | 76.8 | 78.0 | 172.5 | 215.0 |
| 1000x1000x1000 | a@b | 71.1 | 77.1 | 193.1 | 209.6 |

On one thread the product is level with MKL (within 10% either way by
shape). On four threads the large shapes are level or ahead; the middle
and small shapes, and `a@b.t` when `a` has few rows, still trail because
the parts run as tasks (10 to 18 µs to fork and join). Next: share the
product through `dovy_rt_parallel`.

Tests: dev conformance for tensor, ml_, autodiff, simd, learn,
parallel_loop, list, map, string; `selfhost_lower`.

## 2026-12-21: peak memory of the AI suite, five runs each

Asked for by the owner so that the public figures quote an average. Main at
`799c35be`, `bench/ai` with its default settings (the same programs and
settings as both runs of 17 December and as the baseline above: batch 128,
32 and 32; nothing differs), PyTorch 2.16.0+cu132, 4-core cloud machine.
Peak resident memory of the whole process (`ru_maxrss`), MB, every run:

| Model | Runtime | Runs | Mean | Median | Min | Max |
|---|---|---|---|---|---|---|
| Perceptron | Dovy | 60.3, 60.6, 60.6, 60.7, 60.4 | 60.5 | 60.6 | 60.3 | 60.7 |
| Perceptron | PyTorch 1 thread | 779.5, 781.8, 781.6, 781.6, 781.7 | 781.2 | 781.6 | 779.5 | 781.8 |
| Perceptron | PyTorch 4 threads | 785.1, 785.0, 785.4, 785.1, 785.2 | 785.2 | 785.1 | 785.0 | 785.4 |
| Image classifier | Dovy | 157.3, 156.4, 156.8, 156.8, 156.6 | 156.8 | 156.8 | 156.4 | 157.3 |
| Image classifier | PyTorch 1 thread | 785.8, 786.1, 786.1, 786.2, 788.5 | 786.5 | 786.1 | 785.8 | 788.5 |
| Image classifier | PyTorch 4 threads | 786.5, 791.6, 789.1, 788.3, 788.2 | 788.7 | 788.3 | 786.5 | 791.6 |
| Transformer | Dovy | 43.1, 43.6, 44.5, 43.4, 43.8 | 43.7 | 43.6 | 43.1 | 44.5 |
| Transformer | PyTorch 1 thread | 785.3, 796.5, 797.1, 787.5, 787.3 | 790.7 | 787.5 | 785.3 | 797.1 |
| Transformer | PyTorch 4 threads | 799.0, 799.7, 797.1, 797.5, 795.6 | 797.8 | 797.5 | 795.6 | 799.7 |

PyTorch on 4 threads over Dovy:

| Model | Ratio of means | Ratio of medians |
|---|---|---|
| Perceptron | 13.0x | 13.0x |
| Image classifier | 5.0x | 5.0x |
| Transformer | 18.3x | 18.3x |
| Average of the three ratios | 12.1x | 12.1x |
| Geometric mean | 10.6x | 10.6x |
| Total memory of the three models | 9.1x | |

So: 13.0x less on the perceptron, 5.0x on the image classifier, 18.3x on
the transformer; 12.1x on average (9.1x by the total over the three
models). The image classifier went from 381 MB to 157 MB with the direct
convolution (no unfolded input).

Why 17 December said 1124, 1136 and 1143 MB for PyTorch, and "up to 28x".
Two runs were committed that day with the same PyTorch programs (no
change under `bench/ai/torch` between them): the first, at 19:03
(`92c5cdc4`), measured 1121 to 1143 MB; the second, at 20:44 (`421468d5`,
the file now in `bench/results`), measured 781 to 795 MB, as every run
since has. Batch, steps, threads and allocator were the same. What a
PyTorch process peaks at here is mostly the library, not the model:
`import torch` alone peaks at 624 MB in this container (Python alone: 14
MB), of which about 230 MB are pages of the CUDA libraries that the
default wheel (`+cu132`) maps even on a machine without a GPU. That part
depends on the installation and the state of the machine, not on the
benchmark: the suite's environment is installed afresh in each container,
and the same run here measured 743 MB right after the page cache was
emptied and 785 MB once warm; `MALLOC_ARENA_MAX=1` changes nothing, glibc
huge pages add 19 MB. The 1130 MB of the first run could not be
reproduced with any setting tried, so it is taken as a property of that
container's installation; this is an inference, not a measurement. "28x"
was 1143 / 41 on the transformer of that first run: a best case of the
highest PyTorch figure. On the figures that reproduce, the best case is
18x and the average 12x.

Not measured: the CPU-only wheel of PyTorch (its index is outside this
environment's network), which would lower PyTorch's figure by roughly the
CUDA libraries' share.

## 2026-12-21: LayerNorm's rows on the parallel loop; where the transformer's step stands

`LayerNorm.forward` and its backward pass run their rows in groups of
16384 elements on `dovy_rt_parallel`, through pointers; the shares of the
gradients of the weight and bias are summed in group order, so the result
does not depend on the number of carriers. Transformer step, three
alternating runs each: 15.6 to 16.8 ms before, 14.8 to 16.7 ms after (the
layer is 2% of the step; the baseline was 26.2 ms, PyTorch 15.1 ms on one
thread and 9.9 ms on four).

Profile of the whole program after this change (`perf`, all threads): 49%
of the samples are carriers spinning with nothing to do, 17% the product
tiles, 4% page faults on fresh big blocks, 4% GELU, 3% softmax, 2%
filling new lists. The products are shared; most of the rest still runs
on one thread while three wait. The same work spread evenly would put
the step near 8 ms. Next: the product's parts and the element-wise
kernels on the parallel loop, and big blocks kept for reuse by the
allocator instead of returned to the system.

Tests: dev conformance `ml_`, `autodiff_tensor`, `parallel_loop`; release
`ml_norm`, `ml_transformer`, `ml_xor`.

## 2026-12-21: freed large blocks kept for reuse

A training step makes and frees arrays of the same sizes over and over,
and the C library returned their memory to the system each time: the
transformer took 1350 page faults per step (300,000 in a run of 200
steps), about half of its system time. The runtime's allocator now keeps
freed blocks of 64 KiB to 2 MiB, 8 MiB at most in all, in 64 slots that
any thread fills and takes from; the block kept longest makes way.

| Whole run | Page faults before | after | System time before | after | Peak memory before | after |
|---|---|---|---|---|---|---|
| Transformer | 299,000 | 16,600 | 1.0 to 1.4 s | 0.4 s | 43 MB | 43 MB |
| Image classifier | 50,900 | 50,700 | 0.2 s | 0.2 s | 156 MB | 156 MB |
| Perceptron | 32,600 | 33,300 | 0.1 s | 0.1 s | 60 MB | 63 MB |

Step times were taken while another build loaded the machine, so they
are only indicative: transformer median of five 23.8 ms against 26.5 ms
at that load, perceptron 1.74 against 2.13 ms; to be measured again on a
quiet machine with the next entry.

Tried and dropped: the same through glibc's own limits (`mallopt`, no
`mmap` under 32 MiB and no trim under 64 MiB) removed as many faults but
raised the perceptron's peak from 60 to 77 MB, because buffers freed by
other threads stay in those threads' arenas; a budget of 32 MiB for the
kept blocks raised the three peaks by 7 to 35 MB.

Tests: dev conformance `tensor`, `ml_`, `autodiff`, `list`, `bytes`,
`string`, `map`, `task`, `parallel`, `json`.

## 2026-12-21: JSON read straight into the type

`json.decode<T>` no longer builds a `JsonValue` tree and converts it: a
reader made by the same compile-time reflection reads the `T` from the
text (member names matched in place, numbers read from the bytes, strings
without escapes taken as one slice). Anything it does not handle (an
error, a rare form) sends the document to the tree reader, which gives
the same value or the same error as before. `json.encode` writes into
one byte buffer.

200,000 records (`Int`, `String`, `List<String>`, `f64`, `Bool`) encoded
and decoded: 0.42 to 0.58 s before, 0.15 to 0.16 s after (2.9 times
faster; the C reference measured 0.13 s in the earlier run).

New conformance program `json_typed`: 91 documents for one record type
and 147 more for lists, maps, strings and numbers, well formed, oddly
formed and malformed, each read both ways and compared, value or error;
none differ. The encoder's text is the same as main's on 99 lines of
cases (floats at both ends of the range, escapes, nested and pretty
forms). Two faults found by the comparison and fixed: a number too large
for an `f32` field, or one that does not fit an `Int`, stopped the
program in the tree reader instead of returning an error.

Tests: dev and release conformance of the 21 programs that use JSON.

## 2026-12-21: Dovy-UI frames, reference rasterizer against the Vulkan renderer (baseline)

The baseline for the GPU work of Dovy-UI (the owner's goals: speed of the
interface and stability on every device). `ui/bench` (package `uibench`)
draws three screens of 1920 by 1080 dp, at density 1 (1080p) and 2 (4K),
each changed a little before every frame: a list of 2000 people that
scrolls by 3 dp, a form whose name field gets a letter, a dashboard of six
elevated cards (shadows, a 560 by 320 picture each, a progress bar) whose
counter and bars change. Three ways of drawing:

- **cpu**: `Window.drawn`, the reference rasterizer drawing again only
  the box that changed, as the Linux shell does today;
- **gpu**: the Vulkan renderer drawing the whole frame into a target,
  what a frame presented through the swapchain costs (the present itself
  left out);
- **gpu+read**: the same, read back to the CPU, the shell's fallback.

Columns: median wall time of a frame; CPU time of the calling thread and
of the whole process per frame; submissions to the Vulkan queue and KiB
copied to and from the GPU per frame. 20 frames each after 2 to warm up,
on the 4-core cloud machine. **The GPU is lavapipe**, Mesa's Vulkan on the
CPU: its frame times are llvmpipe rasterizing on the other cores (the
process column), so only the thread CPU, submission and byte columns
carry over to a real GPU.

| Screen | Size | Way | Frame, ms (median) | Thread CPU, ms | Process CPU, ms | Submissions | KiB up | KiB down |
|---|---|---|---|---|---|---|---|---|
| list | 1080p | cpu | 15.71 | 15.69 | 15.69 | 0 | 0 | 0 |
| list | 1080p | gpu | 14.24 | 3.99 | 32.17 | 1 | 862.61 | 0 |
| list | 1080p | gpu+read | 37.82 | 27.78 | 55.81 | 2 | 889.33 | 8100 |
| form | 1080p | cpu | 0.67 | 0.68 | 0.68 | 0 | 0 | 0 |
| form | 1080p | gpu | 7.74 | 0.44 | 26.95 | 1 | 72.99 | 0 |
| form | 1080p | gpu+read | 33.69 | 25.19 | 53.57 | 2 | 80.21 | 8100 |
| dashboard | 1080p | cpu | 286.53 | 283.72 | 283.73 | 0 | 0 | 0 |
| dashboard | 1080p | gpu | 75.57 | 3.69 | 283.15 | 1 | 4294.51 | 0 |
| dashboard | 1080p | gpu+read | 99.02 | 24.15 | 308.99 | 2 | 4345.68 | 8100 |
| list | 4K | cpu | 46.56 | 46.54 | 46.54 | 0 | 0 | 0 |
| list | 4K | gpu | 34.87 | 4.1 | 109.96 | 1 | 868.21 | 0 |
| list | 4K | gpu+read | 137.72 | 101.31 | 211.98 | 2 | 895.11 | 32400 |
| form | 4K | cpu | 1.67 | 1.67 | 1.67 | 0 | 0 | 0 |
| form | 4K | gpu | 32.8 | 0.58 | 119.22 | 1 | 77.35 | 0 |
| form | 4K | gpu+read | 141.34 | 99.15 | 226.29 | 2 | 84.57 | 32400 |
| dashboard | 4K | cpu | 1837.92 | 1834.07 | 1834.08 | 0 | 0 | 0 |
| dashboard | 4K | gpu | 500.73 | 3.61 | 1976.42 | 1 | 4316.64 | 0 |
| dashboard | 4K | gpu+read | 594.31 | 85.35 | 2065.97 | 2 | 4316.6 | 32400 |

What it says, for the steps that follow:

- With the GPU drawing, the interface thread spends 0.4 to 4 ms a frame,
  against 16 to 1834 ms with the reference rasterizer: building the display
  list and the vertices is cheap; what costs is rasterizing.
- Reading frames back costs 25 to 100 ms of the interface thread (8 MiB a
  frame at 1080p, 32 MiB at 4K): the swapchain removes it (done for X11 and
  Wayland); readback stays for tests and as the fallback.
- Every frame is two waits for the GPU today (`vkQueueWaitIdle` after the
  one submission, two with readback): the next step to remove.
- The dashboard copies 4.2 MiB up every frame: its pictures go into the
  texture again each frame. Keeping textures between frames is a clear win
  to take.
- The GPU redraws the whole frame where the reference rasterizer redraws
  only what changed: on the form, whose change is one field, the reference
  rasterizer wins (0.7 ms against 7.7 ms on lavapipe). Damage on the GPU
  is the step for that.
- The dashboard on the reference rasterizer (287 ms at 1080p) is pictures
  scaled smoothly and soft shadows over most of the screen, since the
  changed bars span every card.

Rerun: `cd ui/bench && FRAMES=20 dovy run --release` (needs a Vulkan
driver: `apt-get install mesa-vulkan-drivers libvulkan-dev`).


## 2026-12-21: Dovy-UI on the GPU: two frames in flight, one submission a frame

Before, every GPU frame was submitted and waited for (`vkQueueWaitIdle`),
and a frame shown through the swapchain was two submissions and three
waits (the drawing, the image acquired with a fence, the copy into it).
Now the Vulkan renderer keeps two frames in flight, each with its own
command buffer, fence, descriptors, vertex, line and staging buffers: the
CPU records a frame while the GPU draws the one before, and waits only on
the fence of the frame before last, never on the frame it just submitted.
A frame shown through the swapchain is one submission: the image is
acquired on a semaphore the submission waits on, the copy into it is
recorded with the drawing, and the present waits on a semaphore the
submission signals. Reading back (tests, the fallback) still waits, as
it must.

`ui/bench` gained a mode **gpu at 60 Hz** (frames started 16.7 ms apart,
as the shells pace them) and a column of CPU waits, the times the CPU
had to block on the GPU. Main before this change against after, run
back to back (frame time, median / thread CPU, ms; the build before had
no paced mode, and waited for the GPU every frame, so its one figure stands
for both):

| Screen | Size | Way | Before | After | CPU waits a frame, after |
|---|---|---|---|---|---|
| list | 1080p | gpu | 11.24 / 2.88 | 11.03 / 3.47 | 1 |
| list | 1080p | gpu at 60 Hz | 11.24 / 2.88 | 3.98 / 3.98 | 0 |
| form | 1080p | gpu | 7.74 / 0.4 | 9.2 / 0.53 | 1 |
| form | 1080p | gpu at 60 Hz | 7.74 / 0.4 | 0.65 / 0.66 | 0 |
| dashboard | 1080p | gpu | 63.51 / 2.86 | 57.32 / 2.76 | 1 |
| dashboard | 1080p | gpu at 60 Hz | 63.51 / 2.86 | 53.85 / 2.49 | 1 |
| list | 4K | gpu | 32.87 / 3.56 | 28.21 / 3.91 | 1 |
| list | 4K | gpu at 60 Hz | 32.87 / 3.56 | 28.27 / 3.84 | 1 |
| form | 4K | gpu | 26.94 / 0.45 | 29.6 / 0.56 | 1 |
| form | 4K | gpu at 60 Hz | 26.94 / 0.45 | 34.93 / 0.56 | 1 |
| dashboard | 4K | gpu | 461.08 / 3.13 | 462.4 / 3.53 | 1 |
| dashboard | 4K | gpu at 60 Hz | 461.08 / 3.13 | 443.92 / 2.98 | 1 |

On lavapipe the GPU is the CPU's other cores, so when frames come back to
back, or a frame takes lavapipe longer than 16.7 ms (4K, the dashboard),
the queue fills and the CPU blocks on the frame before last: frame times
are then lavapipe's, as before. Where it keeps up (the list and the form
at 1080p) a frame costs the interface thread 4.0 and 0.65 ms instead of
11.2 and 7.7, with no wait: on a real GPU, which draws these frames in
well under a millisecond, that is every screen. The interface thread's
CPU time is 0.1 to 0.6 ms higher after (recording into a buffer of its
own per frame, checking the fence), within this machine's swings on most
rows; to be watched in the next steps. The shell's test now
checks one submission per frame through the swapchain. Kept.

## 2026-12-21: Dovy-UI on the GPU: scrolling as a layer

Step 5 of the GPU plan. A scrolling container paints its content between
a clip and its end; the window now notes each such run of operations
(`ScrollRun`). When the next frame paints the same content moved by
whole pixels (the move most of its operations agree on), the GPU front
end (`ui/core` `layer.dovy`, `GpuFrame.shift`) has the back end move the
pixels it kept (two `vkCmdCopyImage` through a scratch image, as a copy
inside one image must not overlap itself) and draws again only what the
move cannot give: the strip that came into view, what is new or gone in
the content, and what of the rest of the frame reaches into the
container (drawn where it is and where the move put it, unless it paints
the container's box evenly, as a background does). When those are apart,
each box is drawn on its own. A move by a fraction of a pixel (a step of
3 dp at density 1.5) is drawn again as before; a back end that cannot
move pixels does not set `canShift`; `DOVY_UI_GPU_LAYERS=0` turns it off.
The pixels are the reference rasterizer's (checked over scrolls up and
down at densities 1, 1.5 and 2 in `vulkan_test.dovy`).

`ui/bench`, the list scrolled by 3 dp a frame (frame time, median /
thread CPU / process CPU, ms; KiB copied up a frame; before is the same
build with `DOVY_UI_GPU_LAYERS=0`, run minutes apart):

| Screen | Size | Way | Before | After | KiB up, before / after |
|---|---|---|---|---|---|
| list | 1080p | gpu | 3.27 / 3.24 / 13.19 | 2.17 / 2.18 / 3.75 | 161 / 3.5 |
| list | 1080p | gpu at 60 Hz | 3.59 / 3.56 / 3.56 | 2.43 / 2.39 / 2.38 | 166 / 3.5 |
| list | 4K | gpu | 10.64 / 3.32 / 36.72 | 4.39 / 2.27 / 8.8 | 161 / 3.5 |
| list | 4K | gpu at 60 Hz | 3.53 / 3.47 / 3.47 | 2.35 / 2.36 / 2.36 | 166 / 3.5 |

A scrolled frame of the list now copies 3.5 KiB up instead of 161, costs
the interface thread 2.2 ms instead of 3.2 to 3.6 (the frame is no longer
recorded whole, though both display lists are still compared), and the
GPU's work (lavapipe, on the CPU: the process column) falls to a quarter
at 4K (8.8 ms against 36.7). The form and the dashboard do not scroll
and are unchanged. Animations get no layer: no modifier moves a subtree
or fades it as a whole (they change sizes and colours), and the damage
boxes of step 3 already keep their work to the box that changes; a
moving layer waits for such a modifier. Tests: `uivulkan` 11, `ui/core`
205, the Linux shell 22 on the four display setups, `validate.sh` with no
message. Kept.

## 2026-12-21: Dovy-UI on the GPU: pictures kept on the GPU, bulk copies, a pipeline cache

Step 6 of the GPU plan. Pictures stay in the GPU's texture from frame to
frame: the renderer remembers which picture each place of the texture
holds (`HeldPicture`, by its fingerprint) and copies only a new picture,
or one over which another was copied; before, every picture of the frame
was copied up every frame. The vertices, lines, glyph atlas and pictures
are written into the mapped buffers with one bulk copy each
(`copyInto`, through `__bufferHold` and `memcpy`) instead of a loop over
bytes. And the pipeline goes through a `VkPipelineCache` kept on disk
(`$XDG_CACHE_HOME/dovy-ui/vulkan-pipelines.bin`, `DOVY_UI_CACHE_DIR`): a
damaged or foreign cache is dropped and the pipeline made without it.

`ui/bench` (frame time, median / thread CPU / process CPU, ms; KiB copied
up a frame; before is main, run minutes apart on the same machine):

| Screen | Size | Way | Before | After | KiB up, before / after |
|---|---|---|---|---|---|
| list | 1080p | gpu | 3.28 / 3.29 / 13.4 | 3.34 / 3.39 / 14.37 | 161 / 161 |
| form | 1080p | gpu | 0.35 / 0.3 / 2.59 | 0.34 / 0.32 / 2.62 | 3.7 / 3.7 |
| dashboard | 1080p | gpu | 20.11 / 3.73 / 69.78 | 15.8 / 0.38 / 61.49 | 4214 / 13.8 |
| dashboard | 1080p | gpu at 60 Hz | 7.98 / 3.54 / 44.12 | 0.35 / 0.36 / 0.39 | 4265 / 65 |
| list | 4K | gpu | 10 / 3.75 / 38.86 | 9.95 / 3.68 / 37.82 | 161 / 161 |
| form | 4K | gpu | 1.29 / 0.39 / 10.98 | 1.03 / 0.35 / 8.64 | 3.7 / 3.7 |
| dashboard | 4K | gpu | 75.69 / 3.91 / 316.93 | 70.42 / 0.43 / 284.55 | 4214 / 13.8 |
| dashboard | 4K | gpu at 60 Hz | 77.61 / 3.85 / 300.26 | 74.1 / 0.46 / 292.9 | 4214 / 13.8 |

The dashboard's three pictures were 4.2 MB copied up every frame; now
13.8 KiB are (its instances), and its interface thread spends 0.4 ms on
a frame instead of 3.7 to 3.9. At 1080p and 60 Hz the dashboard's frame
falls from 8 ms to 0.35: the GPU (lavapipe, on the same cores) no longer
converts the pictures again. The list and the form copy no pictures and
are unchanged, within this machine's swings. On lavapipe the pipeline
cache holds only its 32-byte header, so it saves nothing here; it is
kept for drivers that compile pipelines (it costs one small file read at
start). Tests: `uivulkan` 10 (pictures kept, the cache kept and a
damaged one ignored), `ui/core` 202, the Linux shell 22 on the four
display setups, `validate.sh` with no message. Kept.

## 2026-12-21: Dovy-UI on the GPU: one instance a quad, rounded rectangles and shadows from their box

Two changes to what the GPU front end (`ui/core` `GpuFrame`) hands the
back end. Every quad is now one instance of 16 floats (its pixel box,
colour, shape box and parameters, as Metal's) instead of six vertices of
14: the vertex shader makes the corners. And rounded rectangles, their
outlines and shadows are no longer the reference rasterizer's lines
uploaded per shape (made on the CPU every frame, and summed by every
pixel of the shape's box): an instance carries the box and radius, and
the fragment shader finds the coverage, from the pixel's overlap with the
box along straight edges, and only for the pixels reaching into a corner
from the reference rasterizer's own curves, cut into the same lines
(`roundCover` in `ui.frag`). A shadow's layers are one instance, blended
in one. Pure distance formulas were tried first: the reference rasterizer
cuts each quarter circle into lines within a fifth of a pixel, so an exact
circle differed from it by up to 58 levels at small radii; made from the
same lines, rounded rectangles and outlines stay within one level of the
reference rasterizer (most are exact) and shadows within two (their layers
blended in one, not rounded one by one).

`ui/bench` (frame time, median / thread CPU / process CPU, ms; KiB copied
up a frame; before is the build of the entry below):

| Screen | Size | Way | Before | After | KiB up, before / after |
|---|---|---|---|---|---|
| list | 1080p | gpu | 4.24 / 3.61 / 14.59 | 2.89 / 2.86 / 10.82 | 863 / 161 |
| list | 1080p | gpu at 60 Hz | 4.15 / 3.83 / 3.83 | 2.78 / 2.91 / 2.9 | 889 / 166 |
| form | 1080p | gpu | 0.51 / 0.25 / 2.66 | 0.42 / 0.3 / 2.73 | 20 / 3.7 |
| dashboard | 1080p | gpu | 47.07 / 3.32 / 183.75 | 19.51 / 4.05 / 73.03 | 4295 / 4214 |
| dashboard | 1080p | gpu at 60 Hz | 51.37 / 3.49 / 200.69 | 21.03 / 3.94 / 73.96 | 4346 / 4265 |
| list | 4K | gpu | 11.33 / 3.9 / 41.3 | 10.24 / 3.01 / 37.15 | 868 / 161 |
| list | 4K | gpu at 60 Hz | 3.56 / 3.58 / 4.62 | 3.01 / 3 / 3 | 895 / 166 |
| form | 4K | gpu | 1.44 / 0.25 / 9.79 | 1.08 / 0.3 / 8.54 | 21 / 3.7 |
| dashboard | 4K | gpu | 301.51 / 3.05 / 1174.01 | 72.63 / 3.21 / 287.46 | 4317 / 4214 |
| dashboard | 4K | gpu at 60 Hz | 304.42 / 3.24 / 1207.45 | 71.64 / 3.67 / 294.17 | 4317 / 4214 |

The bytes copied up fall to a fifth (the dashboard's are its pictures,
copied every frame: for step 6), the dashboard, all cards and shadows,
costs the GPU a quarter of what it did (72.6 ms a frame at 4K on lavapipe
against 301.5, and 2,035 for the reference rasterizer), and the list's
frame costs the interface thread 2.9 ms instead of 3.6 to 3.8. The
dashboard's interface thread is 0.4 to 0.7 ms higher, within this
machine's swings on that row in earlier runs. Tests: `uivulkan` 7 (the
shapes test now with outlines, square corners and a small radius, shadows
on their own to two levels), `ui/core` 202, the Linux shell 22 on the four
display setups with `--features uivulkan`, `validate.sh` with no message.
Kept.

## 2026-12-21: Dovy-UI on the GPU: only what changed is drawn again

With its window, the GPU front end (`ui/core` `GpuFrame`) now compares the
display list with the last frame's, as the reference rasterizer does, and
draws again only the operations that reach into the box around what is
new or gone, scissored to it, over the pixels the target kept: the same
pixels as a whole frame's (checked against whole frames in
`vulkan_test.dovy`). A frame with no change is neither submitted nor
presented. The box goes to the compositor with the present
(`VK_KHR_incremental_present` where offered), and the Wayland shell's CPU
frames now pass theirs with `wl_surface.damage_buffer` instead of the
whole surface. Comparing costs the CPU: the text sizes of the boxes are
now cached per window (a scroll moves the same lines), which brought the
comparison of the list's 187 operations from about 2.5 ms to 0.3 ms; and
when frames keep changing over most of the window, comparing pauses for 8
frames after 3 in a row.

`ui/bench`, the GPU ways now given the window, as the shells do (frame
time, median / thread CPU / process CPU, ms; before is main with the
frames drawn whole, run on the same machine minutes apart):

| Screen | Size | Way | Before | After |
|---|---|---|---|---|
| list | 1080p | gpu | 8.29 / 2.96 / 26.7 | 4.24 / 3.61 / 14.59 |
| list | 1080p | gpu at 60 Hz | 3.39 / 3.36 / 3.65 | 4.15 / 3.83 / 3.83 |
| form | 1080p | gpu | 7.06 / 0.43 / 25.09 | 0.51 / 0.25 / 2.66 |
| form | 1080p | gpu at 60 Hz | 0.48 / 0.5 / 0.5 | 0.43 / 0.46 / 0.46 |
| dashboard | 1080p | gpu | 61.54 / 3.05 / 239.75 | 47.07 / 3.32 / 183.75 |
| dashboard | 1080p | gpu at 60 Hz | 64.08 / 3.03 / 246.23 | 51.37 / 3.49 / 200.69 |
| list | 4K | gpu | 28.96 / 3.27 / 99.15 | 11.33 / 3.9 / 41.3 |
| list | 4K | gpu at 60 Hz | 30.73 / 4.1 / 110.19 | 3.56 / 3.58 / 4.62 |
| form | 4K | gpu | 29.4 / 0.49 / 103.57 | 1.44 / 0.25 / 9.79 |
| form | 4K | gpu at 60 Hz | 28.31 / 0.5 / 101.92 | 0.44 / 0.46 / 0.46 |
| dashboard | 4K | gpu | 416.9 / 3.05 / 1611.37 | 301.51 / 3.05 / 1174.01 |
| dashboard | 4K | gpu at 60 Hz | 407.08 / 2.69 / 1627.24 | 304.42 / 3.24 / 1207.45 |

The GPU's work (the process's other threads on lavapipe) falls by a
quarter to nine tenths, and the list at 4K now keeps up at 60 Hz with no
CPU wait (30.7 ms a frame before, 3.6 after). The list at 1080p is the one
row without a gain: its scroll changes the rows, which hold nearly all its
vertices, so the box saves little, and the comparison adds about 0.3 ms on
the interface thread, within this machine's swings (the cpu way of the
same row moved from 11.7 to 9.5 ms between runs). Scrolling is what step 5
(layers) is for. The dashboard still copies its 4.2 MiB of pictures up
every frame: for step 6. Tests: `ui/core` 202, `uivulkan` 7, the Linux
shell 22 on the four display setups with and without `--features
uivulkan`, `validate.sh` with no message. Kept.

## 2026-12-21: ConcurrentMap on flat bins

`ConcurrentMap` was 16 persistent hash tries: a `get` cost 463 ns against
42 ns for a plain `Map`, a `set` 1790 ns. It is now one table of bins
that doubles as the map grows; a bin is a small list that is never
changed once published (a writer swaps in a copy), readers take no lock
and writers lock one of 16 stripes; a table is moved stripe by stripe
under the same locks, so no update is lost. In the runtime, entering an
epoch needs no fence while the program has a single thread.

`bench/collections` concurrent-map program (500,001 keys set, then
2,000,000 uncontended `get`): 1.19 to 1.64 s before, 0.27 to 0.48 s
after, three runs each on a loaded machine (about 3.5 times faster).

Tests: dev and release conformance `sync`, `cache`, `cluster`,
`collection`, `task`, `channel`; the new `sync_concurrent_map_growth`
(four readers and eight writers through several growths) 80 times in a
release build, 20 of them on two carriers, with no difference. Found on
the way: `sync_lockfree` printed a line that depended on which fiber ran
last (8 of 60 runs on main); the test now sets that key before printing.

## 2026-12-21: products, GELU, softmax and the element-wise helpers on the parallel loop

The parts of a matrix product (and each product of a batched one) are
now indices of `dovy_rt_parallel` instead of tasks: a part reads a plan
of addresses and works only through pointers, in scratch space taken
before the loop, so it never allocates or touches a list. A part is
worth at least 393,216 multiply-adds (about 5 µs); 64x64x64 stays on one
thread. `exp`, `tanh`, GELU and their slopes, relu, and the softmax rows
(plain, scaled, causal, backward), which ran on one thread, run in
fixed-size groups on the same loop; results are byte-identical whatever
the number of carriers.

Whole suite on a quiet machine, five alternating runs, median (min to
max), ms. "Before" is main with the block cache of the entry above.

| | Dovy before | Dovy now | Dovy now, 1 thread | PyTorch, 4 threads | PyTorch, 1 thread |
|---|---|---|---|---|---|
| Perceptron, step | 1.56 (1.27 to 1.73) | **1.30** (1.16 to 1.53) | 1.90 | 1.41 (1.18 to 1.72) | 2.71 |
| Classifier, step | 2.38 (2.20 to 2.66) | **2.92** (2.15 to 3.10) | 3.84 | 4.64 (2.94 to 5.11) | 9.04 |
| Transformer, step | 11.32 (9.52 to 13.54) | **8.61** (7.42 to 10.17) | 14.72 | 9.14 (8.50 to 9.86) | 14.83 |
| Perceptron, inference of 2048 | 4.95 | 4.71 | 9.46 | **2.87** | 8.04 |
| Classifier, inference of 1024 | 15.98 | **16.57** | 34.50 | 31.78 | 91.80 |
| Transformer, inference of 32 | 9.60 | 6.62 | 13.65 | **2.80** | 8.56 |
| Perceptron, one example | 0.050 | 0.047 | 0.033 | **0.023** | 0.022 |
| Classifier, one example | 0.037 | **0.037** | 0.025 | 0.078 | 0.087 |
| Transformer, one example | 0.578 | 0.634 | 0.523 | **0.455** | 0.486 |

The three training steps are now ahead of PyTorch on four threads (the
baseline of this log was 2.44, 8.39 and 26.2 ms). The classifier's step
measured again alone, eight runs each: 2.21 before, 2.36 now (medians),
within the spread. What still trails: inference of a batch for the
perceptron (1.6x) and the transformer (2.4x), and one example for the
perceptron (2x, where one thread is faster than four: the work is too
small to share) and the transformer (1.4x).

Products by shape, 4 threads, billions of multiply-adds per second,
before to now (ranges of three rounds on a loaded machine): 256x256x256
163-259 to 203-291; 128x784x256 `a@b.t` 67-93 to 159-245; 128x256x128
`a@b.t` 62-86 to 125-221; 1024x64x256 134-217 to 184-229. One thread is
unchanged.

Tests: dev conformance `tensor`, `ml_`, `autodiff`, `simd`, `learn`,
`parallel_loop`; release `ml_norm`, `ml_transformer`, `ml_xor`,
`ml_conv`, `tensor_matmul`, `ml_attention`.

## 2026-12-21: library packages compiled on demand (build time)

Measured first: a release build of the transformer of the AI suite took
about two minutes (229 s of processor time on four cores), a debug build
4.8 s. The program was 102 MB of LLVM IR in 3,963 functions: every
function of every imported package was compiled, used or not (the
recurrent, convolution and normalization layers, JSON, time zones), and
with them every kernel they instantiate. Only the prelude was compiled
on demand.

Now the standard library's packages are too, in both compilers: a
function of a `std.` package is lowered when something reaches it. The
program's own packages and its dependencies are still lowered whole,
since their functions may be found by name (a script's host).

| Release build | Processor time before | after | Wall time after (loaded machine) | Binary before | after |
|---|---|---|---|---|---|
| Transformer | 229 s | 103 s | 52 s | 13.0 MB | 8.4 MB |
| Perceptron | not measured | 89 s | 45 s | 13.0 MB | 7.8 MB |

Same loss, same step time. What is left of the build is mostly the
product kernels: 45 MB of the IR was `tile`, `tileA` and `packRows`
instantiated for every element type, lane count and row count, chosen by
run-time tests of the element size and by a build constant, and the
`f64` kernels are named by the parallel loop's non-generic part function.
Skipping a branch whose condition the compiler knows (`__sameType`, a
`const`) was tried in the Rust compiler and worked, but it changes
function bodies that the verifier and the self-hosted compiler check, so
it is left for a change made in both at once, together with choosing the
kernels by type in `std/tensor`.

Tests: the whole dev conformance suite (544 programs), `selfhost_lower`,
release conformance for `ml_xor`, `json`, `script`, `http_server`,
`tensor_matmul`, `cache`, `inject`, `time`, `fs`, `regex`. Found on the
way: `dovy_mir`'s `every_conformance_program_is_proven` fails on main for
`string_search` (not from this change).

## 2026-12-21: a larger transformer through autodiff (baseline)

New benchmark `bench/ai/large`: a decoder-only transformer written by
hand from tensor operations inside `@Differentiable` functions (width
512, 8 heads, 4 pre-norm blocks, feed-forward of 2048 with exact GELU,
256 tokens, batch 8, 12.7 million parameters), trained with Adam through
`valueAndGrad`, and the same model from the same operations in PyTorch.
Losses match (3.52 to 3.07 against 3.56 to 3.07 in six steps).

| | Step | Processor time per step | Cores busy | Peak memory | Page faults per step |
|---|---|---|---|---|---|
| Dovy | 1.14 to 1.17 s | 2.3 s + 0.15 s system | 2.1 | 988 MB | 111,000 |
| Dovy, one thread | 2.1 to 2.5 s | 2.2 s | 1.0 | 981 MB | 112,000 |
| PyTorch, 4 threads | 0.58 to 0.63 s | 2.4 s | 3.8 | 1,512 to 1,523 MB | under 14,000 |
| PyTorch, 1 thread | 1.55 to 1.61 s | 1.5 s | 1.0 | 1,503 to 1,545 MB | under 3,000 |

Dovy holds a third less memory and is twice as slow on four threads.
Where the time goes (`perf`, all threads): matrix products 58% (level
with MKL per core: about 125 GFLOP/s); element-wise and broadcast
operations, exp/GELU/softmax lanes 18%; allocation and page faults 11%;
adding into gradients 7.5%; copies 2%. The main thread has 48% of the
samples and 65% of those are outside the parallel kernels: about 0.7 s
of each 1.15 s step runs on one thread. Serial today: `combine` /
`lanewise` (every `+ - * /` of two tensors and every `+=` the backward
pass emits), `withScalar`, `zerosLike`, `accumulate`, the reductions
(`sum`, `mean`, `sumTo`), `spread`, `contiguous`/`gathered`, `sqrt`,
`log`, the optimizer's `adamRun`; the adjoint of softmax is emitted as
four passes instead of the library's `softmaxBackward`.

What the generated backward pass keeps alive, per block, about 130 MB:
seven activations in the loop records (four of them only for their
shape), the centered and normalized inputs of both norms, the softmax
output and the scores before scaling (kept only for a gradient of the
scale that `wrt` excludes), two `[2048, 2048]` tensors of the
feed-forward. The gradients of the mask and scale are computed although
`wrt = 0` asks for the parameters alone. A LayerNorm written from tensor
operations and `ml.layerNorm` give the same code, so no difference in
memory between them shows here.

Not expressible in a `@Differentiable` function today (worked around in
the benchmark): a `List<Int>` or `Bool` parameter, reading `.shape`, a
top-level `const`, converting an `Int` to a float, a `let` of type `Int`
(the generated code fails to type-check, reported at the last line of
the file), `scaledSoftmax(causal = true)`, `valueAndStep` with a list of
tensors. The release build takes 13 to 18 minutes: the pullback is one
function of 600,000 lines of IR (2.5 million with the blocks inline),
and the unused derivative for every argument is generated as well.

Order of work by measured gain: the element-wise, reduction, fill and
copy paths on the parallel loop; adjoints assigned on their first
contribution instead of zeros then add; large freed blocks kept (next
entry); only what `wrt` asks computed and kept; fused adjoints for
softmax and LayerNorm; the size of the generated pullback.

## 2026-12-21: large freed blocks kept in proportion to the program

The allocator kept freed blocks of 64 KiB to 2 MiB, 8 MiB in all: right
for the small models, nothing for a model whose activations are 4 to 17
MiB. It now follows the most memory the program held in big blocks: the
budget is an eighth of that peak (8 MiB at least), blocks up to an
eighth of the budget are kept as before, and blocks of 8 MiB and more
up to a quarter of the budget. Blocks between 2 and 8 MiB of a small
program are still returned (keeping them raised the image classifier
from 156 to 167-193 MB).

| `bench/ai/large`, 6 steps | Page faults | System time | Peak memory |
|---|---|---|---|
| before | 826,000 | 1.3 to 1.6 s | 985 MB |
| after | 282,000 | 0.54 to 0.70 s | 985 MB |

Small models unchanged: language model 38-39 MB, image classifier
152-153 MB, perceptron 59 MB, same fault counts.

## 2026-12-21: loop pullbacks without zeros, list gradients without sums

The generated backward pass treated a loop's body worse than the
function's own level: every value of an iteration was kept in a list,
its adjoint started as `zerosLike()` and each contribution made a new
tensor (`d += g`), and the gradient of a `List<Tensor>` parameter was
a list of zeros added to (`d[i] = d[i] + g`). In a stack of layers
written as a `for` that is everything. Now, in both compilers:

- an adjoint inside a loop starts at its first contribution and later
  ones add in place (`accumulate`);
- a value the backward pass reads only for its shape has its shape kept
  per iteration, and a value it never reads is not kept;
- the adjoint of a list starts as `zerosView()` (no storage) and takes
  each first gradient as it is (`accumulated`).

`bench/ai/large`, alternated on a quiet machine: step 1.07-1.13 s to
0.95-1.03 s, peak memory 985 to 914 MB, page faults 282,000 to 252,000,
loss identical to the last digit (3.0666869). Checks: `dovy_hir` unit
tests 29 passed, dev conformance `autodiff,ml_,learn,tensor` passed.
The self-hosted comparison of written members passes for every autodiff
program; it reports one difference in `quote_methods`, which has no
`@Differentiable` function (not from this change). The `incremental`
test of `dovy_hir` ran 17 minutes without ending and was stopped; it
exercises parsing and checking, not this code.

## 2026-12-21: inference kernels, element-wise sums on the parallel loop

Four changes from the inference work, merged with the two entries above
and measured together. `Simd` members (`min`, `max`, `abs`, `sum`...)
were real calls passing a 512-bit value through memory: they are now
always inlined, in both compilers (`relu` of 64x256: 7.4 to 1.7 µs).
Causal softmax tails use the vector `exp`; batches of small products
are shared whole; a contiguous batch times one matrix is one flat
product; narrow products (fewer than 16 columns by a transposed
operand) take the shared dot path with bounds checked once; a product
that starts from a bias is not zero-filled first; fills, `x op y` of
equal shapes and `accumulate` from 64 Ki `f32` elements run on the
parallel loop.

Quiet machine, 4 threads, ms, two alternated runs each, before (main at
438d8bd6) and after; PyTorch 4 threads from the earlier table:

| | Before | After | PyTorch |
|---|---|---|---|
| transformer, step | 8.8 to 9.5 | 7.4 to 7.7 | 9.14 |
| transformer, batch of 32 | 8.2 to 8.8 | 3.9 to 4.6 | 2.80 |
| transformer, one | 0.65 to 0.67 | 0.41 to 0.42 | 0.455 |
| perceptron, step | 1.32 to 1.55 | 1.04 to 1.09 | 1.41 |
| perceptron, batch of 2048 | 5.2 to 5.5 | 2.99 to 3.01 | 2.87 |
| perceptron, one | 0.046 | 0.032 to 0.033 | 0.023 |
| classifier, step | 2.6 to 3.1 | 2.3 to 2.5 | 4.64 |
| classifier, batch | 17.7 | 11.5 to 12.2 | 31.8 |

Peak memory unchanged or lower (60, 155-159, 39 MB). The larger
transformer does not move with these (0.95 to 1.08 s both): its
serial part is elsewhere (next entry). Still behind PyTorch: batch
inference of the transformer (1.5 times) and one example of the
perceptron on 4 threads (0.0205 with one thread, ahead).

Checks on the combined tree: dev conformance
`tensor,ml_,autodiff,simd,learn,parallel_loop,list,json` passed;
release conformance `ml_norm,ml_transformer,ml_xor,ml_conv,
tensor_matmul,ml_attention,autodiff` passed; `selfhost_lower` 4
passed.

## 2026-12-21: the serial part of a large training step

Profile of `bench/ai/large` after the entries above: the main thread
had 47% of the samples and each of the three others 17.5%, so what ran
on one thread set the step time. In order of size, now on the parallel
loop (`f32`, from 64 Ki elements, results bit-identical to the serial
loops on 1, 3 and 4 threads, checked on programs that compare old and
new binaries):

- `x op y` with broadcasting (a bias added to every row, a row scaled
  by a column, a tensor and a mask) and `x op scalar`: rows of the last
  axis shared out (`spreadInto`), 5.2% of all samples on one thread
  before;
- adjoints first written inside a branch start as `zerosView()` (no
  storage) and take their first contribution as it is; `spreadAlong`
  returns a view instead of zeros plus a sum plus a division;
- Adam's three loops (`scaledAdd`, `scaledAddSquares`, `adamApply`);
- sums along an axis: each row's along the last axis, groups of 128
  columns along another, every element added in the same order as
  before.

| `bench/ai/large`, 4 threads | Step | Peak memory |
|---|---|---|
| morning baseline | 1.14 to 1.17 s | 988 MB |
| loop pullbacks, block cache | 0.95 to 1.03 s | 914 MB |
| broadcast on the parallel loop | 0.78 to 0.83 s | 908 MB |
| this entry | 0.60 to 0.81 s | 907 MB |
| PyTorch 4 threads, same hour | 0.54 to 0.95 s | 1,512 MB |

The machine was noisy for the last two rows (PyTorch's three runs:
0.54, 0.72, 0.95 s; Dovy's, alternated with them: 0.64, 0.79, 0.77 s):
the two are level where Dovy was twice as slow, with 40% less memory.
After the broadcast change the main thread had 33.5% of the samples
against 22% for each other thread; what was still serial then is what
this entry moves (not profiled again yet). Small models unchanged
(classifier step 2.06-2.21 before, 2.08-2.27 after; perceptron 1.0;
transformer 7.4-8.2 both; same losses, same peak memory).

Checks: `dovy_hir` unit tests 29 passed; dev conformance
`tensor,ml_,autodiff,simd,learn,parallel_loop` passed; release
conformance `ml_norm,ml_transformer,ml_xor,ml_attention,ml_optim,
autodiff_tensor,autodiff_loop,tensor` passed; self-hosted comparison
of written members: only `quote_methods` differs, as before this work.

## 2026-12-21: full suite on main; softmax adjoint in one pass; worker count read once

**Full checks on main (f372ba9b + handoff):** all 544 conformance
programs in dev builds: 543 pass; `tls.dovy` failed once on one carrier
(the server reported a reset where it expects the client's alert). It
is a timing race: run directly under load it fails 2 to 7 times in 25
on four carriers with today's binary and 3 in 25 with a binary from
before the day's last batches, 0 in 20 on one carrier when the machine
is quiet. Self-host tests: 10 of 11 pass, `selfhost_lower` 4 of 4. The
failing one, the comparison of written members on `quote_methods`
(added 21 Dec 04:51 by another lane), was a listing difference: a
quoted member's text has no final line break, and the self-hosted
listing dropped its last character. Both listings now end each member
with a line break; the comparison passes.

**Softmax adjoint.** `softmax(-1)` in a `@Differentiable` function
goes back through `softmaxBackward` (one pass over the rows) instead
of `y * (d - sum(d * y))` in four. No expected output changed: the
sums differ in the last bits only (the large benchmark's loss reads
3.0666866 for 3.0666869). Peak memory of `bench/ai/large` 907 to
887 MB.

**Build time of `bench/ai/large`.** 13 to 15 minutes this morning,
1 min 38 s now. The cause was not the size of the source but the
generated backward function releasing every live tensor on each of its
81 failure exits (18,700 release calls, each inlined: 622,000 lines of
optimized IR for one function). The loop pullbacks of the entries above
no longer declare an adjoint and a zero for every value of an
iteration, which removed most of those locals. Nothing else was needed.

**One example on four threads.** `dovy_rt_worker_count` and every
shared loop asked the system for the number of cores (a file read)
when `DOVY_THREADS` is not set: 0.7 s of system time in 200,000 small
products. The count is read once now. A 1x784 by 784x256 product:
18.0 µs on four threads to 14.0, the same as on one.

Quiet machine, 4 threads, ms, three runs each; PyTorch from the table
of the morning except the larger transformer, run alternately:

| | Dovy | PyTorch |
|---|---|---|
| perceptron: step / batch of 2048 / one | 0.78-0.96 / 2.2-2.5 / 0.0204 | 1.41 / 2.87 / 0.023 |
| classifier: step / batch / one | 2.1-2.8 / 11.0-11.8 / 0.0227 | 4.64 / 31.8 / 0.078 |
| transformer: step / batch of 32 / one | 7.5-8.3 / 3.6-4.4 / 0.37-0.44 | 9.14 / 2.80 / 0.455 |
| larger transformer, step | 0.61-0.70 s | 0.52-0.55 s |

Behind PyTorch now: batch inference of the small transformer (1.3 to
1.5 times) and the larger transformer's step (12 to 15%, at 887 MB
against 1.5 GB). Batch inference scales 3 times from one thread to
four (12.1-14.0 ms to 3.9-4.8) with the threads balanced (main 26.7%
of the samples, others 24.5%); 19% of the samples are carriers
spinning while the main thread copies (`gathered`, `rows`, `memmove`:
the split and merge of attention heads) and wakes them. What is left
there is per-core cost (GELU 10%, softmax 9%) and those copies.

Not done: pullbacks of called functions still compute the gradients
`wrt` excludes. Each variant of a function is written whole, so the
caller's variant can name a callee variant (`f__vjp_0_1`) and renumber
its `__gN.k`; what it needs is variants written on demand (the sets are
collected from call sites before any function is written) in both
compilers. Measured stake on the large benchmark: the mask's and the
scale's gradients, about 1 to 2% of the step and 68 MB.

Checks for this entry: dev conformance `autodiff,ml_,tensor,parallel,
task,channel,quote` passed; release `autodiff_tensor,ml_attention,
ml_transformer,parallel_loop` passed; `dovy_hir` unit tests 29 passed;
self-hosted comparison of written members passed.

## 2026-12-21: copies of views on the parallel loop

`gathered` (what `contiguous`, and any kernel given a transposed view,
copy through: the split and merge of attention heads) ran on one
thread. For `f32` views from 64 Ki elements it now gives each position
along the first axis to the parallel loop; a transposed matrix keeps
its tiled copy. Same bytes as before on 1 and 4 threads (a program
comparing digests of eight views with the old binary).

`bench/ai/large`, alternated, quiet machine: step 0.57-0.61 s before,
0.52-0.59 s after; PyTorch the same hour 0.52-0.55 s. Small
transformer unchanged within noise (batch inference 3.3-4.1 ms both).

Checks: dev conformance `tensor,ml_,autodiff,learn` passed; release
`ml_attention,ml_transformer,tensor_matmul,autodiff_tensor,ml_norm`
passed.

## 21 December, night: `tls.dovy` no longer depends on timing

The one program that failed the full run (`tls.dovy`, 2 to 7 runs in 25 under
load) was a real race in the library, not in the test. A side that refuses a
handshake sent its fatal alert and closed the socket at once. If records from
the peer were still unread, TCP answers the close with a reset, and the reset
can discard the alert before the peer reads it: the server reported
"connection reset by the peer" instead of "TLS alert from the peer:
bad_certificate".

`TlsStream.abort` now ends its sending side after the alert, reads what the
peer still sends until the peer closes (64 reads or one second at most), and
only then closes. 80 runs of 80 pass under load (40 on four carriers, 40 on
one); the network conformance programs pass.

## 21 December, night: a report of "4 to 5 times slower", two new benchmarks

The lane porting a multi-task model reported Dovy 4 to 5 times slower than
PyTorch per update (30 s against 7.6 s, 70 s against 14.6 s; 2.2 to 2.5
times less memory). Its compiler was from 21 December 01:27, before the
day's changes, built without `--cpu native` (no 16-lane or shared-loop
paths), threads at defaults (2.4 of 4 cores busy). Two benchmarks now hold
that model's shapes, on random data:

- `bench/ai/seq`: a GRU over a prompt of 160 tokens, four transformer
  decoder blocks (width 104, 4 heads) over 96 tokens attending to the
  GRU's states, 700 classes, batch 24.
- `bench/ai/image`: 3x3 convolutions, group normalization, SiLU, a strided
  convolution and a transposed one, batch 8 of 3x64x64, width 32.

Measured while other builds were running (to be redone on a quiet machine):

| ms a step, one thread | Dovy | PyTorch |
|---|---|---|
| seq | 366 | 293 |
| image, before | 194 to 257 | 82 to 97 |
| image, after | 120 to 137 | |

`seq` on four threads: 194 ms. Its profile on one thread: the product's
tile 40%, softmax 8%, packing 7%: nothing but the products stands out, so
the 4 to 5 times is not in the layers on today's compiler.

**Group normalization and SiLU in one pass.** `GroupNorm` was fifteen
whole-tensor operations forward and twelve backward, `SiLU` five and nine
(two `tanh`); together a third of the image model's step (`spreadAt` 12%,
`combineAt` 9%, lanes 5%). `GroupNorm` now goes through layer
normalization's row kernels (`layerNormRows`, `layerNormBackRows`), which
take `period` sets of weights (row `r` uses set `r % period`: the groups)
and, backward, sum the weight's and the bias's gradients per run of
`positions` elements (a channel). `SiLU` is two lane functions
(`Tensor.silu`, `siluBackward`). Same loss on the image model (1.035351
after 12 steps, and now the same on one and four threads; before, 1.0353512
on four). Gradients checked against central differences in
`ml_layers_more` (rows of whole vectors, one group, one group per channel).

**Called functions skip the gradients `wrt` excludes.** In a `wrt`
variant, a call to a `@Differentiable` function of the same file whose
pullback is read for only some gradients calls that function's own variant
(`g__vjp_<positions>`), and lines of a loop's or a branch's pullback that
only feed an adjoint nobody reads are dropped. On the larger transformer
the loss's variant calls `selfAttention__vjp_0_1_2_3_4`: the gradients of
the mask and of the scale are no longer computed or summed. Peak memory
882 MB to 821 MB, the same loss (3.0666866). Functions imported from
another file are not narrowed (the import mapping knows only the exact
`__vjp` names). New conformance program `autodiff_wrt_calls`.

Tests: `dovy_hir --lib` 30 passed; the self-hosted compiler writes the
same text; dev conformance `autodiff,ml_,learn,tensor` passed; release
`autodiff,ml_norm,ml_transformer,ml_attention,ml_layers` passed. No
expected output re-recorded (four lines added to `ml_layers_more`).

## 21 December, late: the reporting lane's new measure; GRU and LSTM

The lane that reported 4 to 5 times measured again on main with
`--release --cpu native`: its model now takes 6.33 s an update against
PyTorch's 7.63 s on one task and 14.76 s against 14.60 s on the other
(30.4 s and 69.8 s before), with 1.56 GB against 3.29 GB and 2.11 GB
against 4.81 GB. `--cpu native` alone was 2.3 times. Its standalone
benchmark is now `bench/ai/seq/seq_train` (decoder and GRU, its figures on
a quiet machine: decoder 165 to 201 ms against PyTorch 124 to 129, GRU 48
to 57 against 38 to 41).

**GRU and LSTM over a sequence.** Each step made two products (input and
state), and going back four more (two weight gradients, the input's and
the state's gradients), each on 24 rows, each packing the weight again,
each weight gradient added to a full-size parameter: 160 steps of that.
Now the input's part of every step's gates is one product over the whole
sequence (`stepRows`, steps one under the other), and so are the two
weight gradients and the input's gradient; only the state's product stays
in the loop, one forward and one back. Also found in the profile:
`f32(1) - x` (`subtractedFrom`) and `k / x` went element by element
through a closure (4.8% plus most of an 8% `dovy_rt_release`), now through
the vector kernel that already took a scalar on the left; `concatenated`
added element by element, now one copy of memory for each run.

| ms a step, four threads, other builds running | before | after |
|---|---|---|
| GRU [24, 160, 104] | 42.8 to 46.4 | 29.3 to 31.1 |
| GRU, one thread | 43.2 to 45.9 | 34.0 to 38.6 |
| LSTM, two layers, [24, 160, 104] | 260 to 317 | 183 to 235 |

The same losses to every digit printed (0.07885496; 0.002267374). The
weight gradients are now summed by one product instead of step by step,
so their last bits can differ; no expected output changed.

Tests: dev conformance `ml_,tensor,learn` passed, release
`ml_layers` and the recurrent programs passed. The full dev suite on main
before this change (546 programs, `tls.dovy` included): all passed, 1214 s.

## 2026-12-21: small transformer, batch inference

Four changes, each with the same bits as before on 1, 3 and 4 threads
(digests of every kernel touched, on many shapes, and the loss lines
of the three AI benchmarks), no expected output re-recorded:

- **GELU and erf lane loops.** `lanesAt` called `laneFunction` once
  per 16-lane vector (a jump table, the vector through memory); it now
  runs one loop per function with the function inlined. `erfLanes`
  takes |x| from its bits, at most 4 (the formula gives 1 in `f32`
  from 3.92), and its `exp` skips `expLanes`'s range checks; softmax's
  `exp` skips the overflow ones (its inputs are at most 0). Exact GELU
  of [2048, 256] on one thread 718-890 us to 497-548; causal softmax
  of [32, 4, 64, 64] 682-689 to 631-659.
- **Bias in the tiles.** `matmulAdd` filled `c` with the bias (a
  memmove of the whole result, 4% of the samples) before the tiles
  loaded it back; the tiles now start their sums from the bias row.
  Linear 64->256 on [32, 64, 64], 4 threads 236-262 us to 189-200.
- **Heads merged by their products.** `Tensor.matmulHeads` writes each
  head's product where its rows go in `[b, t, size]` (per-product
  offsets in the batched product's table, rows `heads * n` apart);
  attention's context, dq, dk and dv are no longer copied out of
  `[b, heads, t, d]`. 113-128 us to 78-88 for the context.
- **GELU in the product.** `Sequential.forward` runs a Linear followed
  by a GELU as one product whose parts apply the GELU to each row of
  tiles as soon as it is summed (`matmulAddGelu`); the GELU keeps the
  product for its backward pass. Linear+GELU on [32, 64, 64], 4
  threads 443-448 us to 411-418.

Tried and dropped: the three projections of attention as one product
(weights side by side, views of the result): no measurable change,
the copy of the weights costing what the two loops saved. The tail of
a causal softmax row as one masked vector: slower, and it changed the
order of the sum.

Alternated with main and PyTorch, loaded machine (load 5 to 8), ms,
min-median:

| | main | now | PyTorch |
|---|---|---|---|
| step, 4 threads | 6.42-8.90 | 5.71-8.70 | 8.87-19.4 |
| batch of 32, 4 threads | 3.82-5.50 | 3.38-5.54 | 3.02-3.50 |
| one, 4 threads | 0.359-0.417 | 0.285-0.322 | 0.380-0.513 |
| step, 1 thread | 13.6-14.7 | 11.6-11.8 | 16.3-18.4 |
| batch of 32, 1 thread | 10.8-11.8 | 8.50-8.93 | 7.31-10.3 |
| one, 1 thread | 0.345-0.358 | 0.282-0.316 | 0.440-0.533 |

The perceptron and classifier steps did not move (mlp 1.86-1.95 to
1.51-1.81, cnn 4.52-4.80 to 4.19-4.55 under the same load). Peak
memory: the heap (RssAnon) of lm is the same, 34.0 MB; the binary's
mapped pages grew 0.8 MB (more code inlined), which is what
`ru_maxrss` shows. What is left behind PyTorch is batch inference on
four threads: on a loaded machine the carriers' spinning loses most
(one thread is ahead of PyTorch), and softmax rows still cost about
80 ns each (a scalar tail and a lane-by-lane horizontal sum whose
order fixes the bits).

Checks: dev conformance `tensor,ml_,autodiff,simd,learn,parallel_loop`
passed; release `ml_norm,ml_transformer,ml_attention,tensor_matmul,
autodiff_tensor` passed.
## 22 December: the whole AI suite on a quiet machine

Main at 13f3ac68, every program built once with `dovy build --release
--cpu native`, nothing else running on the 4-core machine. For each model
and thread count, Dovy and its PyTorch original ran in turn five times
(`DOVY_THREADS` and `AI_THREADS` both 4, then both 1; `seq_train` with
`BENCH_STEPS=20`); median, then the range, of what each prints, and the
peak resident memory from `os.wait4`. Below 1 in the last column, Dovy is
faster. The suite of `bench/ai/run.py` (perceptron, classifier, small
transformer, with JAX) was run again and published as
`bench/results/2026-12-22-ai-cpu-linux-x64.*` with its charts.

| Model | Threads | Measure | Dovy | PyTorch | Dovy / PyTorch |
|---|---|---|---|---|---|
| Perceptron | 4 | step, ms | 0.930 (0.900-0.999) | 1.60 (1.47-1.70) | 0.58 |
| Perceptron | 4 | batch inference, ms | 2.92 (2.48-3.15) | 3.47 (2.75-4.62) | 0.84 |
| Perceptron | 4 | one example, ms | 0.022 (0.022-0.034) | 0.029 (0.026-0.033) | 0.76 |
| Perceptron | 4 | peak memory, MB | 60.1 (59.9-60.3) | 786 (786-786) | 0.08 |
| Perceptron | 1 | step, ms | 1.61 (1.59-2.21) | 2.45 (2.12-2.94) | 0.66 |
| Perceptron | 1 | batch inference, ms | 10.9 (7.3-11.9) | 9.66 (7.59-11.24) | 1.13 |
| Perceptron | 1 | one example, ms | 0.038 (0.022-0.042) | 0.039 (0.024-0.041) | 0.97 |
| Perceptron | 1 | peak memory, MB | 59.8 (59.3-60.0) | 783 (782-783) | 0.08 |
| Convolutional classifier | 4 | step, ms | 2.65 (2.13-3.53) | 4.25 (3.40-4.97) | 0.62 |
| Convolutional classifier | 4 | batch inference, ms | 10.9 (9.8-11.4) | 34.9 (33.3-36.9) | 0.31 |
| Convolutional classifier | 4 | one example, ms | 0.029 (0.027-0.047) | 0.085 (0.080-0.134) | 0.34 |
| Convolutional classifier | 4 | peak memory, MB | 158 (155-159) | 787 (787-789) | 0.20 |
| Convolutional classifier | 1 | step, ms | 3.89 (3.77-3.95) | 8.86 (7.40-10.59) | 0.44 |
| Convolutional classifier | 1 | batch inference, ms | 28.6 (27.8-30.5) | 111 (102-115) | 0.26 |
| Convolutional classifier | 1 | one example, ms | 0.028 (0.027-0.031) | 0.114 (0.096-0.152) | 0.24 |
| Convolutional classifier | 1 | peak memory, MB | 126 (125-126) | 787 (787-788) | 0.16 |
| Small transformer | 4 | step, ms | 6.26 (5.86-8.08) | 8.22 (7.84-12.21) | 0.76 |
| Small transformer | 4 | batch inference, ms | 3.89 (3.14-4.05) | 2.53 (2.45-3.18) | 1.54 |
| Small transformer | 4 | one example, ms | 0.381 (0.353-0.559) | 0.452 (0.431-0.516) | 0.84 |
| Small transformer | 4 | peak memory, MB | 39.2 (38.7-39.6) | 792 (788-792) | 0.05 |
| Small transformer | 1 | step, ms | 14.3 (11.1-16.7) | 15.0 (13.8-21.6) | 0.95 |
| Small transformer | 1 | batch inference, ms | 9.62 (8.98-14.21) | 9.46 (7.36-10.11) | 1.02 |
| Small transformer | 1 | one example, ms | 0.498 (0.322-0.549) | 0.527 (0.485-0.852) | 0.94 |
| Small transformer | 1 | peak memory, MB | 39.4 (39.1-39.6) | 792 (786-797) | 0.05 |
| Image model (bench/ai/image) | 4 | step, ms | 56.7 (52.1-61.9) | 35.5 (30.8-38.2) | 1.60 |
| Image model (bench/ai/image) | 4 | peak memory, MB | 148 (143-150) | 815 (804-830) | 0.18 |
| Image model (bench/ai/image) | 1 | step, ms | 140 (104-150) | 98.8 (80.1-109.2) | 1.42 |
| Image model (bench/ai/image) | 1 | peak memory, MB | 108 (105-109) | 808 (808-834) | 0.13 |
| Sequence inference (bench/ai/seq) | 4 | step, ms | 172 (160-190) | 162 (144-175) | 1.06 |
| Sequence inference (bench/ai/seq) | 4 | peak memory, MB | 214 (214-214) | 929 (920-935) | 0.23 |
| Sequence inference (bench/ai/seq) | 1 | step, ms | 339 (306-433) | 279 (263-371) | 1.22 |
| Sequence inference (bench/ai/seq) | 1 | peak memory, MB | 214 (214-214) | 913 (894-921) | 0.23 |
| Decoder training (seq_train, BENCH=decoder) | 4 | step, ms | 159 (154-168) | 124 (118-126) | 1.28 |
| Decoder training (seq_train, BENCH=decoder) | 4 | peak memory, MB | 260 (259-260) | 915 (910-940) | 0.28 |
| Decoder training (seq_train, BENCH=decoder) | 1 | step, ms | 372 (352-397) | 302 (261-355) | 1.23 |
| Decoder training (seq_train, BENCH=decoder) | 1 | peak memory, MB | 266 (265-266) | 934 (922-939) | 0.28 |
| GRU training (seq_train, BENCH=gru) | 4 | step, ms | 30.4 (28.7-34.1) | 38.6 (36.7-50.9) | 0.79 |
| GRU training (seq_train, BENCH=gru) | 4 | peak memory, MB | 51.0 (50.9-51.3) | 808 (800-816) | 0.06 |
| GRU training (seq_train, BENCH=gru) | 1 | step, ms | 35.3 (33.9-41.5) | 39.6 (39.1-47.6) | 0.89 |
| GRU training (seq_train, BENCH=gru) | 1 | peak memory, MB | 50.9 (50.3-51.0) | 807 (804-820) | 0.06 |
| Larger transformer (bench/ai/large) | 4 | step, ms | 548 (528-566) | 496 (425-506) | 1.10 |
| Larger transformer (bench/ai/large) | 4 | peak memory, MB | 821 (821-822) | 1549 (1509-1581) | 0.53 |
| Larger transformer (bench/ai/large) | 1 | step, ms | 1644 (1608-2006) | 1550 (1438-1636) | 1.06 |
| Larger transformer (bench/ai/large) | 1 | peak memory, MB | 827 (827-828) | 1533 (1514-1565) | 0.54 |

Dovy is ahead on the perceptron, the classifier (2.5 to 4 times faster in
batch inference), the small transformer's training step and one-example
inference, and GRU training; it uses 2 to 15 times less memory everywhere.
It is behind on the image model (1.60 on four threads, 1.42 on one), the
decoder's training (1.28), the small transformer's batch inference (1.54,
the parallel loop's scheduling, being worked on in `tensor.dovy`), the
larger transformer (1.10) and sequence inference (1.06 to 1.22). The image
model, stride-1 convolutions, is the furthest behind outside the areas
other agents hold: next.

## 22 December: strided and transposed convolutions run directly

`directFits` took only stride 1, so the strided `Conv2d` and the
`ConvTranspose2d` of `bench/ai/image` went through unfold, a matrix
product and fold: about half of the step for two layers of five (quiet
machine, four threads: 56.7 ms against PyTorch's 35.5). Now:

- a strided convolution (forward, both gradients, `conv2dVjp`) splits the
  image into its phases and runs the direct kernels on them (`tapTile`,
  `gradTile9`, `phaseInto`); the weight gradient splits the images once,
  in parallel, for all its filter tasks; the input gradient computes only
  the rows and columns each phase has;
- `ConvTranspose2d` uses the same kernels with the roles swapped (padding
  up to kernel - 1);
- the stride-1 tiles read and write through held addresses (a retain, a
  release and a checked `List.store` went at every kernel call);
- a `GroupNorm` followed by a `SiLU` in a `Sequential` is one layer, as
  `Conv2d` with `ReLU`: the normalization pass writes the SiLU, and going
  back each row's gradient goes through the SiLU's slope inside the
  normalization's pass.

| image, ms a step (shared machine, minimum of alternated runs) | before | after | PyTorch |
|---|---|---|---|
| one thread | 105 to 131 | 77 to 78 | 71 to 76 |
| four threads | 44 to 49 | 24.6 to 27.5 | 26.5 to 34 |

The image classifier: step 3.07 to 2.44 ms on four threads, 3.57 to 3.38
on one; batch inference on one thread 28.7 to 25.9. The same losses
(1.035351 on one, three and four threads; 0.005131863). Profile after,
one thread: `convTile` 16.5%, `tapTile` 14.7%, `gradTile9` 12.4%, the two
normalization passes 22% (with the SiLU), `gradTile3` 8.9%, `copyRows`
5.4%. Left: the gradient tiles reach about half of the FMA peak; Conv1d
and padding above kernel - 1 still unfold.

Tests: dev conformance `ml_,tensor,autodiff_tensor,learn,fused` and
release `ml_conv,ml_layers,ml_cnn,ml_transformer,fused` passed on the
merge with main; new checks in `ml_conv_direct` (strided, layer against
function) and `ml_layers_more` (four transposed convolutions; the fused
GroupNorm with SiLU equal to the two layers, gradients included). No
expected output re-recorded.

The port's model on main at 3e7b208 (before this entry's change), measured
by its lane: 5.88 s an update against PyTorch's 7.63 s, 14.02 s against
14.60 s; 1.56 GB against 3.29 GB, 2.12 GB against 4.81 GB.
## 22 December: stride-1 weight gradients in even bands

Profiles of the slowest models of the quiet-machine table, for whatever
lies outside the products, attention and the strided and transposed
convolutions (other agents hold those):

- `Simd.min`, `max`, `abs` and `Mask.select` on 16 lanes are no longer
  slow: since `Simd` members are always inlined, a 16-lane `max` over a
  list costs about what an add does (0.105 against 0.093 ns an element),
  `abs` and `select` 1.5 and 1.8 times as much, all as vector code. The
  note above saying they are 4 to 6 times slower is out of date.
  (Not always: see the softmax entry further down, where one `select`
  was compiled lane by lane.)
- Image model, layer by layer at four threads (best of 12, ms): the
  strided convolution 2.7 forward and 5.4 backward, the transposed one
  8.7 and 13.1, of 44 ms of layers; the three stride-1 convolutions 10,
  GroupNorm and SiLU about 5 together. The direct path for strides is
  what closes this model's gap.
- The strided convolution's weight and bias gradients differ with the
  number of carriers: its unfolded path splits the batch into parts that
  depend on the worker count and adds their gradients part by part. The
  image model's loss was 1.322285 on one carrier, 1.3222852 on two to
  four. The direct path for strides, merged meanwhile, fixes it: every
  layer of the image model now gives the same sums on 1, 3 and 4
  carriers.
- Sequence inference and the decoder's training: products and the
  parallel loop's scheduling, then softmax (6 to 7.5%) and page faults on
  fresh large buffers (about 7% in the kernel).

The one fix here: the weight gradient of a stride-1 convolution cut each
plane into bands of 1024 positions and a remainder, so a 32x32 plane
(1088 positions in padded rows) took a band of 1024 and one of 64, which
paid a call and 27 sums for four runs. Bands are now of equal length, at
most 2048. Weight gradient alone, alternating, ms:

| Convolution, batch 8 | Before | After |
|---|---|---|
| 64 to 64, 32x32, one thread | 7.22 | 5.98 |
| 64 to 64, 32x32, four threads | 2.06 to 3.06 | 1.94 to 2.02 |
| 32 to 3, 64x64, four threads | 0.49 to 0.50 | 0.35 to 0.40 |
| 64 to 64, 128x128, four threads | 30.8 to 38.2 | 28.4 to 36.9 |
| 128 to 128, 64x64, four threads | 26.9 to 27.3 | 24.8 to 25.5 |

Results do not depend on the carrier count (the bands follow the shapes
only); conformance `ml_`, `tensor`, `autodiff`, `cluster_mesh` pass with
their expected outputs unchanged.

## 22 December, evening: the quiet table again, after the direct strided convolutions

Same method as the morning table (five alternating runs per thread count,
nothing else running), at main 04b9d93b. Full table:
`bench/results/2026-12-22-evening-ai-suite-linux-x64.md` (and `.json`);
`bench/ai/run.py`'s suite: `bench/results/2026-12-22-evening-ai-cpu-linux-x64.*`
with its charts. Medians, ms, Dovy / PyTorch:

| Model | 4 threads | 1 thread |
|---|---|---|
| Perceptron, step | 1.03 / 1.49 | 2.15 / 2.81 |
| Convolutional classifier, step | 2.70 / 5.40 | 3.72 / 9.38 |
| Convolutional classifier, batch inference | 10.0 / 43.2 | 22.6 / 109 |
| Small transformer, step | 5.92 / 8.85 | 10.2 / 13.9 |
| Small transformer, batch inference | 3.89 / 3.58 | 8.51 / 7.51 |
| Image model, step | 31.2 / 31.5 | 74.0 / 78.5 |
| Sequence inference | 146 / 123 | 294 / 276 |
| Decoder training, step | 134 / 96 | 345 / 278 |
| GRU training, step | 28.8 / 39.0 | 38.8 / 42.2 |
| Larger transformer, step | 532 / 501 | 1767 / 1669 |

The image model went from 1.60 times PyTorch's time to level (1.42 to 0.94
on one thread). Still behind: the decoder's training (1.39), sequence
inference (1.07 to 1.19), the small transformer's batch inference (1.09 to
1.13), the larger transformer (1.06): products, the parallel loop's
scheduling and softmax, held by the other performance agent. Peak memory
stays 2 to 15 times below PyTorch's.

On the convolution kernels themselves (asked: the weight-gradient tiles at
about half of the fused multiply-add limit): `gradTile3` alone, its data in
the first-level cache, runs at 55 to 75 billion multiply-adds a second on
one thread for runs of 14 to 1024 vectors, which is the limit (about 67 at
this clock). On a whole 64-to-64 convolution of 32x32 images its weight
gradient reaches about 50 on one thread: the rest is the padded copies of
the input and the gradient and the second-level cache between channels, not
the tile, so a tile taking more filters per input load would save loads the
tile is not limited by. Removing a store and a load of every element from
GroupNorm's forward pass (computing `x - mean` again instead) gave the same
bits and no measurable time on [8, 32, 64, 64] (about 1 ms either way): not
kept.

## 22 December: large blocks come back without page faults

The lane porting a multi-task model reported about 7% of its time in
the kernel's page faults and memory accounting; the small decoder of
`bench/ai/seq/seq_train` took 300,000 page faults in ten steps (0.65 s
of system time). A block above 256 bytes comes from `malloc`, and on
glibc one above the mapping threshold (128 KiB at first) is its own
mapping: freed, it is unmapped, and the next tensor of that size faults
every page in again. The threshold adapts, but only up and one freed
block at a time, and a model's tensors come in many sizes; the runtime's
own list of kept blocks holds 8 MiB or an eighth of the peak.

Tried first, and dropped: keeping more blocks in the runtime's list (a
quarter or half of the peak, 256 slots). Fewer faults on the decoder
(300k to 176k, to 83k) but more on the image classifier and the larger
transformer, and a higher peak.

Kept: at the start of `dovy_rt_main`, on glibc, `mallopt` sets the
mapping threshold to 32 MiB (the most it takes) and the trim threshold
to 128 MiB, unless `GLIBC_TUNABLES` is set. Freed blocks then stay in
the heap, mapped, and are found again by size.

Not kept: a single arena (`M_ARENA_MAX` 1). It lowered the faults and
the peak a little more (the classifier 162 to 143 MB), but a program of
eight tasks making lists of 2 to 130 KiB at the same time went from
2.2 s to 7.7 s on four carriers: every allocation above the thread
cache took the one lock. With the two thresholds alone that program
runs in 2.0 s.

| page faults, thousands (peak MB) | before | after |
|---|---|---|
| decoder and GRU (`seq_train`, 10 steps) | 300 (254) | 63 (252) |
| image (GroupNorm, strided convolutions) | 35 (98) | 23 (97) |
| small transformer | 25 (39) | 10 (46) |
| perceptron | 32 (60) | 23 (72) |
| image classifier | 51 (157) | 40 (162) |
| larger transformer, 6 steps | 238 (837) | 211 (831) |

The price is in the second column of the small ones: 7 and 12 MB more
at the peak on the small transformer and the perceptron (their workers'
arenas keep what they freed).

| ms a step, minimum of alternated runs | before | after |
|---|---|---|
| decoder, four threads (first step, then the rest) | 139.3, 127.3 | 129.3, 104.3 |
| decoder, one thread | 385.9, 338.6 | 364.1, 306.4 |
| GRU, four threads | 25.0 | 24.8 |
| image, one thread | 79.1 | 77.2 |
| the others | within the noise | |

Tests: the whole dev conformance suite passed on the build kept. On the
build with the single arena one program (`seq_inferred`) failed once in
the full run with status 70; alone it passed 240 times under either
setting (one and four carriers) and it passed in the second full run.
Not explained: to watch.

## 22 December: the last panel of a product in narrower registers

The decoder of `bench/ai/seq/seq_train` is 104 wide: most of its
products have 104 columns, and the tile of the product is 32 columns
wide (two registers of 16), so the fourth panel summed 32 columns to
keep 8. `blocks` now sums the panel past the last full one in registers
of half or a quarter of the lanes when the columns left fit (16 or 8 of
32; 8 or 4 of 16): the same products in the same order, so the same
bits. Binary of the benchmark: 10.1 to 11.1 MB (the narrower tiles).

| ms a step, minimum of alternated runs | before | after | PyTorch, same hour |
|---|---|---|---|
| decoder, one thread | 303.4 | 292.0 | |
| decoder, one thread, plain runs | | 329.6, 348.9 | 334.9, 353.5 |
| decoder, four threads | 117.9 to 142.2 | 110.1 to 124.8 | 106.7, 123.3 |
| GRU, four threads | 30.4 | 27.2 | |
| larger transformer | 547.2 | 516.6 | |
| small transformer, perceptron | 6.4, 0.9 | 6.6, 0.9 | |

Losses unchanged to the last digit (7.4139304, 0.07982194, 3.0666866,
0.43997815). With the allocator's thresholds above, the decoder on one
thread is level with PyTorch on this machine; on four threads it is
about a tenth behind, where the main thread waits in the parallel loop.

Tests: dev conformance `tensor,ml_,autodiff_tensor,learn,fused,simd` and
release `tensor_matmul,tensor_product,ml_attention,ml_transformer,fused`
passed.

## 22 December: softmax rows and the embedding lookup

First, main at 23e4f68b (freed blocks kept mapped) on a machine that was
really quiet (ranges within a few percent), five alternating runs, ms,
Dovy / PyTorch:

| | 4 threads | 1 thread |
|---|---|---|
| Decoder training, step | 94.3 / 86.3 | 272 / 237 |
| Sequence model (`bench/ai/seq/seq.dovy`), step | 99.7 / 109 | 239 / 241 |
| Small transformer, batch inference | 2.51 / 2.42 | 6.88 / 6.84 |
| Small transformer, step | 5.00 / 7.84 | 9.47 / 12.9 |
| Larger transformer, step | 427 / 381 | 1445 / 1291 |

(`seq.dovy` times a training step; the tables above call it "sequence
inference", which is wrong.) Binaries of 04b9d93b and 23e4f68b run in turn
in the same hour: decoder 105 to 91 and 289 to 264, `seq` 110 to 99 and
254 to 241, small transformer's batch inference 2.92 to 2.31 and 7.36 to
6.65; the small transformer's step and the larger transformer unchanged.

Then the small transformer's batch inference on one thread: products 53%,
at about 62 billion multiply-adds a second, so near the limit; softmax
19%; GELU 12%; the embedding's `rows` 3.7%.

- **Softmax**, on 16 lanes (`softmaxRows16`). Rows are short: a causal row
  of 64 sees 1 to 64 elements. The time was mostly the exponential, 33
  vector operations a vector with its multiplies and adds apart and a
  third of them guarding against NaN and small values; it now has fused
  multiply-adds and two operations of guard. The part of a vector that ends a
  row is worked out as one vector under a mask, not an element at a time,
  and a row's sum and maximum are taken by halves. The last bits differ from
  before on AVX-512 builds only; 8-lane builds are untouched.
- **`Tensor.rows`** copies a row at a time instead of an element at a time.

One thread, ns a row:

| | Before | After |
|---|---|---|
| causal softmax, rows of 64 | 60 | 44 |
| softmax, rows of 64 | 63 | 51 |
| softmax, rows of 96 | 87 | 61 |
| softmax, rows of 160 | 130 | 87 |
| `rows`, 64 numbers | 50 | 19 |

Small transformer, batch inference, medians of five alternating runs: 6.50
to 6.05 on one thread, 2.29 to 2.12 on four; PyTorch in the same minutes
6.09 and 2.17, so level. `seq` stays within its noise.

Two findings for the compiler. `Simd.shuffle` with constant indices is
compiled a lane at a time through memory, so a reduction by halves written
with it costs as much as the lane-order `sum()` it replaces (here the halves
go through the output row instead). And `Mask.select` is still compiled lane
by lane in some loops: one in the exponential cost 11 of a causal row's 55
ns, while the same line in the loop beside it was one instruction.

Tests: new `run/tensor_softmax_rows` (rows of 1 to 100 against the
definition, NaN, infinities, masks, `rows`); conformance `ml_`, `tensor`,
`autodiff`, `cluster_mesh`, `learn`, `simd` in dev builds; ten of the
programs that use softmax built with `--cpu native`, same output on 1, 3
and 4 threads.

## 22 December: carriers stay awake between parallel loops

The decoder's step on four threads, with counters in `dovy_rt_parallel`
(not kept): 291 parallel loops and 5,092 parts a step; before about 105
of the loops the carriers were asleep, and waking them took the main
thread 4.6 ms a step (a lock and one system call each), after which it
ran the first parts alone and waited 10 to 20 ms a step for the parts
the late carriers still held. Two causes in `spin`:

- the burst (the millisecond in which carriers keep looking for work)
  started when a loop started: after a loop longer than that, the
  carriers were a 50 µs spin from sleep when it ended;
- a carrier's budget was counted from the start of its spin, parts of a
  loop included: a carrier that had run parts for longer than its budget
  stopped looking as soon as the loop ended.

Now a parallel loop sets the burst again as it ends, a spin counts from
the last part it ran, and in a burst it looks to the burst's end as it
is now, one burst's length from there at most (so that tasks started all
the time do not keep a carrier that gets none of them looking: the
server case the burst accounting was written for is unchanged). Loops
that find carriers asleep: 105 to about 20 a step; time waking them 4.6
to 0.7 ms.

| ms a step, four threads, minimum of alternated runs | before | after |
|---|---|---|
| decoder | 131.4 | 124.1 |
| decoder, with the counters (minimum, median of 6) | 102.9, 128.0 | 96.4, 122.6 |
| GRU | 29.0 | 28.0 |
| larger transformer | 562.6 | 508.8 |
| small transformer, perceptron, classifier, image | 6.4, 0.9, 2.3, 25.6 | 6.2, 0.9, 2.4, 24.8 |

Tried, not kept: four parts a carrier for a product instead of two
(`PARTS_EACH`): the same times. What is left of the wait is the end of
each loop, where the main thread has finished its parts and the others
have not: about half a part a loop.

Tests: the whole dev conformance suite passed (942 s). A program of
eight tasks allocating at once and the channel benchmark use no more
processor time than before.

## 22 December: the larger transformer, what was looked at and not kept

The larger transformer is the furthest behind (quiet machine: 1445 ms
against PyTorch's 1291 on one thread, 427 against 381 on four).

- Where the time goes, one thread: products 69% (the packed tile 52%,
  the unpacked one 8.5%, packing rows of `a` 6%, panels of `b` 3%),
  elementwise 5%, GELU 3.5%, softmax 3%. PyTorch's own profile of the
  same model: `mm` 65% and `bmm` 8%, so the same split: it is ahead by
  about the same tenth in the products and in the rest.
- The products of the model alone, one thread, against PyTorch's (ms):
  2048x512 @ 512x512 6.59 / 6.38; 2048x512 @ 512x2048 26.5 / 27.1;
  2048x2048 @ 2048x512 27.6 / 25.7; with `a` transposed (the weight
  gradients) 7.18 / 6.56, 30.5 / 25.9 and 31.4 / 26.6; the heads'
  batches 4.04 / 3.86 and 3.88 / 3.34. So level where `k` is 512, and
  7% to 18% behind where `k` is 2048 or the batch is of small products.
  By kind in the model: the forward products 22.1% of the step, the
  gradients for the left operand 22.2%, those for the right one 26.6%,
  where packing the rows of a transposed `a` takes 3.4% against 1.3%.
- Tried, not kept: fetching the next tile's lines of a transposed `a`
  while a tile's rows are packed (1%, inside the noise).
- Tried, not kept: huge pages for the heap (`madvise` as the heap grows
  with blocks of 64 KiB or more, or glibc's `hugetlb` tunable). Page
  faults 209,000 to 75,000 (to none with the tunable), 0.1 s less
  system time in a run of 9 s, no change in user time that could be
  told from the noise of this machine (7.9 to 8.9 s from run to run),
  and the same peak. A first step is faster (1911 to 1631 ms on one
  thread with the tunable); the later ones by 1% to 3% at most. Not
  worth a runtime that asks the system for huge pages behind the
  program's back; `GLIBC_TUNABLES=glibc.malloc.hugetlb=1` does it for
  who wants it (the runtime's own settings are then left alone, so add
  `glibc.malloc.mmap_threshold=33554432:glibc.malloc.trim_threshold=134217728`).
- The 128 MiB trim threshold is not what its page faults come from: with
  512 MiB or 2 GiB the same 210,000, which are the first touch of its
  peak of 820 MB.

Left for the products: `k` above 512 (eight blocks of `k`, each loading
and storing `c`), the pack of a transposed `a` (a tile's 256 steps are
256 lines 2 KiB apart), batches of small products.

## 22 December: a release build carries only the kernels it uses

A release build of `bench/ai/seq/seq_train.dovy` took 38 s (37.3 s of
them in LLVM, 130 s of CPU) for a program of 110 lines, and 11.1 MB.
The IR given to LLVM was 2.3 million lines, of which 1.9 million were
the matrix product's tiles: every tile for `f32`, `f64`, `f16` and
`bf16`, in each register width (the choice was a test of the element's
size at run time, so each type carried the tiles of the three sizes) and
for both the AVX-512 and the narrower layout, of which a build uses one.
LLVM cannot drop them: the choice is made by values it does not see
through, and in a build split into parts the functions are visible from
the other parts.

- The compiler: an `if` whose condition is known when an instance of a
  generic function is lowered (a literal, a comparison of size
  parameters and numbers, a constant the compiler computed such as
  `Target.cpuHas(..)`, the prelude's `__sameType`, and those joined by
  `and`, `or`, `not`) lowers only the branch taken, so what the other
  branch calls is never made an instance of. Both compilers
  (`crates/dovy_mir/src/lower.rs`, `compiler/src/lower/function.dovy`).
  No change to what a program means: such a condition has no effect of
  its own.
- The library: the products choose registers by `__sameType<T, f32>()`
  rather than by the size alone, and the callbacks of the parallel loop
  are one per element type, each naming only the layout of the CPU.

The same build: 22.7 s (22.1 s in LLVM, 74 s of CPU), 6.0 MB; the IR
for the tiles falls by more than half. What remains is the half
precision types, which a `Linear` reaches through its run-time
`precision`, and `f64`. The step times and losses are the same.

## 22 December: arrays of 32 MiB or more are found again

The lane porting a multi-task model measured 3.4 million page faults
per update on main bf49c2c2 (13 GB of pages first touched, for a peak
of 2.1 GB). Those turned out to be its own: the port lowered the mmap
threshold to 1 MiB and trimmed the heap after every update, an earlier
answer to fragmentation, which undid the runtime's settings. Looking
for them showed a gap that is the runtime's, though: 32 MiB is the most
glibc's `M_MMAP_THRESHOLD` takes, so a larger block is always mapped on
its own and unmapped when freed, and the runtime's kept blocks took
such a block only when it was a quarter or less of an eighth of the
peak, which a few large arrays never are.

Reproduced with three temporaries of 48 MiB made and freed 40 times
(`a + b`, `* a`, `- b` on 4096x3072 `f32`): 1.5 million faults, 3.5 s
of system time for 1.9 s of user time, 34.8 ms a round.

The runtime (`pool.rs`) now keeps freed blocks of 32 MiB or more apart,
by a rule that costs nothing at the peak: kept and live large blocks
together stay within the most the program has held live at once, plus
an eighth. A new block that finds none of its size makes the kept ones
give way, oldest first, and one that nothing asked for in ten seconds
goes back to the system the next time a block is kept or made.

The same program: 62,000 faults, 0.14 s of system time, 12.7 ms a round
(2.7 times faster), peak 242 MB before and after.

What the 22 s that remain are, from clang's own report on the program
as one module (36 s to optimize, 47 s to write machine code): the
optimizer's time is spread (InstCombine 16%, jump threading 10%, SROA
7%); in the back end, tail merging of blocks is 27%, instruction
selection 15%, the analysis of debug values 11%. Tail merging off
(`-enable-tail-merge=false`) makes the back end 47 s to 30 s and the
code 19% larger (2.80 to 3.33 MB); bounded to 50 predecessors, 43 s and
1% larger. Not taken: the size is what tail merging is for here (the
failure paths of checked code).

## 22 December: the allocator settings cost general programs memory; redone

Checking the language benchmarks (`bench/manifest.toml`, each at its
comparison size) against the same binaries with the allocator left
alone showed what the 32 MiB mapping threshold of this morning cost
programs that are not training loops: a block that would have been a
mapping, given back when freed and lengthened in place by `realloc`,
was now in the heap, where growing it copies it and the old one leaves
a hole. Peak, left alone and with the settings: `dot` 32 and 42 to 52
MB, `append` 35 and 47, `hashmap` 39 and 48, `sort` 55 and 65, `set` 75
and 91, `map` 96 and 108, `inventory` 160 and 183, `tasks` 350 and 483.

Redone so that neither kind of program pays (`sys::tune_allocator`,
`pool.rs`):

- The threshold is fixed at 1 MiB (glibc's own moves up to 32 MiB with
  what a program frees). A block of 1 MiB or more is a mapping, which
  goes back to the system when freed.
- Unless a loop wants it again: freed blocks of 1 MiB or more are kept
  in lists by size (eight for each power of two), within the most the
  program has held live at once plus an eighth. A new block that finds
  none of its size makes kept ones give way; a list idle for ten
  seconds is given back. This replaces the 32 slots for blocks of 32
  MiB or more.
- A block of 1 MiB or more that grows (`List.add`) moves to a mapping
  of its own, which `mremap` lengthens without copying (Linux; elsewhere
  as before).

Peak now against the allocator left alone: `dot` 34 / 32 MB, `append`
34 / 34, `hashmap` 41 / 40, `sort` 57 / 55, `set` 77 / 76, `map` 104 /
103, `inventory` 176 / 174, `tasks` 349 / 347, `knucleotide` 66 / 73;
the times are the same.

The training programs keep what the settings gave them (before is main
d32371bf; same machine, same minute):

| | page faults | peak MB | step ms |
|---|---|---|---|
| decoder, before | 63,000 | 251 | 132 to 166 |
| decoder, now | 80,000 | 254 | 141 to 151 |
| larger transformer, before | 211,000 | 827 | 873 |
| larger transformer, now | 207,000 | 801 | 794 |
| GRU, before | 11,700 | 50 | 43.2 |
| GRU, now | 11,200 | 48 | 43.1 |
| 48 MiB temporaries, before | 62,000 | 242 | 12.7 |
| 48 MiB temporaries, now | 62,000 | 242 | 14.1 |

Without the eighth above the peak the decoder took 454,000 faults and
200 ms a step: near the top of a step every freed temporary pushed out
the one kept before it.

## 22 December: Simd choices and shuffles as whole vectors

The two compiler findings of the softmax entry, fixed in both compilers.

- `Mask.select`, `min`, `max`, `abs` and the comparisons of `Simd` were
  lowered as a branch per lane, which LLVM joined back into vector code in
  some loops and not in others. The MIR has a new operation, `Select(num,
  cond, a, b)`, on scalars and vectors, and comparisons of whole vectors
  give a vector of 0 or 1 lanes; each member is now two or three whole-vector
  operations. LLVM, Cranelift, the interpreter, the GPU backends and the
  x64 and Arm64 generators of `dovyc` all have it.
- `v.shuffle([1, 0, ...])` with its lanes written as numbers is lowered as
  copies at fixed offsets instead of a call that reads them through computed
  addresses: one instruction (`vshuff64x2` for the halves of 16 lanes)
  instead of about 25 through memory. A computed order goes through the call
  as before.

`std/tensor` had stand-ins for these members on 16 lanes, written with bit
operations; they are gone (90 lines) and the 16-lane softmax uses `shuffle`
and `select`. Same values. One thread, best of many alternating runs while
a test used another core, so read the ratio, not the times:

| | Before | After |
|---|---|---|
| `exp`, 64 x 1024 (us) | 60.6 | 51.8 |
| `tanh` | 122.9 | 103.9 |
| exact GELU | 93.9 | 76.4 |
| softmax, rows of 1024 | 61.9 | 43.4 |
| softmax, rows of 160 (ns a row) | 186 | 149 |
| causal softmax, rows of 64 (ns a row) | 83 | 61 |

Tests: new `run/simd_choose` (NaN, both zeros, signed, unsigned and half
lanes, 2 to 32 lanes, written and computed shuffles), its expected output
taken from the compiler before the change; the whole dev conformance suite;
`selfhost_lower` and `selfhost_llvm`; every `simd` and `tensor` program
built by `dovyc` in dev and release.

`selfhost_mir`, on main before this change too, fails in
`the_dovy_compiler_moves_references_as_the_rust_compiler_does`: with
`DOVY_MIR_RAW=1` the unoptimized `saxpy` of `gpu_kernels.dovy` calls the
runtime (`Poll`) and is refused as a GPU kernel, and the test stops there, so
no program after it is compared. The 31 `simd`, `tensor`, `ml_conv`,
`ml_norm` and `parallel` programs after it were compared by hand: the same.

## 22 December (night): the AI suite at 38d61d29, on a slow host

`bench/results/2026-12-22-night-ai-suite-linux-x64.md` (and `.json`), and
`bench/ai/run.py`'s suite in `2026-12-22-night-ai-cpu-linux-x64.*`. The host
ran two to four times slower than in the evening, for PyTorch and for the evening's
own binaries too, so only the ratios inside the table count. The evening
binaries run in turn with the new ones on the same host, 4 threads, 3 runs:
decoder step 345 to 261 ms, small transformer batch inference 9.92 to
6.69 ms, the larger transformer, GRU and small transformer steps level or a
little better. That covers everything merged
since 04b9d93b, not only the Simd work.

Not ahead of PyTorch in this table: decoder training on one thread (1.17)
and the larger transformer (1.06 and 1.12), all with overlapping ranges.

`seq_train` release native build: 73 to 77 s, 6.2 MB (10.1 MB in the evening).

Choice taken: the charts in `assets/bench` stay those of the evening. Drawn
from this run they would show Dovy further ahead for a reason that may be the
host's. To redraw on a host at its usual speed.

Regression found, not fixed here: the convolutional classifier's batch
inference went from 24.7 to 44.8 ms on 4 threads and 53.4 to 92.9 on one
(medians of 5, same host, in turn) with c3f7de58 alone (mappings from 1 MiB,
`pool.rs`): 248 260 page faults a run against 32 410. Its training step is
unchanged. Inference outside a training loop seems to give its blocks back
on every batch; the fix belongs to the runtime's allocator.

## 22 December (night): the softmax's adjoint on 16 lanes

`softmaxBack16`: a row's last part of a vector is a whole vector (its last 16
elements, those already summed masked out), one fused chain for the sum,
summed by halves. One thread, ns a row, best (median) of 8 alternating runs:

| Row length | Before | After |
|---|---|---|
| 16 | 13.2 (13.3) | 7.5 (7.5) |
| 40 | 53.0 (53.4) | 18.9 (19.4) |
| 64 | 33.4 (49.5) | 29.8 (30.8) |
| 96 | 48.0 (59.2) | 46.9 (51.2) |
| 128 | 74.3 (105) | 71.1 (78.4) |
| 160 | 105 (177) | 131 (184) |

The gain is in short rows and rows with a tail. From 64 up, whole vectors,
memory decides and the difference is within the noise. The benchmark models
have rows of whole vectors and spend 0.8% to 2.6% there on one thread, so
no visible gain is expected on them. Two sums side by side gave nothing
more and were dropped.

Test: `tensor_softmax_rows` gains the adjoint for 12 lengths against `f64`;
its new lines are the output of the compiler before the change. Same output
built `--cpu native` on 1, 3 and 4 threads.

Looked at while there, not changed: the language benchmarks against C
on this machine (CPU seconds, best of 7; C's time over Dovy's): `dot`
1.04, `json` 1.05, `knucleotide` 1.03, `montecarlo` 1.11, `words` 0.98,
`nbody` 0.97, `simd-dot` 0.97, `fft` 0.94, `spectral-norm` 0.93, `logs`
0.90, `pipeline` 0.68. A program that prints one line starts in 1.2 ms
against C's 0.9. `pipeline` is fused into one loop without lists in
both; clang sees in the C text that `xs[i] * round + 1` is even only
when both factors are odd and skips the five even rounds whole, which
LLVM does not see through Dovy's overflow-checked multiplication.

## 22 December: kept blocks a loop takes again do not count against the peak

The worker lane measured batch inference of the convolutional
classifier at 24.7 to 44.8 ms after this morning's change (page faults
32,000 to 248,000); its training step was the same. A model run layer
by layer makes one large array after another and has few of them live
at once, so its peak is small and "kept and live within the peak" let
it keep almost none.

A list of kept blocks that a block was taken from in the last ten
seconds no longer counts against that bound: only the sizes nothing
asked for again do (a table that was outgrown). The kept blocks are
bounded in all by the peak and an eighth, so a program holds at most
twice its peak and an eighth.

`bench/ai/dovy/cnn.dovy` here, main and then with the change: batch
inference 21.1 and 9.9 ms, page faults 289,000 and 43,000, peak 139 and
156 MB. Decoder 81,500 and 65,400 faults, 256 and 260 MB; the larger
transformer 206,500 and 204,500, 801 MB both; step times inside the
noise. The language benchmarks keep the peak of the allocator left
alone (`hashmap` 41 / 40 MB, `sort` 57 / 55, `set` 77 / 76, `map` 104 /
103, `tasks` 348 / 349).

The release conformance suite in full was tried twice and given up: the
machine learning and cluster programs take two to three minutes each
in a release build on this machine, hours in all. Release subsets ran
(tensor, attention, transformer, layers, fused, generic).

## 22 December (night): fewer passes in cross-attention, column sums four rows at a time

`MultiHeadAttention.attendApply` and `scaledDotProductAttentionApply` made
separate passes over the scores for the scale, the causal mask and the
softmax, and one more for the scale in the adjoint. Without a mask of the
caller's they now use `scaledSoftmax(scale, causal)` and
`softmaxBackward(dweights, scale)`, as self-attention did. With a mask the
steps are unchanged.

A bias's gradient (`g.sum(0)`) adds four rows a pass, in the same order, so
with the same bits (checked on 7 shapes, 1, 3 and 4 threads). One thread, ns
an element, best of 9 alternating runs: 2304x104 0.70 to 0.67, 2304x700 0.36
to 0.22, 4096x1024 1.26 to 0.77, 1024x5000 1.11 to 0.81.

Decoder step, 9 alternating runs on a noisy host, ms, median (range):

| Threads | Before | After | PyTorch |
|---|---|---|---|
| 1 | 563 (471-772) | 544 (474-665) | 611 (445-733) |
| 4 | 241 (229-274) | 231 (208-288) | 283 (255-334) |

About 3% to 4%, within the noise of this host. The larger transformer does
not show it (7 runs; 4 threads 1059 to 1011, 1 thread 3008 to 3317, ranges
far wider than that).

New test `ml_attention_unmasked`: unmasked against the same mask given, in
output and gradients; its expected output is the previous compiler's.

## 22 December: failure handlers are a chain, not one per call

A release build of `tests/conformance/run/ml_functional.dovy` (175
lines) took 9 min 42 s, 99.8% of it in LLVM and almost all of that one
thread writing machine code for one function. Its `main` was 171,000
lines of IR before any optimization and 720,000 after, of which 22,000
were calls that release a reference and 4,300 that release a string.

The cause is in the lowering, in both compilers: a call that can fail
has a handler that releases everything owned at that point and raises
the failure again, and there was one such handler, written out in
full, for each different set of owned values. A function that makes n
values one after another had n handlers of 1, 2, .. n releases: its
code grew with the square of its length, and the back end's block
merging (27% of its time in the earlier measurement) is itself worse
than linear in the size of a function.

What is owned is a stack (the variables of the open scopes, then the
temporaries), so the handlers are now a chain: the handler of a stack
releases its top and goes on to the handler of the rest, shared with
every call made before; the handler of nothing raises the failure
again (`crates/dovy_mir/src/lower/unwind.rs`,
`compiler/src/lower/function.dovy`). The same releases run in the same
order when a call fails.

Release builds, main and then with the change (wall, this machine
while a test suite ran on it, so read the ratios):

| program | before | after | binary |
|---|---|---|---|
| `ml_functional.dovy` | 9 min 42 s | 24 s | 7.59 to 6.31 MB |
| `ml_layers_more.dovy` | 88 s | 45 s | 7.71 to 6.95 MB |
| `bench/ai/dovy/lm.dovy` | 46 s | 24 s | 6.44 to 6.09 MB |
| `bench/ai/seq/seq_train.dovy` | 45 s | 36 s | 5.41 to 5.09 MB |

## 22 December (night): the rows of a transposed `a`, packed four tiles at a time

The steps of a transposed `a` are a whole row apart (2 or 8 KiB), so their
lines fall in the same few sets of the caches: packed a tile at a time, a
line of 16 numbers gave 12 and was gone before the next tile read the rest.
`packTogether` packs four tiles in one pass with vector copies, fetching 8
steps ahead. The sums and their order are the same.

One thread, ms, best (median) of 9 alternating runs:

| Product | Before | After | PyTorch |
|---|---|---|---|
| (2048x2048).t @ 2048x512 | 44.5 (52.8) | 39.2 (43.9) | 39.0 (43.4) |
| (2048x512).t @ 2048x512 | 11.3 (13.5) | 10.3 (12.1) | 10.4 (11.2) |
| (2048x512).t @ 2048x2048 | 46.6 (52.2) | 44.8 (55.0) | 39.0 (47.9) |
| 2048x2048 @ 2048x512 | 38.6 (47.1) | 39.2 (44.8) | 35.1 (51.9) |
| 2048x512 @ 512x2048 | 40.6 (47.0) | 39.4 (44.1) | 33.8 (37.4) |
| 2048x512 @ 512x512 | 9.5 (10.6) | 9.3 (13.3) | 8.7 (13.0) |

The last three do not go through the new pack: their differences are noise.
On four threads (5 runs) the first one went from 17.7 to 11.8 ms at best,
the others are level within the noise.

The larger transformer, 7 alternating runs, ms, median (range): one thread
3612 (2830-3668) to 3480 (2816-3592), PyTorch 2937 (2764-3338); four threads
1124 (1054-1252) to 1085 (1011-1305), PyTorch 1158 (867-1365). A gain of
3% to 4% that the noise of this host covers; one thread stays about 18%
behind.

Tried on the same products, not kept, no gain:

- `KC` of 320 or 512 instead of 256, and of 384 or 512 with `PANELS_L2`
  halved; `PANELS_L2` halved alone (`KC` 384 alone was not built);
- the plain rows of `a` packed as turned squares of 4 by 4 (12 stores for
  48): the pack waits for `a`, not for its stores;
- fetching the next tile's plain rows while a tile goes along its panels;
- eight tiles a pass instead of four, and 16 or 32 steps ahead.

New test `tensor_product_transposed`: the same numbers as the operand copied
row by row first, for `f32`, `f64`, `Int`, `f16` and batches.

## 22 December (night): `k = 2048` products, two more tries; release build times

Not kept, one thread, against the same products as above:

- `KC` of 384 alone looked better in 8 runs on every product with `k` of
  2048; in 20 runs it is level (best 37.7 against 38.4, 39.1 against 39.6,
  39.0 against 38.2, 44.4 against 44.7 ms). On the larger transformer, the
  small one and the decoder, one and four threads, 11 alternating pairs each,
  it wins 34 of 66: nothing. `KC` stays 256.
- Never packing `a` (`PACK_A_PANELS` past any width): 57 against 40 ms, and
  115 against 41 when `a` is transposed.

So on one thread the plain products stay about 14% behind PyTorch's (best of
20: 38.4 against 33.7 for 2048x2048 @ 2048x512), and the cause is not found.
In the caches the tile is level or better (192x256 @ 256x512: 138 GFLOP/s
against 128), so it is in how the operands reach it.

Release builds, `--cpu native`, empty cache, in turn, 3 each, on the slow
host (c3f7de58, then 2679f141, which has the chained failure handlers):

| Program | Before, s | After, s | Size before | Size after |
|---|---|---|---|---|
| `seq/seq_train` | 63.6, 69.5, 73.1 | 34.1, 39.2, 40.8 | 6.46 MB | 5.97 MB |
| `dovy/lm` | 59.5, 65.3, 70.5 | 47.3, 51.8, 52.6 | 7.90 MB | 7.39 MB |

## 22 December: the check phase of a build, 30 to 40% shorter

With code generation cached, a dev build of a three-line program spent
177 of its 215 ms checking, and `dovy check` of an ML program took
0.87 s. A profile (callgrind) of the small one: 1.64 billion
instructions, of which

- half were passes that ask each file whether it mentions an annotation
  (`@When`, `@HttpClient`, `@Differentiable`, `@Fused`, ..) by writing
  the file's text again from its syntax tree, token by token, once per
  question. A `Parse` now keeps the text it was parsed from
  (`Parse::text`), and the passes read that;
- a tenth was `Hir::shareable` copying the whole type table for each
  capture of each closure. It answers without a copy when the type
  shows the answer (anything but a generic value or shared class);
- `inject::wire` walked every tree for calls to `wire`; it skips files
  that do not contain the word.

`dovy check`, best of 7, before and after:

| program | before | after |
|---|---|---|
| three lines | 167 ms | 97 ms |
| `ml_functional.dovy` | 871 ms | 578 ms |
| `bench/ai/seq/seq_train.dovy` | 868 ms | 601 ms |
| `autodiff_branch_calls.dovy` | 443 ms | 266 ms |
| `relations.dovy` | 634 ms | 437 ms |
| `websocket.dovy` | 503 ms | 332 ms |

What is left in an ML program's check (4.8 billion instructions): a
fifth is parsing, two thirds of that parsing std files a second time
after derivatives and kernels are written after their text
(`tensor.dovy` is parsed up to three times); the effects pass is 9%.
Not done here.

## 22 December: blocks of 2 MiB and more ask for large pages

Transparent huge pages are set to `madvise` on these hosts (the usual
Linux setting): memory gets 2 MiB pages only if it asks, and nothing
asked. `big_alloc` now calls `madvise(MADV_HUGEPAGE)` on the block it
takes from the system when the block is 2 MiB or more
(`crates/dovy_runtime/src/pool.rs`, `sys::advise_large`); a kept block
taken again keeps its pages. `DOVY_LARGE_PAGES=0` turns it off
(decision of 22 December in `spec/decisions.md`).

Same binary with and without, 7 interleaved runs each, CPU seconds
(user + system), median, and page faults; peak memory is equal in
every row:

| program | without | with | faults |
|---|---|---|---|
| 48 MiB temporaries | 2.48 | 2.36 | 61.6k to 3.0k |
| `dot` | 0.372 | 0.349 | equal |
| `append` | 0.149 | 0.136 | 11.8k to 2.9k |
| `set` | 0.566 | 0.547 | 23.2k to 10.0k |
| `map` | 0.699 | 0.676 | 28.1k to 22.4k |
| `sort` | 0.104 | 0.082 | 16.3k to 8.1k |
| `json` | 0.395 | 0.416 | 49.2k to 45.1k |

On the models the step times do not move outside the noise (decoder
135 to 140 ms either way, larger transformer 7.2 to 7.6 s for 10 steps
either way, cnn step 2.8 to 3.3 ms either way); their page faults fall
(larger transformer 205k to 93k, decoder 67k to 43k, cnn 43k to 18k).
The kept lists already spare them most first touches, so this is a
gain for programs that take large blocks fresh, and none for a training
loop. `json` is 5% the other way with nearly the same faults: noise as
far as I can tell, not chased.

## 22 December (night): where the larger transformer's one-thread gap is

Every operation of a step timed on both sides, own time only, one thread, 8
runs in shuffled order, medians, ms a step. Dovy: a build with a timer in
each `Tensor` operation (not committed); PyTorch: `torch.profiler` by input
shapes. The operations add up to the whole step on both sides, but each row
is a median of its own, so the rows do not sum exactly to the totals: 3198
before, 3095 now, PyTorch 2870 (the profiler's own cost included).

| Operation | Calls, Dovy / PyTorch | Dovy before, ms | Dovy now, ms | PyTorch, ms | Now minus PyTorch |
|---|---|---|---|---|---|
| 2048x2048 @ 2048x512 | 12 / 12 | 709 | 706 | 623 | +83 |
| heads: products | 24 / 24 | 359 | 321 | 254 | +66 |
| 2048x512 @ 512x2048 | 8 / 8 | 467 | 468 | 404 | +64 |
| 2048x512 @ 512x512 | 32 / 32 | 462 | 463 | 413 | +50 |
| 512x2048 @ 2048x2048 | 4 / 4 | 268 | 260 | 234 | +25 |
| 512x2048 @ 2048x512 | 16 / 16 | 258 | 252 | 233 | +19 |
| geluBackward | 4 / 4 | 61 | 59 | 45 | +14 |
| optimizer | 216 / 299 | 87 | 91 | 87 | +4 |
| sum, mean | 284 / 85 | 56 | 59 | 60 | -1 |
| gelu | 4 / 4 | 33 | 33 | 35 | -1 |
| softmax | 10 / 15 | 54 | 55 | 57 | -2 |
| copies (heads merged, views) | 83 / 313 | 31 | 32 | 50 | -18 |
| attention scores: scale, mask | 12 / 12 | 57 | 60 | 80 | -20 |
| elementwise + - * / | 337 / 337 | 221 | 229 | 253 | -24 |
| other | 204 / 2759 | 4 | 4 | 54 | -50 |

All of the gap is in the products; elementwise work, masks, copies and what
PyTorch's autograd costs ("other") give some 110 ms back.

"Before" to "now": a transposed left operand is packed from 2 panels on,
not 12 (`PACK_T_PANELS`), since the pack of four tiles at a time is cheap
and reading such an operand where it is misses the caches for every panel.
The heads' products alone, one thread, best of 24 shuffled rounds and the
median of the ratios within a round: `w.t @ g` (256x256 by 64) 11.2 to
8.3 ms, 0.71 (PyTorch 7.6); `q.t @ w` (64x256 by 256) 10.9 to 10.0, 0.86
(PyTorch 7.3). Shapes the change does not reach read 0.87 to 1.00 in the same
rounds, so only the first is certain.

Not kept: packing `b` for fewer rows of `a` (`DIRECT_ROWS` 128 or 32): noise.

Left: a product with `k` of 2048 takes about 59 ms in the model and 38 to 43
alone, where the operands are warm; to measure again with 2 MiB pages.

A note on method: always running the same binary first after PyTorch made it
look 10% to 20% slower. Earlier tables tonight ran in a fixed order, so
differences of that size in them are not proof of anything.
## 22 December: what a release build of an `f32` model still carries (not changed)

After the handler fix, `bench/ai/seq/seq_train.dovy` is 757,000 lines of
IR. By the element type in the kernels' names: `f16` and `bf16`
products, tiles and folds are 260,000 lines (34%) and `f64` ones 75,000
(10%), in a program that only ever multiplies `f32`. The half types are
reachable because mixed precision is a field read when a layer runs:
`ml.product(a, b, precision)` matches on `Precision`, and
`Layer.autocast`, which sets it, is in every layer's method table
whether or not the program calls it. The `f32` tiles of 4 and 8 lanes
beside those of 16 are the edges of a 16-lane product, wanted.

Dropping the half kernels from programs that never ask for them needs
the compiler to leave out methods no reachable code calls by name (and
the half product reached only from `autocast`), in both compilers. It
would take about a third off an ML program's release build (18 s here)
and its binary (5.9 MB). Not started: it changes no step time.

## 22 December: products of a small batch (few rows, or few steps)

The lane porting a multi-task model measured its image, audio and video
steps at 1.5 to 3 times PyTorch's time, with one busy thread in 42 of 45
samples and `gemm`/`gemmRows` under `Tape.backward` on top. Reproduced
with `bench/ai/matmul/small_batch.dovy` (`small_batch.py` is the PyTorch
side, not run here: this container has no PyTorch):

- `packs(m, k, n)` sent a product to the tiles only from 12 rows and 8
  steps of `k`. Below that it went to `gemm`, the first kernel written:
  8 lanes, `b` copied whole one element at a time, shared out by rows
  only (`m / 16` parts). So `g @ w` with a batch of 2 to 11 (the input
  gradient of every linear layer) ran at 0.7 to 3 thousand million
  multiply-adds a second on one thread whatever the machine, and
  `x.t @ g` with `k` below 8 (the weight's gradient from a batch under
  8) the same.
- A transposed `b` with few rows (`x @ w.t`, a layer's forward pass)
  goes to the dot products, which shared out rows (16 at least) and
  blocks of `k`, never columns: one thread for any batch under 32.

Changed in `std/tensor/tensor.dovy`:

- `packs` asks only for 16 columns and 65,536 multiply-adds: few rows
  and few steps go to the tiles, which take any number of both (an edge
  tile reads its last row again) and share a product with few rows out
  by columns (`PART_COLUMNS`);
- `directB`: with 12 rows or fewer, `b` is read where it is whatever
  its size. Packing 64 MiB to go over it once cost more than the
  product;
- `dotProducts` shares out columns, in bands of whole blocks of 12 (the
  3 and 4 columns `dotBlock` takes at a time, so each sum is the same
  in any number of bands), when rows and blocks of `k` give one part.

`--cpu native`, best time in ms, one thread (best of 3 runs of the
program in turn) and four threads:

| product | 1 thread before | after | 4 threads before | after |
|---|---|---|---|---|
| `[2, 4096] @ [4096, 4096]` | 54.3 | 10.1 | 76.0 | 3.37 |
| `[8, 4096] @ [4096, 4096]` | 41.0 | 8.64 | 44.2 | 2.27 |
| `[8, 1024] @ [1024, 1024]` | 1.14 | 0.243 | 2.05 | 0.073 |
| `[8, 256] @ [256, 256]` | 0.080 | 0.012 | 0.154 | 0.012 |
| `[8, 512] @ [512, 4096]` | 3.82 | 0.591 | 6.42 | 0.237 |
| `[8, 4096] @ [4096, 512]` | 2.83 | 0.536 | 2.83 | 0.146 |
| `[2, 4096] @ [4096, 4096].t` | 6.6 | same road | 10.1 | 2.20 |
| `[8, 4096] @ [4096, 4096].t` | 9.56 | same road | 12.0 | 2.57 |
| `[8, 1024] @ [1024, 1024].t` | 0.49 | same road | 0.709 | 0.128 |
| `[4096, 2] @ [2, 4096]` | 21.0 | 3.71 | 13.5 | 1.54 |
| `[4096, 7] @ [7, 4096]` | 27.1 | 3.67 | 15.3 | 1.49 |
| `[1024, 4] @ [4, 1024]` | 1.21 | 0.179 | 0.952 | 0.102 |
| `[256, 2] @ [2, 256]` | 0.059 | 0.008 | 0.136 | 0.011 |
| `[4096, 2] @ [2, 512]` | 1.91 | 0.319 | 1.03 | 0.116 |

A whole training step (forward, backward, Adam) of three linear layers
4096 wide with GELU between, four threads, while the conformance suite
ran beside it: batch 2, 290 ms before and 67 after; batch 8, 213 and
85; batch 16 (not reached by the change), 88 and 88. What is left at
batch 2 is mostly Adam going over 35 million weights.

Shapes the change does not reach (12 rows and more with 8 steps and
more) read the same in runs taken in turn; the first run of a quiet
machine was 20 to 30% faster than any later one for either binary, so a
single before-then-after pass misleads here.

New test `tensor_product_small_batch`: 102 products with few rows or
few steps, operands in place and transposed, equal to a plain triple
loop exactly (whole-number elements).

Left: the dot products themselves run 8 lanes; a transposed `b` with
few rows could be packed by the parts that share it instead.

## 22 December: broadcasting over three axes and more, on every thread

`Tensor.combine` (`+ - * /` of two tensors) sent large `f32` operands to
the parallel loop only when their shapes merged into rows of one matrix
(a bias on every row, a column scaled). Any other layout walked an
odometer on one thread: an axis of 1 in the middle (`[B, T, H] *
[B, 1, H]`, a gate or a mask over time), the first and last axes of 1
together, a view whose axes are not in the order of its elements. A GRU
cell's pullback in the port's model spends its time there.

Now, for 65,536 elements and more with runs of 8 and more, where each
run starts is written to a table first and the runs go to the parallel
loop (`tableInto`); the result buffer of the one-thread path is no
longer allocated when it is not used (that alone was worth 20% on one
thread: 16 MiB taken and given back for nothing).

`--cpu native`, `x * y`, best of 20, ms:

| shapes | 4 threads before | after | 1 thread before | after |
|---|---|---|---|---|
| `[64,128,512] * [64,1,512]` | 1.46 | 0.44 | 1.6 | 1.4 |
| `[64,128,512] * [1,128,1]` | 1.39 | 0.44 | 1.6 | 1.4 |
| `[64,128,8,64] * [64,1,8,1]` | 3.51 | 1.45 | 3.5 | 2.2 |
| `[64,128,512] * ` a transposed view | 2.65 | 0.85 | 2.5 | 2.2 |
| `[2,64,3,64,64] * [1,64,1,1,1]` | 0.65 | 0.14 | 0.49 | 0.46 |
| `[2,64,3,64,64] * [2,1,3,1,64]` | 1.85 | 0.40 | 1.28 | 0.71 |

New test `tensor_broadcast_shared`. Left: runs shorter than 8 (a last
axis of 2 to 7) still go one at a time; the table is built by the
odometer, 20 ns a run.

## 22 December: `stft` with a frame length that is not a power of two

`std/audio/stft.dovy` sent any `nFft` that is not a power of two (400,
the usual length for speech, and `melSpectrogram`'s default) to a direct
sum that worked out a cosine and a sine for every term: 160,000 pairs a
frame. Ten seconds of sound at 16 kHz (1001 frames):

| | before | after, 4 threads | after, 1 thread |
|---|---|---|---|
| `stft(nFft = 400, hop = 160)` | 5826 ms | 52 | 143 |
| `istft` of it | 4494 ms | 86 | 249 |
| `melSpectrogram(mels = 80)` | 4675 ms | 52 | 139 |
| `stft(nFft = 512, hop = 128)` | 18 ms | 7 | 17 |

The sines and cosines of a length are a table made once a call
(`turns`), a real frame's transform stops at the bins asked for and
skips the imaginary input it does not have, and frames are transformed
in bands, a task each. Every sum adds the same terms in the same order:
the spectrum is the same to the last bit (the sums printed by the
benchmark are equal). Left: 400 is still 7 times a power of two's
time; a chirp transform would bring it to 3 or 4.

New test `audio_stft_any_length`.

## 22 December: release-mode suite, and a bound on kept memory

`release_builds_run_as_specified` ran whole for the first time, in three
shards at a741a30b7: all pass (1483, 1544 and 1875 s).

The lane porting a multi-task model compared today's runtime with the
older one on its model, runs in turn: 1.14 to 1.33 times faster, peak
memory 1.4 to 1.5 times higher (3.0 to 4.7 GB), from freed large blocks
kept for reuse; its release build takes 302 s where it took 1650. No
benchmark of this repository shows the memory (their peaks are the
same with or without the kept blocks), so the default is unchanged and
the bound is a setting: `DOVY_KEEP_PERCENT=n` holds live and kept large
blocks together within `n` percent of the peak of live ones (unset:
213). A program of blocks of 1 to 32 MiB of changing sizes: peak 290 MB
unset, 270 at 150, 249 at 125. The default follows from that lane's
measurements at 150, 125 and 100.

## 22 December: the check phase, parsing

Where `dovy check bench/ai/seq/seq_train.dovy` parses, before (one core, slow
host, mean of 5): the 43 files of the program and `std` 191 ms, the prelude
74 ms, files parsed again for their generated text 33 ms, members written for
types 11 ms. `tensor.dovy` is parsed once here, not two or three times: the
reparse was a tenth of the parsing, the first parse nine tenths.

- A token's text is borrowed from the source; each was a string of its own.
- Files are parsed on as many threads as the machine runs, the prelude among
  them (`parse_all`, `parse_files`); under 32 KiB in all, on one.
- Text generated for a file (derivatives, kernels, clients, repositories)
  no longer parses the file again: `Parse::edited` keeps the trees of the
  declarations that did not change, parses the edited ones and the new text,
  and joins them. A part that does not stand alone (an error, an import, blanks that
  meet) makes it parse the whole, as before. A debug build asserts that the
  tree is the one a full parse gives.

Instructions (callgrind, all threads):

| Program | Before | Borrowed text, threads | And `edited` |
|---|---|---|---|
| `seq/seq_train` | 4.807 G | 4.592 G | 4.494 G (-6.5%) |
| `large/large` | 4.709 G | 4.484 G | 4.387 G (-6.8%) |

Wall time on four cores, 20 shuffled rounds, median of the ratios within a
round: 0.93 and 0.82 (medians 1158 to 1040 ms, 1299 to 1089 ms; a noisy
host). In an earlier 20 rounds with the first two only: 0.87 and 0.89, and
`json.dovy`, which imports little, 1.00.

Checked: the debug assertion on the 71 programs of the repository that
generate code; the same output as before, positions included, on those and
the programs of `tests/conformance/errors`.
## 22 December: small products go to the tiles (attention over short sequences)

Measured against NumPy on OpenBLAS in this container (PyTorch's CPU
wheel cannot be fetched here), products of 4 to 128 on a side, alone
and in stacks of 256: anything under 65,536 multiply-adds, and any
right operand under 16 columns, went to `gemm`, the first kernel (lanes
of 8, `b` copied an element at a time), and ran 5 to 46 times slower
than OpenBLAS. A model 64 wide with 4 heads over 24 or 32 tokens is
made of such products: `[b, 4, 32, 16] @ [b, 4, 16, 32]`.

`packs` now sends every product of 2048 multiply-adds or more to the
tiles, whatever its columns (`PACK_WORK`; 8 by 8 by 8 stays in `gemm`,
where it is as fast). `--cpu native`, microseconds, stacks of 256
unless one product is named:

| product | 4 threads before | after | OpenBLAS | 1 thread before | after | OpenBLAS |
|---|---|---|---|---|---|---|
| `[16,16] @ [16,16]` | 862 | 45 | 34 | 615 | 91 | 33 |
| `[32,16] @ [16,32]` | 2153 | 55 | 100 | 1441 | 192 | 98 |
| `[32,32] @ [32,16]` | 1956 | 60 | 113 | 2038 | 181 | 103 |
| `[32,32] @ [32,32]` | 2590 | 97 | 155 | 2532 | 232 | 190 |
| `[3,64] @ [64,64]` | 1752 | 93 | 179 | 1752 | 424 | 213 |
| `[64,64] @ [64,3]` | 8661 | 149 | 224 | 8629 | 780 | 258 |
| `[10,100] @ [100,10]` | 1964 | 78 | 128 | 1908 | 377 | 140 |
| one `[32,32] @ [32,32]` | 9.5 | 1.8 | 1.1 | 9.5 | 1.0 | 1.4 |
| one `[64,64] @ [64,3]` | 31.3 | 2.7 | 1.3 | 31.3 | 3.7 | 1.3 |
| `[64,64] @ [64,64]` (not reached) | 478 | 446 | 1144 | 1543 | 1551 | 1332 |

A training step of `bench/ai/seq/seq_train.dovy` with its constants
set to a short model (64 wide, 4 heads, 4 layers, 24 tokens, batch
64), median of 12, same loss: decoder 118 to 135 ms before, 46 to 60
after on four threads; 115 to 167 before, 69 to 70 after on one. The
same shapes against OpenBLAS at the model's larger sizes (`[2048, 64] @
[64, 32768]` and its three gradients, heads over 128 tokens): Dovy is
between 0.3 and 1.5 times OpenBLAS's time, faster on most.

Left: on one thread a stack of small products costs 0.4 to 0.7
microseconds a product over the arithmetic (OpenBLAS: 0.13); a product
under 2048 multiply-adds is 5 times OpenBLAS's time (0.2 to 0.4
microseconds each); a transposed `b` of a few rows or columns in a
stack (the dot products) is 2 to 3 times OpenBLAS's time on one
thread; the short model's step is hardly faster on four threads than
on one.

## 22 December: a profile of the tensor operations

`DOVY_TENSOR_PROFILE=1` (or a path) makes a program that uses `tensor` or
`ml` write what each operation took, by kind and shape, with the parts its
loops shared out and the multiply-adds a second (`docs/18-performance.md`;
`crates/dovy_runtime/src/profile.rs`). Without it an operation looks at one
flag: 12 shuffled rounds of the small transformer, the decoder and the GRU
on one and four threads, median of the ratios to a build without it, 0.88 to
0.97, noise. Such a program is 0.17 to 0.18 MB larger (2.5% to 2.8%).

Not timed on their own: general convolutions (their products are), group and
batch norm, `fill`; they are in the difference the first line shows.

First finds, `seq_train`, 10 steps, four threads, slow host:

- GRU: 45% of the time is outside tensor operations; inside, products of 24
  rows run at 14 GMAC/s on one thread, and some 55,000 operations on 2496
  elements take 2 to 6 us each.
- Decoder: the bias gradients (sums of 2304x104 and 6240x104 by columns) run
  on one thread, 6.2% of the tensor time: columns are shared out from 256 on
  only. Weight gradients (`a.t @ b`) run at 25 to 45 GMAC/s, the forward
  products of the same sizes at 56 to 85.

Looked at and dropped: rows of `b` a power of two apart falling on the same
sets of the first cache. One thread, `a` of 2048 rows, best of 12 shuffled
runs of 20, ps a multiply-add, Dovy / PyTorch: `b` of 2048x504 18.7 / 17.0,
x512 17.8 / 15.9, x520 18.4 / 16.7, x528 18.1 / 16.1; `b` of 512x2040
18.3 / 15.9, x2048 17.8 / 15.7, x2056 18.5 / 15.8, x2080 18.3 / 15.7. The
power of two is Dovy's cheapest of each four, not its dearest: with 2048 rows of
`a`, `b` is packed, not read where it is.
## 22 December: small tensors (a recurrent cell's operations) and a handful of rows

The tensor profiler (`DOVY_TENSOR_PROFILE=1`, the helper lane's) on the
GRU of `seq_train`: tens of thousands of operations on 2496 elements at
2 to 6 microseconds each, where the arithmetic is 0.2. The lane porting
a multi-task model reports the same shape of cost: a batch of 2 through
GRU cells, every product with 2 rows.

Per operation on a `[24, 104]` of `f32` (`--cpu native`, nanoseconds,
and instructions counted by callgrind on an AVX2 build):

| operation | before | after | instructions before | after |
|---|---|---|---|---|
| `a * b` (same shape) | 890 | 650 | 15,900 | 5,300 |
| `a + bias` (`[104]`) | 3500 | 880 | 13,800 | 8,000 |
| `a * column` (`[24, 1]`) | 3000 | 950 | | |
| `a * number` | 880 | 470 | 17,900 | 4,900 |
| `slice + b` (a view of `[24, 312]`) | 3400 | 1000 | 11,900 | 8,900 |
| `a.sum(0)` | 2000 | 600 | 22,200 | 6,700 |

What changed in `std/tensor/tensor.dovy`:

- `combine`: matrices and vectors of `f32` whose rows both sides walk
  or one side stays in go straight to the rows (`spreadInto`), with
  none of the lists the general broadcast works out (`broadcast`,
  `expandedSteps` twice, `merged`, an odometer); `spreadInto` with one
  part takes no plan;
- `lanewise`, `addRun`, `withScalar` and sums along an axis of `f32`
  check their lists once and work at addresses (`combineAt`); the
  lists' own `Simd.load` and `store` check every vector, about 40
  instructions a step where the arithmetic is 4;
- `combineAt` has a loop for each operator (the operator was chosen
  for every vector) and a step of 8 lanes before the last elements.

A handful of rows (`fewRows`): a product of 4 rows or fewer by a `b`
whose rows are runs summed 12 rows of a tile for its 2. It now takes
its rows two at a time over runs of 64 and 16 columns, `b` read where
it is in blocks of `k` that stay in the second cache, columns shared
out from 524,288 multiply-adds; the sums are those of a tile (in the
order of `p`). Microseconds, against NumPy on OpenBLAS:

| product | 4 threads before | after | OpenBLAS | 1 thread before | after | OpenBLAS |
|---|---|---|---|---|---|---|
| `[2, 563] @ [563, 1689]` | 241 | 42 | 96 | 633 | 160 | 267 |
| `[2, 1689] @ [1689, 563]` | 275 | 97 | 92 | 487 | 175 | 290 |
| `[2, 256] @ [256, 768]` | 32 | 9 | 12 | 32 | 9 | 12 |
| `[2, 563].t`-side `a.t @ b` | 236 | 51 | 93 | 591 | 145 | 283 |

Runs of 192 columns in one vector were five times slower than runs of
64: such a vector does not stay in registers.

The GRU step of `seq_train` (24 by 104, 160 steps) does not move (34
to 38 ms either way on this host): its time is in the products of 24
rows, already at OpenBLAS's speed, and in what is outside the tensor
operations (45% by the profiler). The short model's GRU (64 wide, 24
steps): 9.8 to 10.4 ms before, 6.7 to 8.9 after.

Left: `tanh` on 2496 elements takes 3.4 microseconds (22 ns for 16
lanes); a transposed `b` with 2 rows (`x @ w.t`, a layer's forward at
batch 2) is 2.4 times OpenBLAS's time on four threads; every operation
still allocates its result, its shape and its steps (about 0.4
microseconds).

## 22 December: a recurrent step's gates in one pass

After the entry above, the profile of the GRU of `seq_train` still
showed, for each of its 160 steps, 6 copies of gates (columns of
`[24, 312]`), 17 element-wise results on the way forward and about 20
on the way back, and `h @ W_hh.t` packing the same transposed weights
again at every step.

- `gruGates` and `gruGatesBackward`, `lstmGates` and
  `lstmGatesBackward` (`std/tensor`): the gates of a step from the two
  parts of its products, and the way back, each in one pass over the
  rows, with the vector `tanh` the tensors use. Element for element the
  results of the formulas written with tensors
  (`tests/conformance/run/tensor_gru_gates`), so `ml_recurrent` prints
  what it printed. `GRUCell`, `LSTMCell`, `GRU` and `LSTM` go through
  them.
- A sequence lays `W_hh` out transposed once (`contiguous()`), and its
  steps' products read it where it is: 43 to 29 microseconds a product
  in the profile.
- The last units of a row, fewer than a vector, take the vector that
  ends the row (104 units: 6 vectors and 1, not 6 and 8 units each
  through a vector of their own).

`[24, 160, 104]` forward and back, best of 12, milliseconds (the host
is noisy: three rounds, interleaved):

| | before | after |
|---|---|---|
| GRU, 4 threads | 27.7 to 31.6 | 23.5 to 27.8 |
| GRU, 1 thread | 37.7 | 23.0 |
| LSTM, 4 threads | 35.1 to 48.1 | 24.4 to 26.0 |
| LSTM, 1 thread | 46.3 | 40.2 |
| GRU step of `seq_train` | 31.7 to 38.6 | 23.4 to 27.2 |

Same sums of the outputs and gradients, same loss.

What a GRU step costs now, by the profiler (per training step of 160
steps, 22 ms in tensor operations): the two products of 24 rows 9.2 ms
(27 GMAC/s where the same product alone runs at 40: their operands and
results come from memory the step has not touched for 160 steps), the
gates 2.6 ms and their way back 2.7 ms (4 microseconds alone, 17 in
the step, for the same reason), the three products over the whole
sequence 5.5 ms.

Left: each step's results live until the way back, 25 MB a training
step that goes round the second cache; the gates could keep 4 of the 7
blocks they keep. `tanh` has a division in it (22 ns for 16 lanes).

## 22 December: two rows by transposed weights

`x @ w.t` with 2 or 3 rows of `x` (a layer's forward at a batch of 2,
weights `[out, in]` as PyTorch keeps them) went a row at a time
(`dot1x4`): `w` was read once for each row, and again for each run of
512 steps of `k`. `dot2x4` takes a pair of rows along 4 columns of `b`
for all the runs before moving on, each sum the one `dot1x4` made (the
same bits, compared on 40 shapes at 1 and 4 threads); with the columns
shared out from 1,048,576 multiply-adds (entry above):

| `a @ b.t` | 4 threads before | after | OpenBLAS | 1 thread before | after | OpenBLAS |
|---|---|---|---|---|---|---|
| `[2, 563]` by `[1689, 563]` | 342 to 394 | 75 to 77 | 129 | 332 | 301 | 401 |
| `[2, 1689]` by `[563, 1689]` | 261 to 294 | 61 to 67 | 126 | 251 | 167 | 400 |
| `[2, 256]` by `[768, 256]` | 36 to 39 | 20 to 34 | 84 | 34 | 26 | 79 |

On one thread the first shape is bound by memory: 3.8 MB of weights in
0.3 ms.

## 22 December: weights that come from far

The port's profile (`DOVY_TENSOR_PROFILE=1`, its speech task at a batch
of 2) has `[2, 512] @ w.t` with `w` of `[512, 512]` at 0.24 ms a call,
2.1 GMAC/s, where the same product alone takes 0.03 ms: a model's
weights are not in the caches when their layer's turn comes. A loop
over 96 weights of 1 MiB shows it here (microseconds a product):

| | before | pair of rows (entry above) | shared out | OpenBLAS |
|---|---|---|---|---|
| `x @ w.t`, 4 threads | 237 | 130 to 145 | 65 to 74 | 121 |
| `x @ w`, 4 threads | 127 | 78 to 113 | 63 to 81 | 117 |

One megabyte comes from the third cache in 0.1 ms on one core,
whatever the kernel; four cores each bring their share. So a `b` of 1
MiB or more (`DOT_FAR`, `FEW_FAR`) has its columns shared out even when
the sums are few. The cost is on a `b` of exactly that size that is in
the cache: `[2, 512] @ [512, 512]` alone goes from 11 to 18
microseconds (two tasks); the transposed one stays at 30. Sums are the
same bits at 1, 2, 3 and 4 threads (50 shapes compared with the build
before).

Left: the transposed product in the cache, 17 GMAC/s: a multiply and
an add of 8 lanes for each row (no fused multiply-add, so that the
sums are those of every processor); two rows side by side in a
register of 16 would halve it.

## 22 December: column sums (a bias's gradient) on every thread

The first find of the tensor profile. A sum along the rows split its
columns over the threads from 256 on only; with fewer it ran on one, through
a path that added one row a call. Now from 33 columns on, when the sum is
large (65,536 numbers), they go in runs of 32, and on one thread rows are added
four a pass. Each column still adds its numbers from the first row to the
last: the same bits (checked on 12 shapes, 1, 3 and 4 threads).

`x.sum(0)`, us, best of 8 to 15 shuffled runs of 300:

| Shape | Before | Now, 1 thread | Now, 4 threads |
|---|---|---|---|
| 2304x104 | 166 | 36 | 15 |
| 6240x104 | 450 | 168 | 58 |
| 1000x64 | 40 | 4.2 | (one thread) |
| 1000x100 | 61 | 13 | 5.7 |
| 2304x255 | 298 | 128 | 54 |
| 700x40 | 39 | 4.4 | (one thread) |
| 2304x416 | 167, 43 on 4 | level | level |

"Before" is one thread, whatever `DOVY_THREADS`, but for the last row. In
the decoder's profile (four threads) the sums of 2304x104 take 0.05 to 0.06 ms
a call for 0.30, those of 6240x104 0.15 to 0.20 for 0.80: together about 1.5%
of the tensor time instead of 6.2%.

New test `tensor_column_sums`: each column against a plain loop, exactly.
## 22 December: small products (attention's) and dot products at addresses

Stacks of small products, the shapes of attention over short sequences
and of a decoder that writes one token at a time, against NumPy on
OpenBLAS (microseconds for the whole stack, one thread; `b.t` is a
transposed view, as in `q @ k.transposed(-1, -2)`):

| stack | before | after | OpenBLAS |
|---|---|---|---|
| 192 of `[6, 64] @ [64, 6]` | 219 | 71 | 48 |
| 192 of `[6, 64] @ b.t` | 140 | 67 | 30 |
| 192 of `[6, 6] @ [6, 64]` | 120 | 34 | 23 |
| 192 of `[10, 64] @ [64, 40]` | 286 | 235 | 242 |
| 192 of `[10, 64] @ b.t` | 1154 | 487 | 276 |
| 16 of `[8, 64] @ b.t`, 314 columns | 308 | 215 | 206 |
| 16 of `[1, 64] @ b.t`, 314 columns | 59 | 39 | 21 |

Two changes in `std/tensor/tensor.dovy`:

- `smallProductAt`: a product of `f32` of at most 262,144 multiply-adds
  whose `b` has its rows as runs and stays in the first cache is summed
  four rows at a time in registers, `b` read where it is, the columns
  by registers of 16, 8, 4, 2 and 1 lanes so that nothing is copied or
  padded. It took the tiles' road before: a plan, a buffer from the
  pool, a copy of the last tile, 7,800 instructions for a product of
  2,304 multiply-adds. Each element is summed in the order of `p` as a
  tile sums it: the same bits.
- `dots32`: the dot products of `f32` (a transposed `b` with few rows
  or few columns) at addresses. `dotBlock` wrote each part to a list of
  its own, added to `c` after, through checked indexing (`addDot` alone
  was a fifth of the instructions); the sums now go where they belong,
  12 columns at a time for every run of `k`, shared out by columns or
  by rows with tasks that write in place. The multiply-adds are fused
  where the processor has it, as the tiles' are: a build for the
  baseline processor gives the bits it gave (70 shapes compared, 1, 2
  and 4 threads), a `--cpu native` one rounds each product once.

Tried and dropped: copying a transposed `b` so that small products
with it go the first road too (384 elements copied one by one cost as
much as the product), and working such a product out on its side.

Left: a dot product pays as much for adding its 8 lanes up as for its
64 steps (two thirds of what is left against OpenBLAS on the
transposed stacks); stacks of them are shared out through lists.

## 22 December: a weight's gradient summed where it is

The port's profile has, for every step of a GRU at a batch of 2,
`a.t @ b` of `[256, 2]` by 639 (0.11 ms) and then `a += b` of the same
163,584 elements (0.11 to 0.13 ms): an outer product written to a
fresh 650 KB block, read again to be added to the gradient, and
dropped. `Tensor.accumulateProduct(a, b)` (and `Parameter`'s) sums
`a @ b` into the tensor: the tiles start from what it holds.
Microseconds, four threads, three gradients in turn:

| gradient | `accumulate(a @ b)` | `accumulateProduct(a, b)` |
|---|---|---|
| `[256, 2]` by 639 | 64 | 28 |
| `[213, 2]` by 639 | 75 | 35 |
| `[512, 2]` by 512 | 275 | 58 |
| `[312, 3840]` by 104 | 1675 | 1529 |
| `[512, 768]` by 512 | 1608 | 1286 |

`Linear` (at `f32`), `GRU`, `LSTM` and their cells use it. A gradient
that was zero gets the bits it got (the sums start from zero either
way), which is every gradient of a layer applied once a step: the
`ml_` and `autodiff_` programs print what they printed. A weight used
several times a step now adds each product's terms to the running
sum, not the products to each other.

## 22 December: weight gradients (`a.t @ b`, `k` the rows of a batch)

The profile showed them at 25 to 45 GMAC/s in the decoder, the forward
products of the same sizes at 56 to 85. Three causes, for 104x2304 by 104:

- The last panel of `b`, 8 columns of 32, and the last tile of `a`, 8 rows
  of 12, were packed one number at a time, padding included. Now whole
  vectors, the padding first.
- On several threads the product was shared by columns: four uneven parts,
  each packing all of `a` again. A long `k` (1024 or more) with a small
  result (65,536 numbers at most) is now summed as 8 runs of `k`, each from
  zero, added up in order: a part touches its own rows of both operands.

This changes the last bits of such products (2.4e-6 of the largest number at
most in 9 shapes). The runs depend on the shape alone, so 1, 2, 3 and 4
threads give the same bits, as do the ways to write the same product; no
expected output of the suite changed. The sums are closer to those of `f64`:
root mean square error 1.5e-5 for 4.1e-5 (104x2304x104), 4.0e-5 for 1.1e-4
(k of 6240).

ps a multiply-add, best of 7 to 9 shuffled runs; the packing alone, then with the runs:

| Product | Threads | Before | Packing | And runs | PyTorch |
|---|---|---|---|---|---|
| 104x2304 by 104 | 1 | 32.2 | 26.1 | 27.1 | 20.4 |
| 104x6240 by 104 | 1 | 34.3 | 27.6 | 27.0 | 21.1 |
| 64x512 by 64 | 1 | 34.4 | 27.5 | (no runs) | 17.2 |
| 104x2304 by 104 | 4 | 9.8 | 9.4 | 8.2 | 5.2 |
| 104x6240 by 104 | 4 | 10.8 | 15.6 | 7.3 | 5.3 |
| 104x2304 by 416 | 4 | 10.9 | 10.0 | 5.6 | 5.2 |
| 416x2304 by 104 | 4 | 10.0 | 10.7 | 7.2 | 5.4 |

("Before" on four threads is from another set of runs: compare within a pair
of columns.) One thread with the runs: 0.92 to 1.09 of the packing alone.
Decoder step, 14 shuffled rounds: 0.93 on four threads (medians 231 to
213 ms); 8 rounds on one: 0.97, noise.

Not kept: both operands packed once and a grid of tiles by panels shared out
(same bits as before): 1.39 times slower for 104x2304 by 104, 1.11 by 416.
Each core then reads what another packed. Nor the runs for a result of
700x104: 1.10. Still 1.3 to 1.6 times PyTorch's time for the narrow ones.
## 22 December: `DOVY_KEEP_PERCENT`, measured on both sides

The lane porting a multi-task model swept it on its text tasks (width
64): 213 (the default), 150 and 125 give the same peak (4.65 and 5.5
GB); 100 gives 10% less (4.19 and 4.95 GB) with no time lost that its
host could show. Here, 213 against 100, two rounds in turn:

| | step, 213 | step, 100 | page faults | peak MB |
|---|---|---|---|---|
| `lm` | 13.0 ms | 13.1 to 14.7 | 11,500 / 29,200 | 48 / 43 |
| `large`, 3 steps | 791 to 845 ms | 811 to 896 | 92,000 / 128,600 | 799 / 788 |
| `seq_train` decoder | 193 to 194 ms | 217 to 219 | 43,000 / 131,000 | 252 / 231 |

At 100 a training step gives back and asks again for what it will
need a moment later: three times the page faults and 12% on the
decoder's step for 1 to 10% of memory. The default stays; a program
near its machine's memory sets the variable. What the port's peak
still has over the allocator's own settings (3.0 GB against 4.2 at
100) is not the kept blocks: next to look at are the blocks of 1 MiB
and more mapped one by one, and large pages (`DOVY_LARGE_PAGES=0`).

## 22 December: no poll at the entry of a function inlined everywhere

A function polls for preemption at its entry. An `@Inline` function
(the members of `Simd`, the tensor kernels' steps) brought that poll
into its caller's loop each time it was inlined: the loop of a dot
product over four rows had seven loads of the flag and seven branches
for four multiply-adds. The poll at the entry of a function that is
always inlined is left out (its caller polls at its own entry and at
every turn of its loops; the function's own loops keep theirs). The
reference interpreter keeps every poll. Stacks of dot products,
microseconds, best of three rounds in turn:

| | before | after |
|---|---|---|
| 16 of `[1, 64]` by `[314, 64].t` | 40 | 33 |
| 16 of `[1, 314]` by `[64, 314].t` | 32 | 26 |
| 16 of `[8, 64]` by `[314, 64].t` | 142 | 108 |
| 192 of `[6, 64]` by `[6, 64].t` | 53 | 48 to 61 |

A whole training step (`seq_train`) does not move beyond the noise of
this machine. Whole dev suite and `selfhost_lower` pass.

## 22 December: `accumulate` of a view, in place

A gradient that comes as a view (a transposed matrix, swapped axes, a slice,
fewer axes) was added by `self + other`: a new tensor, the view stepped
through a number at a time. A contiguous `f32` tensor of 16 numbers or more now
takes it where its own elements are, 32 rows by 32 columns at a time, on
every thread from 65,536 numbers on. A buffer someone else holds is copied
first, as for any `accumulate`; the values are the same. The profile shows
it as `a += view of b`.

us, best of 9 shuffled runs of 40:

| Added | Before, 1 thread | Now, 1 thread | Before, 4 | Now, 4 |
|---|---|---|---|---|
| 512x512 transposed | 543 | 268 | 234 | 89 |
| 104x416 transposed | 235 | 35 | 235 | 35 |
| 64x64 transposed | 26 | 3.9 | 26 | 3.9 |
| [8, 64, 96, 32], axes 1 and 2 swapped | 4690 | 3469 | 1920 | 386 |
| a row to 2048x512 | 355 | 188 | 101 | 90 |
| a column to 2048x512 | 355 | 179 | 97 | 84 |

New test `tensor_accumulate_views`: against `self + other` exactly, for
twelve kinds of view, a tensor and its own transpose, and tensors that
share their elements. Not measured: a whole model with such gradients.

## 22 December: `memory.release()`

The port's memory runs: large pages off or the heap taking blocks
under 32 MiB change its peak by little (4.15 to 4.25 GB against 4.67)
and cost 4 to 10% of an update. Its old 3.0 GB came from handing free
memory back to the system after every update. `memory.release()` does
that for a Dovy program: every kept large block and the free top of
the heap go back. Six products of 2048 by 2048: 51 MB held, 19 MB
after the call, 51 MB again after the next six, same result.

## 22 December: narrow weight gradients, `a` read where it is

- `accumulateProduct`, which adds a layer's gradient in place, did not sum a
  long `k` in runs as `a @ b` does, so the decoder's gradients were back on 4
  uneven parts. It does now, and the sums are then added to the gradient.
- With few panels (4 at most) and few rows (256 at most) a transposed `a` is
  no longer packed: the 12 numbers a tile takes at each step are side by
  side already, a row of `a` apart, and packing them was 22% of the time of
  104x2304 by 104. Steps a multiple of 512 bytes apart are still packed (they
  share few sets of the first cache), and so is a last tile short of rows.

Same bits as before for `a @ b` (9 shapes, 1 to 4 threads). ps a
multiply-add, best of 9 shuffled runs, median of the ratios within a round:

| Product | 1 thread | Ratio | PyTorch | 4 threads | Ratio | PyTorch |
|---|---|---|---|---|---|---|
| 104x2304 by 104 | 28.0 to 25.1 | 0.89 | 20.6 | 8.0 to 7.3 | 0.88 | 7.5 |
| 104x6240 by 104 | 28.9 to 26.7 | 0.98 | 21.2 | 7.3 to 6.9 | 0.89 | 5.8 |
| 64x512 by 64 | 27.3 to 20.8 | 0.78 | 17.3 | 12.8 to 12.7 | 0.99 | 11.9 |
| 200x2304 by 104 | 27.2 to 27.4 | 1.01 | 18.1 | 7.8 to 7.4 | 0.87 | 5.3 |
| 128x1000 by 60 (packed) | 29.1 to 29.6 | 1.02 | 18.6 | 14.4 to 14.5 | 0.97 | 11.5 |

Decoder step, both changes: 0.91 on four threads (14 shuffled rounds,
medians 222 to 196 ms), 1.02 on one (8 rounds, noise). In its profile the
gradients run at 62 to 77 GMAC/s, for 25 to 45 when it was first taken.

Not kept: `a` read in place for wider products (13 panels: 1.5 times
slower; the packed copy is denser and read 13 times); fetching `a` ahead in the
packed tile's loop, which made every packed product 1.15 to 1.26 times
slower even with the fetch switched off by a constant: that loop is best
left alone.

## 22 December: batches of small products

`192 x [6, 64] @ [64, 6]` took 440 ns a product, on one thread however many
there were. Three causes:

- The sharing rule counted multiply-adds only (442,000 here, "nothing to
  share"), while a small product costs as much again to set up. It now
  counts 4096 more for each, and a part of the loop is worth 131,072.
- The kernel went over 6 columns as 4 and then 2, four rows at a time: each
  sum waited for its last addition. `smallRows8` takes eight rows, and the columns
  left in one register that reads past the row of `b` (the list is checked
  to go on; the last product of a list may take the old kernel).
- Each product held and checked its operands: now once for the batch.

Same additions in the same order, so the same bits (480 shapes, the
operands lying five ways, 1, 3 and 4 threads, with and without AVX-512).

us for 192 products, best of 9 shuffled runs of 300:

| Product | 1 thread | PyTorch | 4 threads | PyTorch |
|---|---|---|---|---|
| [6,64] @ [64,6] | 84 to 54 | 55 | 84 to 20 | 24 |
| [6,64] @ [6,64].t | 105 to 69 | 346 | 106 to 24 | 97 |
| [10,64] @ [10,64].t | 210 to 180 | 379 | 213 to 55 | 103 |
| [10,64] @ [64,10] | 140 to 116 | 87 | 74 to 35 | 30 |
| [6,6] @ [6,64] | 60 to 45 | 41 | 59 to 18 | 20 |
| [10,10] @ [10,64] | 89 to 87 | 63 | 35 to 27 | 24 |
| [16,16] @ [16,16] | 65 to 48 | 45 | 44 to 18 | 21 |

(PyTorch here is the MKL build; OpenBLAS was not measured.) Left: 10 rows
on one thread, 1.3 to 1.4 times PyTorch; ten rows go as 8 and 2.

New test `tensor_small_stacks`: each product of a batch against the same
one alone, exactly, and against `f64`.

## 22 December: the whole picture, Dovy against PyTorch end to end

`bench/results/2026-12-22-end-to-end-ai-linux-x64.md` (and `.json`, every run).
Main at 30cb5dd5, 4 cores, the same slow host for both sides (the evening's small
transformer takes 13 to 16 ms a step here for 5.9 on 22 December in the
evening): read the ratios, not the times. `dovy build --release --cpu
native`; PyTorch with MKL. Nine rounds, the cases in shuffled order, the two
sides of a case one after the other in shuffled order; `DOVY_THREADS` =
`AI_THREADS`. The ratio is Dovy's time over PyTorch's in the same round,
median of the rounds: below 1, Dovy is faster.

| Benchmark | Threads | Measure | Dovy, ms: best, median | PyTorch, ms: best, median | Ratio (median of the rounds) | Rounds Dovy won |
|---|---|---|---|---|---|---|
| Perceptron | 4 | step | 1.30, 1.48 | 2.64, 3.71 | 0.41 | 9 of 9 |
| Perceptron | 4 | batch inference | 5.27, 5.74 | 5.79, 7.02 | 0.81 | 8 of 9 |
| Perceptron | 4 | one example | 0.041, 0.065 | 0.045, 0.071 | 0.87 | 7 of 9 |
| Perceptron | 1 | step | 2.20, 3.08 | 3.91, 4.81 | 0.56 | 9 of 9 |
| Perceptron | 1 | batch inference | 11.5, 17.7 | 12.1, 19.1 | 0.95 | 6 of 9 |
| Perceptron | 1 | one example | 0.036, 0.061 | 0.064, 0.072 | 0.57 | 8 of 9 |
| Convolutional classifier | 4 | step | 5.44, 6.85 | 8.22, 11.1 | 0.66 | 9 of 9 |
| Convolutional classifier | 4 | batch inference | 16.3, 21.1 | 70.2, 76.5 | 0.26 | 9 of 9 |
| Convolutional classifier | 4 | one example | 0.048, 0.049 | 0.215, 0.266 | 0.22 | 9 of 9 |
| Convolutional classifier | 1 | step | 7.62, 8.46 | 13.3, 18.6 | 0.44 | 9 of 9 |
| Convolutional classifier | 1 | batch inference | 32.7, 38.3 | 172, 201 | 0.20 | 9 of 9 |
| Convolutional classifier | 1 | one example | 0.048, 0.049 | 0.206, 0.337 | 0.17 | 9 of 9 |
| Small transformer | 4 | step | 10.1, 11.9 | 22.6, 25.6 | 0.45 | 9 of 9 |
| Small transformer | 4 | batch inference | 5.39, 6.34 | 6.17, 8.05 | 0.82 | 9 of 9 |
| Small transformer | 4 | one example | 0.513, 0.608 | 1.24, 1.37 | 0.44 | 9 of 9 |
| Small transformer | 1 | step | 19.8, 25.9 | 32.9, 39.6 | 0.58 | 9 of 9 |
| Small transformer | 1 | batch inference | 13.4, 16.1 | 17.3, 21.4 | 0.76 | 6 of 9 |
| Small transformer | 1 | one example | 0.504, 0.806 | 1.18, 1.36 | 0.46 | 9 of 9 |
| Image model | 4 | step | 59.6, 64.2 | 63.2, 77.8 | 0.82 | 8 of 9 |
| Image model | 1 | step | 118, 150 | 136, 186 | 0.87 | 9 of 9 |
| Sequence model | 4 | step | 166, 225 | 278, 387 | 0.59 | 9 of 9 |
| Sequence model | 1 | step | 368, 525 | 447, 600 | 0.85 | 7 of 9 |
| Decoder | 4 | step | 202, 219 | 239, 273 | 0.77 | 9 of 9 |
| Decoder | 1 | step | 425, 595 | 532, 636 | 0.86 | 6 of 9 |
| GRU | 4 | step | 31.5, 35.2 | 87.6, 122 | 0.31 | 9 of 9 |
| GRU | 1 | step | 39.9, 54.7 | 87.7, 121 | 0.45 | 9 of 9 |
| Larger transformer | 4 | step | 886, 959 | 876, 979 | 0.97 | 6 of 9 |
| Larger transformer | 1 | step | 2018, 2756 | 2215, 2671 | 1.07 | 4 of 9 |

| Benchmark | Threads | Dovy, MB | Dovy, DOVY_KEEP_PERCENT=100, MB | PyTorch, MB | Step with 100 / without |
|---|---|---|---|---|---|
| Perceptron | 4 | 82 | 61 | 787 | 1.26 |
| Perceptron | 1 | 82 | 61 | 784 | 1.07 |
| Convolutional classifier | 4 | 157 | 127 | 790 | 1.04 |
| Convolutional classifier | 1 | 120 | 96 | 788 | 1.06 |
| Small transformer | 4 | 52 | 46 | 798 | 0.98 |
| Small transformer | 1 | 50 | 46 | 789 | 0.94 |
| Image model | 4 | 95 | 93 | 812 | 1.02 |
| Image model | 1 | 77 | 70 | 812 | 1.07 |
| Sequence model | 4 | 236 | 230 | 932 | 1.07 |
| Sequence model | 1 | 235 | 230 | 911 | 1.05 |
| Decoder | 4 | 246 | 234 | 910 | 1.18 |
| Decoder | 1 | 247 | 235 | 901 | 1.07 |
| GRU | 4 | 55 | 55 | 810 | 1.10 |
| GRU | 1 | 55 | 55 | 807 | 1.24 |
| Larger transformer | 4 | 802 | 796 | 1542 | 0.99 |
| Larger transformer | 1 | 805 | 797 | 1518 | 1.16 |

Memory: peak resident, median. The last column is from three rounds only and
within the noise for most rows.

`matmul/small_batch`: single products, best of four runs of each side, the
geometric mean of the ratios over the shapes.

| Products | Threads | Mean ratio | Shapes Dovy loses | Worst |
|---|---|---|---|---|
| a few rows @ w | 4 | 1.34 | 47 of 64 | 2.88: [1, 4096] @ [4096, 4096] |
| a few rows @ w.t | 4 | 1.66 | 51 of 64 | 8.8: [11, 4096] @ [4096, 64] |
| a.t @ b, few steps | 4 | 0.39 | 12 of 30 | 2.55: [1024, 1] @ [1, 1024] |
| a @ b, few steps | 4 | 0.38 | 12 of 30 | 2.54: [1024, 1] @ [1, 1024] |
| a few rows @ w | 1 | 1.05 | 32 of 64 | 2.55: [8, 512] @ [512, 4096] |
| a few rows @ w.t | 1 | 1.36 | 47 of 64 | 3.9: [12, 1024] @ [1024, 16] |
| a.t @ b, few steps | 1 | 0.43 | 7 of 30 | 1.15: [256, 16] @ [16, 256] |
| a @ b, few steps | 1 | 0.43 | 6 of 30 | 1.32: [256, 16] @ [16, 256] |

The only end-to-end row Dovy does not win is the larger transformer on one
thread (1.07, 4 rounds of 9, the better best time): even, within the noise. Its
five longest operations:

```text
operation             shape                               calls   total ms    ms/call   share   parts  GMAC/s
a.t @ b               512x2048 by 2048                       24    1340.09    55.8371    8.5%    1.0    38.4
a.t @ b               512x2048 by 512                        96    1278.68    13.3196    8.1%    1.0    40.3
a @ b.t               2048x2048 by 512                       24    1186.56    49.4402    7.6%    1.0    43.4
a @ b.t               2048x512 by 2048                       24    1183.54    49.3142    7.5%    1.0    43.5
a @ b.t               2048x512 by 512                        96    1180.53    12.2971    7.5%    1.0    43.6
```

### 2026-12-23: narrow `a.t @ b` and stacks of 10 rows on one thread

Two root causes, both work done for columns or rows that are not there.

- A `b` read where it is needed its last panel whole: with 104 columns (3
  panels of 32 and 8 more) that panel went past the end of the list, so **all**
  of `b` was packed. 96x288 by 104 spent 17 of 121 µs in `packPanels` and read
  its full panels from the copy, slower than in place (79 µs against 62). Now
  the whole panels are read in place, and the last one alone is packed when its
  tile would read past the list (`tailB`).
- Rows of small products in a batch go eight at a time, and 10 rows went as 8
  and 2: a block of 2 takes as long as one of 8, since each sum waits for its
  last addition. The last 9 to 12 rows go together (`rowsBlock`).

Also, `k` is cut in even blocks of about 256 steps (`blockSteps`) rather than
256 and a remainder: 288 steps are one block, not 256 and 32.

Picoseconds a multiply-add on 1 thread (15 rounds) and 4 threads (11),
AVX-512, the runs in shuffled order: best of each side, and the median of the
ratios after/before.

| `a.t @ b` | Before, 1 | After, 1 | PyTorch, 1 | Ratio, 1 | Ratio, 4 |
|---|---|---|---|---|---|
| 96x288x96 | 16.4 | 15.6 | 14.5 | 0.96 | 0.84 |
| 96x288x104 | 21.9 | 20.0 | 19.2 | 0.85 | 0.78 |
| 104x288x104 | 23.7 | 21.9 | 20.5 | 0.87 | 0.79 |
| 104x288x96 | 17.9 | 17.6 | 16.0 | 0.96 | 0.84 |
| 96x288x128 | 15.5 | 15.7 | 14.6 | 1.01 | 0.84 |
| 96x2304x96 | 18.4 | 17.8 | 14.5 | 1.00 | 0.97 |
| 104x2304x104 | 25.1 | 25.5 | 22.7 | 0.98 | 0.99 |

Microseconds for a batch of 192 products (11 rounds on 1 thread, 9 on 4):

| Product | Before, 1 | After, 1 | PyTorch, 1 | Ratio, 1 | Ratio, 4 |
|---|---|---|---|---|---|
| [10,64] @ [64,10] | 120 | 90 | 88 | 0.59 | 0.85 |
| [10,10] @ [10,64] | 88 | 55 | 63 | 0.63 | 0.69 |

What is left: long `k` (2304 steps) still costs about 3 ps more than
PyTorch's, as `a` and `b` no longer fit the second cache.
Results are the same bits as before on 1 to 4 threads (`tensor_product_panels`).
## 22 December: tensors and training on a GPU (not measured on one)

`gpu.tensor` and `ml.device` keep a training step on the device: launches
are queued, freed buffers are used again, all parameters lie in one block
so that clipping and AdamW are one kernel each, and the first gradient of a
step is written, not added to zeros. Attention's three projections are one
product and its heads are read where they lie.

There is no GPU here, so no figure of a GPU. What was run: the CPU device,
Vulkan on lavapipe (software), and the Metal source compiled as C++ on a
stand-in for Metal's framework. CUDA and ROCm code was compiled only; the
26 kernels' PTX passes NVIDIA's `ptxas` 12.9 for `sm_70`.

What can be said without one, of the code the build makes:

- Kernels went to `llc` without LLVM's optimizer. The inner loop of a
  product tested its bounds twice a turn and checked its counter for
  overflow; through `opt -O3` it is four loads and `fma`s unrolled. Fused
  attention's AMD code object went from 314 KB to 17 KB.
- Building a program with 26 kernels: 32 s before, 7 s with the optimizer
  (which makes `llc` quick) and the kernels compiled on every core.
- The `f32` functions computed in `f64` on CUDA and ROCm, which is 1/32 or
  1/64 speed on most cards. `exp`, `log`, `tanh`, `erf` and the roundings
  compute in `f32` now, within 0.86, 0.85, 1.38 and 0.83 ulp and exactly,
  over one `f32` in 61 of them all.
- Metal source was the blocks as the cases of a `switch` in a loop. Built
  by clang as C++ (Metal's compiler is LLVM too), the product kernel kept
  the `switch` and 1072 phis at it; nested as loops and branches, 23.
- On Apple GPUs a product runs on `simdgroup_matrix`, 32 by 32 elements of
  the result for each SIMD group.

Losses after 6 steps, `Tensor` on the CPU against the kernels on the CPU
device: transformer 4.0981636 and 4.0981636, perceptron 2.3388507 and
2.3388505. The kernels on the CPU device are 70 times slower than `Tensor`
(2.0 s a step against 30 ms on the transformer): they are for checking.

To measure: `sh bench/ai/gpu/run.sh` on a Mac or a machine with a GPU.

## 23 December: what a training step asks of a GPU

Counted with `dev.counts` on the stand-ins for CUDA and Metal (counts, not
times): a step of a two-block transformer with AdamW and clipping, once
under way, is 76 kernels, no memory asked of the driver and no wait. The
sums of residual connections, forward and backward, are made by the kernel
before them. On Metal an upload takes memory of launches known to be done,
found by asking the command buffers, not by waiting.

## 23 December: convolutions on a GPU without unfolding (not measured)

A convolution of up to 256 weights a filter, and the gradient of its input,
read their tensors where they are: no copy of `kernel * kernel` times the
input, none kept between the passes, and the ReLU after it is in its
kernel. The gradient of the filters unfolds still, for as long as its
product takes. Products on ROCm go through rocBLAS. The limit of 256 is a
guess: `DIRECT` in `std/gpu/tensor/conv.dovy`, to be set by
`BENCH_MODELS=cnn` on a GPU.

### 2026-12-23: a few rows by a transposed weight (`x @ w.t`)

The largest loss of the end-to-end table: a small batch through a linear
layer. Four causes:

- Each dot product ended with `Simd.sum()`, which adds the lanes **in order**:
  8 or 16 additions one after the other for each element. Four sums are now
  added together by pairs of registers (`addFourDots`).
- The kernels worked in 8 lanes on processors with registers of 16. They now
  use 4 rows by 4 columns of 16 (`dotBlock16`), and 1 by 8 for one row.
- A product with fewer than 96 columns ran on one thread. Parts are now whole
  blocks of 12 columns or of 4 rows, on the parallel loop, not tasks.
- From 12 rows the product went to the tiles, which copy `w` first. With 16
  lanes that pays only from `80 k / (k + 220)` rows (`dotsPay`): 18 for 64
  steps, 65 for 1024.

16 lanes in place of 8 without the first change was 1.6 times **slower** for
64 steps. AVX-512, five rounds in shuffled order, geometric means of the best
times over eight layers (256x256 to 4096x4096):

| Rows | Threads | After / before | Dovy / PyTorch before | after | Shapes Dovy loses |
|---|---|---|---|---|---|
| 1 to 11 | 1 | 0.65 | 1.06 | 0.69 | 20, now 4 of 40 |
| 1 to 11 | 4 | 0.48 | 1.63 | 0.78 | 31, now 12 of 40 |
| 12 to 63 | 1 | 0.51 | 1.43 | 0.73 | 41, now 17 of 48 |
| 12 to 63 | 4 | 0.57 | 1.02 | 0.58 | 20, now 6 of 48 |

| Product, best in µs | Before, 1 | After, 1 | PyTorch, 1 | Before, 4 | After, 4 | PyTorch, 4 |
|---|---|---|---|---|---|---|
| [11,4096] @ [4096,64] | 235 | 97 | 129 | 236 | 35 | 34 |
| [12,1024] @ [1024,16] | 31 | 6.8 | 15 | 16 | 6.8 | 16 |
| [12,4096] @ [4096,512] | 3299 | 817 | 1738 | 1031 | 241 | 488 |
| [32,1024] @ [1024,1024] | 2197 | 1101 | 1238 | 698 | 354 | 737 |
| [8,64] @ [64,4096] | 251 | 132 | 133 | 119 | 61 | 31 |
| [24,64] @ [64,4096] | 303 | 304 | 164 | 120 | 125 | 148 |

Whole models: one example through the small transformer 0.70 on 1 thread, the
perceptron 0.82 and 0.74 on 1 and 4; training steps are even, losses equal.
What is left: 64 steps by thousands of columns, where PyTorch is still up to
2.3 times faster.

Builds of 8 lanes give the same bits as before. With 16 lanes the order of the
sums changes (no less exact against `f64`), the same on 1 to 4 threads.
`tensor_few_rows` covers the steps, rows and columns left over.
## 23 December: seven kernels fewer in a transformer's step (counts)

The GELU after a product is in its kernel, and the gradients of a layer
norm's weight and bias are one sum over the rows: 69 kernels a step where
there were 76 (two blocks, 64 positions). With more than 64 rows a sum
takes two kernels, so each norm then saves two. WGSL, from which Vulkan's
SPIR-V is made, is nested as Metal's source is.

### 2026-12-23: 64 steps by thousands of columns, and lanes read by number

`[24,64] @ [4096,64].t` took twice PyTorch's time. Causes, and what changed:

- A transposed `b` was packed four numbers at a time, one load and one store
  each: 0.8 ns a number, 200 of 305 µs. With 16 lanes it is now turned 16 by 16
  in registers (`turnColumns16`), in two passes through the panel: as one
  expression, the optimizer worked each number out by itself, which spilled
  every register and was no faster.
- All of `b` was packed before it was used, and had left the second cache by
  then. For up to 64 rows it is packed 256 KB at a time, each chunk used before
  the next takes its place (`packsNear`): 1.2 to 1.9 times faster for few rows.
- With a cheaper copy the tiles pay from fewer rows: `dotsPay` is now
  `72 k / (k + 512)` rows up to 512 steps and 72 above, at least 10 or 12.
- `v.get(2)` on a `Simd` stored the whole register and read the lane back
  through a computed address. When that store fell across a line or a page
  the dot products of a program were up to 4 times slower, by where its stack
  happened to be (24 or 102 µs for `[2,64] @ [4096,64].t`). A lane written
  as a number is now read in place, in both compilers (`known_lane`).

Seven rounds in shuffled order, on another host than the entry above (Xeon at
2.1 GHz, 2 MB of second cache a core), geometric means of the best times over
the same eight layers:

| Rows | Threads | After / before | Dovy / PyTorch before | after | Shapes Dovy loses |
|---|---|---|---|---|---|
| 1 to 11 | 1 | 0.84 | 0.73 | 0.61 | 6, now 0 of 40 |
| 1 to 11 | 4 | 1.03 | 0.91 | 0.94 | 20, now 19 of 40 |
| 12 to 63 | 1 | 0.80 | 0.87 | 0.70 | 19, now 1 of 48 |
| 12 to 63 | 4 | 0.90 | 0.90 | 0.81 | 21, now 16 of 48 |

| Product by `[4096,64].t`, best in µs | Before, 1 | After, 1 | PyTorch, 1 | Before, 4 | After, 4 | PyTorch, 4 |
|---|---|---|---|---|---|---|
| 8 rows | 74 | 45 | 58 | 37 | 38 | 18 |
| 12 rows | 96 | 70 | 77 | 63 | 36 | 25 |
| 24 rows | 171 | 104 | 119 | 74 | 50 | 45 |
| 48 rows | 242 | 172 | 211 | 103 | 76 | 71 |

What is left: these products on 4 threads, up to 2 times slower at 8 rows.
Builds of 8 lanes are unchanged. Packing copies numbers and changes no bit;
with 16 lanes the shapes that `dotsPay` moves between tiles and dot products
sum in the other's order, the same on 1 to 4 threads. Tests
`tensor_turned_packing` and `simd_known_lane`.
## 23 December: every layer of `ml` on a GPU, and builds with kernels (counts and build times)

Still no GPU: counts from the stand-ins for CUDA and Metal, results checked
on the CPU device, on Vulkan (lavapipe) and on both stand-ins.

- A GRU layer over a sequence is two kernels a step, forward and backward
  alike, and a few for the whole sequence: 57 kernels a training step for 10
  steps of a sequence with a linear layer after it, 114 for an LSTM both
  ways, no allocation and no wait. A small convolutional network with batch
  normalization is 26. The queue holds 4096 launches before it waits
  (1024 before), since a long sequence can be a thousand.
- Vulkan: checks mark a thread as failed and leave at the end, and the
  thread's own values are read by index, not through an address that may be
  the device's. The gradient of a convolution's input went from 118 exits to
  under 42; the program that runs every layer, driver's compilation
  included, from 30 s to 10 s on lavapipe, which is a CPU.
- A program that uses `onDevice` has 70 kernels, 12.6 s of LLVM's tools on 4
  cores. They are kept by content now: a dev build after an edit takes 1.5
  s, where it took 8 s with the 40 kernels there were.

`bench/ai/gpu` has a GRU of two layers, 128 units, over 50 steps, beside
PyTorch's `nn.GRU`. To measure: `sh bench/ai/gpu/run.sh`.

## 23 December: checkpoints written and read as memory

The port's profile of a whole run had 5% of its samples in
`ByteBuffer.addInt` and as much in `memmove`: its checkpoint, 414 MB,
written one number at a time. `ml.saveTensors` and `ml.load` did the
same. `tensor.f32Bytes(t)` gives a tensor's numbers as bytes in one
copy and `tensor.f32FromBytes(bytes, at, shape)` reads them back; the
`F32` checkpoints of `ml` use them. Three tensors, 144 MB, the file
byte for byte the same: save 1454 to 340-510 ms (what is left is the
write itself), load 1182 to 150-160 ms.
## 23 December: decoders and packed sequences on a GPU (not measured)

Attention over a memory reads the keys and values where one product put
them side by side, through the fused kernels when there is no mask. With a
mask it keeps the scores, which on long sequences costs `heads * tq * tk`
values and two more products going back: fused kernels that take a padding
mask are the next step there. A batch of sequences of several lengths runs
as many kernels as one of equal lengths.

## 23 December: masks in fused attention; a release build that took minutes

Attention with a mask runs in the fused kernels on CUDA, ROCm and Metal: it
keeps two values a query where it kept `heads * tq * tk` scores, and saves
the products going back. Not measured on a GPU.

`run/ml_device_layers` had not finished its release build after 5 minutes.
A function that takes a lambda was inlined at every call whatever its
length; the program calls one of 1,100 statements 100 times, and its `main`
reached 807,000 instructions in LLVM. Such a function is now copied when it
is short (200 statements) or its copies come to at most 20,000; past that
the backend decides. The build takes 38 s. No other of the 615 conformance
programs has one past the limit, so sorts keep their comparison inlined.

Builds of a program using `onDevice` (`run/ml_device`, 4 cores), without and
with its kernels kept: dev 15.2 s and 1.8 s, release 35 s and 27 to 30 s.
### 2026-12-23: a list taken out of a map, changed and put back

`Map.remove` marked its entry dead but left the value in it until the map was
next rebuilt: the list it returned had a second owner, so the first `add`
copied it, and removed objects stayed alive (a removed `Closeable` closed only
with the map). It now moves the value out (`__takeSecond`). 20,000 times
remove, `add` one number, put back, the list growing: 44 ms before, 2.3 after.

`update` cannot do the same: parameters are borrowed, so the caller of `change`
still owns the list while it runs, and 20,000 such updates take 42 ms. The form
that never copies is `var l = m[k] ?? []`, `m[k] = []`, `l.add(x)`, `m[k] = l`:
2.0 ms. The doc of `update` says so. Test `map_removed_value`.

### 2026-12-23: the cost of sharing a loop out, and 8 rows on 4 threads

`[8,64] @ [4096,64].t` was ahead of PyTorch on one thread, but went only 1.4
times faster on 4 (PyTorch 2.7). Two causes:

- A parallel loop cost 2.2 to 3.8 µs on average with **no work in it**, every
  carrier awake and no system call: cache lines going back and forth. A carrier
  that found no part left entered and left `SHARED_HELPERS` over and over while
  the loop's owner waited for that count to be zero; and the count, the loop's
  address and its next index shared lines. A carrier now leaves alone a loop it
  found empty (the address carries a number), each is on its own line, and the
  parts done are no longer counted, as the helpers already are. 1.3 to 1.8 µs.
  Every operation shared between threads gains it.
- The result of dot products was cleared by one thread before they added to
  it. Each part now clears its own.

Mean time of an empty loop, and of one of 20,000 multiplications (3.2 µs on
one thread), 4 threads, 20,000 loops each, two runs:

| Parts | Empty, before | after | 20,000 steps, before | after |
|---|---|---|---|---|
| 2 | 3.2, 2.2 µs | 1.5, 1.3 | 4.1, 4.0 | 2.9, 2.6 |
| 4 | 3.8, 2.5 µs | 1.8, 1.5 | 3.6, 3.6 | 2.5, 2.1 |
| 8 | 4.8, 3.3 µs | 2.3, 1.9 | 3.8, 4.3 | 2.6, 2.3 |

| Product, 4 threads, best of 7 rounds, µs | Before | After | PyTorch |
|---|---|---|---|
| [4,64] @ [4096,64].t | 19.4 | 15.9 | 17.8 |
| [8,64] @ [4096,64].t | 34.7 | 23.9 | 21.6 |
| [8,64] @ [1024,64].t | 13.6 | 10.9 | 8.8 |
| [8,128] @ [2048,128].t | 22.0 | 17.6 | 21.6 |
| [8,256] @ [1024,256].t | 18.3 | 15.6 | 18.1 |

By medians the gain is smaller: 0.83 to 0.92 for these five, and none for the
longer products. On one thread nothing changes. Results are the same bits; 12
tasks starting shared products at once, on 2 to 16 threads, gave no wrong one.

### 2026-12-23: the AI suites on the new main, on a faster host

[End to end](results/2026-12-23-end-to-end-ai-linux-x64.md) (main c63dccadb,
nine rounds): ahead of PyTorch in 27 of 28 rows, the larger transformer on one
thread even (1.02). [Three small models beside PyTorch and
JAX](results/2026-12-23-ai-cpu-linux-x64.md): PyTorch on 4 threads takes 2.0
times Dovy's step on each. The charts of the README are from this run.

Long narrow `a.t @ b` (96x2304x96), behind by a fifth on the older host, is
even here: both sides move between 270 and 580 µs with the host, 300 against
330 in the same state. Nothing was changed for it.

What a training step holds, less what PyTorch holds before any model (780 MB):
the decoder 246 MB against 140, the sequence model 237 against 145, the larger
transformer 802 against 777.

### 2026-12-23: matrix products on an Apple GPU go through Metal Performance Shaders

The first figures from a real Apple GPU (an M5 Pro, single `f32` products, by
a script outside this repository): Dovy on Metal 248 to 314 GMAC/s at every one
of six shapes from 0.6 to 21.7 billion multiply-adds, PyTorch on MPS 585 to
3650, Dovy on the same machine's CPU 508 to 638. A rate that does not move
over 36 times the work is a kernel's own speed: copies and waits would have
made the small products the slow ones. Which kernel it was is not known.

- `gpu.matmul` ran in tiles of 16 by 16 whatever the device had. From 2^20
  multiply-adds it now goes through the device's library.
- `Device.multiply` is Metal Performance Shaders on Metal
  (`MPSMatrixMultiplication`), and tensors' products take it from 2^22
  multiply-adds. That size is a guess, to be set from the runs below.
- A program that read a tensor right after a product by a vendor's library,
  with no kernel queued since the last wait, did not wait for it.

Checked on the stand-in for Metal only: results, not speed. PyTorch's `linear`
uses another class, `MPSNDArrayMatrixMultiplication`, so its speed is not
promised by this one. To measure: `sh bench/ai/gpu/run.sh --products`, each
product queued, waited for and with its copies, on every path, with the reason
for the path.

### 2026-12-23: training steps on an Apple GPU, the first figures and what they showed

`sh bench/ai/gpu/run.sh` on an M5 Pro (main 600bad64, torch 2.16.0), ms a step.
The four checks passed: the GPU computes what the CPU does.

| Model | Dovy, Metal | Dovy, CPU | PyTorch, MPS | PyTorch, CPU |
|---|---|---|---|---|
| mlp | 1.097 | 0.447 | 0.479 | 0.783 |
| cnn | 14.768 | 1.422 | 0.544 | 2.471 |
| gru | 36.773 | 9.920 | 19.437 | 16.659 |
| lm | 19.178 | 2.874 | 1.854 | 4.793 |

So Dovy is behind on the GPU, 2 to 27 times. Changed since, not measured on
that machine yet:

- Apple's compiler refused every kernel with memory shared by a block
  (`alignas` on a `threadgroup` array), so attention, layer norm and
  cross-entropy ran in their slower forms. The arrays are of `float4` now, and
  the stand-in refuses what Metal refused.
- The gradient of a convolution's weights is a product of few elements and long
  sums (8 x 50176 x 9 in the cnn), which one or two blocks of threads made alone.
  Its sums are made in parts, over about 200 blocks, then added.
- Divisions and checked products of `Int` take 32-bit forms where the numbers
  fit, and a kernel's structures of sizes are copied by words, not bytes.

Launches were together already, up to 48 in a command buffer. To see where the
rest goes: `sh bench/ai/gpu/run.sh --profile`, which times each kernel alone,
then the command buffers, then the steps as they are.

### 2026-12-23: training steps on an Apple GPU, level with PyTorch or ahead

On the same M5 Pro, ms a step (`bench/results/2026-12-23-gpu-steps-macos-arm64.md`);
PyTorch's figures are those above, not run again.

| Model | Before | After | PyTorch, MPS |
|---|---|---|---|
| mlp | 0.223 | 0.162 | 0.479 |
| cnn | 3.546 | 0.531 | 0.544 |
| gru | 4.635 | 2.997 | 19.437 |
| lm | 9.574 | 0.950 | 1.854 |
| lm-large | 1553 | 89.700 | not measured |

What did it, the largest first:

- Attention is products and a softmax on Apple GPUs. The fused kernel made its
  scores without the matrix hardware; this alone took lm's step from 9.6 to 1.6
  ms and lm-large's from 1589 to 124. The cost is memory: the weights are kept for the way back, 33 MB a layer at 16 x 8 x
  256 x 256.
- Convolutions, their ways back, pooling and the order of axes found each
  element's place with 64-bit divisions, which these GPUs make in software.
  Kernels in Metal's language do it in 32 bits, and the gradient of a
  convolution's weights is read from the planes instead of rows made for a product.
- Layer norm and softmax give a SIMD group to each row, not a thread.
- A product of few elements is cut in pieces of 16 x 16, and its long sums are
  shared by up to four SIMD groups: 64 x 1024 x 64 in 7.6 us for 29.

The cnn is level, not ahead. What is left: a GRU step launches 400 kernels for
100 cells, and four fifths of lm-large is products.

### 2026-12-23: convolutions on the matrix hardware of an Apple GPU

`bench/results/2026-12-23-gpu-convolutions-macos-arm64.md`. A product over the
windows as rows spends its time writing them: nine times the input for 3 by 3.
Now the input is copied once, padded, with the lines of its channels side by
side, where the windows for one column of the weights are a matrix as they lie;
three products make a piece of the result. 16 filters over 8 x 16 x 128^2: 1149
to 347 us, their gradient 2437 to 422; 112 over 8 x 112 x 64^2: 2131 to 1373,
2.7 billion multiply-adds a millisecond. Few filters over large planes sum in
bands of rows, which fills the GPU: 2399 to 220 us.

Tried and dropped: gathering the windows in a core's own memory (32 KB a core
let one or two blocks run at once), and in the hardware's input registers (an
address for each element cost more than the product). The small CNN's step goes
from 0.52 to 0.45 ms, ahead of PyTorch's recorded 0.54.

### 2026-12-23: what a launch costs after many tensors, and memory kept for them

On the same M5 Pro, dovy at b36eab08 and after. A freed result's block is kept
for the next of its size, in a list that every launch copied out of a map and
back, so a launch's cost grew with the free blocks:

| Free blocks of the size | Before, us a launch | After |
|---|---|---|
| 0 | 1.5 | 1.5 |
| 10000 | 5.8 | 1.7 |
| 50000 | 25.0 | 1.7 |

Freeing 50000 results at once took 288 ms, now 1.5. What is left of a launch
is about 1.5 us of small calls, none of them large.

A block also serves the two sizes below its own now: convolutions with group
norm at 16 sizes of plane peak at 550 MB for 828, still with no block asked for
after the first step. And a copy from the program, which needs a block no
launch uses, asked for a new one whenever the GPU was behind; with 16 MB of its
size waiting it now waits for the oldest: 200 MB for 248 in a program that does
little else. bench/ai/gpu/train.dovy did not change, in time or memory.

`/usr/bin/time -l` counts Metal's memory in "peak memory footprint"; "maximum
resident set size" has only the pages the CPU touched (42 MB of 1057), and
moves with which blocks copies land in, by 30% between runs of one program.
`DOVY_METAL_PROFILE=1` sends each launch alone, so its encoding column is about
ten times a launch's own cost; `batches` keeps launches together.

### 2026-12-23: attention's weights are not kept for the way back

What held the decoder's step at 246 MB: of 229 MB of large blocks live at its
peak, 52 were attention weights saved by the forward pass (one for each query
and key of each head: 9.6 and 3.5 MB a layer) and 19 two temporaries of their
size on the way back. PyTorch saves none: its CPU attention works them out
again. Now `ml`'s attention (`MultiHeadAttention`, the transformer layers,
`scaledDotProductAttention`) does too when there are more than half a million
of them, a few sequences at a time. Each core takes whole sequences from the
product to the result, so the weights stay in its own cache: sharing out each
step apart was 10 to 13% slower on 4 threads, this is even. Smaller ones are
kept, as before.

Nine rounds in shuffled order, peak resident memory and step, medians:

| Benchmark | Threads | Before, MB | After, MB | PyTorch less 780, MB | Step, after / before |
|---|---|---|---|---|---|
| Decoder | 4 | 246 | 201 | 140 | 1.00 |
| Decoder | 1 | 246 | 183 | 124 | 1.01 |
| Sequence model | 4 | 237 | 207 | 145 | 0.99 |
| Sequence model | 1 | 236 | 190 | 132 | 0.99 |

The small and the larger transformer are unchanged (their weights are few, or
their peak is elsewhere). Outputs and gradients are the same bits as before,
with 8 and 16 lanes, on 1 and 4 threads. Test `ml_attention_batches`.

### 2026-12-23: Apple silicon, what the kernels do there, and `DOVY_BLAS`

On an Apple M5 Pro large products reach 0.64 to 0.86 of PyTorch's speed with 6
to 10 cores busy against its 1.3 to 1.9 (the owner's measurements). Read from
the code built for arm64, not measured on a Mac:

- The kernels are what NEON allows: fused multiply-adds are on, the tile is 6
  rows of 4 registers, and its loop is 24 `fmla` a step with all 24 sums and
  the row of `b` in registers. There is no 2 to gain there.
- PyTorch calls Accelerate, which uses the matrix unit of Apple's processors.
- Threads are as many as cores of both kinds, and a loop is cut into two parts
  for each: the last parts can end up on efficiency cores while the others
  wait. Whether they do is for a Mac to say.

`DOVY_BLAS=accelerate` now sends products of a million multiply-adds or more to
Accelerate, off unless asked for, so nothing changes by default. Tried here on
Linux with OpenBLAS (4 threads, best GMAC/s): 246 for our 254 on 2304x512x512,
230 for 194 on `a.t @ b` 512x2304x2048, 137 for 195 on 128x256x256. The code
compiles for macOS and was run on arm64 Linux under emulation; no Mac has run
it. `bench/ai/matmul/blas.sh` measures both sides, and the kernels on the
performance cores alone. Test `tensor_blas`.

### 2026-12-23: small launches on an Apple GPU

A reverse-mode tape launches thousands of small kernels. On an M5 Pro, queued
one after the other (`bench/ai/gpu/launch.dovy`, all figures in
`bench/results/2026-12-23-gpu-launches-macos-arm64.md`):

- An elementwise launch took 1.4 to 1.7 us of the program's time and takes 1.3
  to 1.5: one block of memory for its arguments, messages looked up once.
- The `simdgroup_matrix` kernel took 43 us for 32 x 64 x 64, as long as for
  1024 rows: its loop over the terms is slow and nothing hides it. Metal
  Performance Shaders took 14 us for any small product, nearly all of it the
  program's time, spent making the text that names its kernel. A kernel of ours
  on the same matrix hardware (`matmul2d`) takes 2 us to queue and 5 in all.
- The gradient of a small layer's weight went to a kernel in parts before the
  library was asked: 159 us for 64 x 2304 x 64, now 16.
- Tried and left: tiles of 64 x 32 and 64 x 64 over 1 or 4 SIMD groups (slower
  on small products, level on large ones), storing a tile element by element
  (6 us more a launch than the tensor's own store), parts of 32 to 256 terms
  (128 is best), cutting products of up to 64 pieces in parts (no gain).

`2304 x 512 x 512` was reported at 644 GMAC/s: that is one product waited for.
Queued it ran at 3200 before this and runs at 3560.

## 26 December: convolutions in mixed precision on an Apple GPU

On an M5 Pro, `dev.useMixedPrecision()` makes the convolutions on the cores'
matrix hardware write the input's copy in lines and the weights in `bf16`, and
the products add in `f32`. Forward, input gradient and weight gradient
together, 20 rounds (`f32` then mixed, the same device, waited for once):

| Input | Filters | `f32` | Mixed | Off, RMS (y / input grad / weight grad) |
|---|---|---|---|---|
| 4 x 64 x 64 x 64 | 64 x 3 x 3 | 21.7 ms | 10.1 ms | 0.7% / 0.7% / 1.1% |
| 2 x 128 x 96 x 96 | 128 x 3 x 3 | 72.2 ms | 28.1 ms | 0.7% / 0.5% / 0.6% |
| 8 x 256 x 32 x 32 | 256 x 3 x 3 | 89.4 ms | 36.2 ms | 0.3% / 0.3% / 0.4% |
| 2 x 32 x 256 x 256 | 32 x 3 x 3 | 46.3 ms | 26.9 ms | 0.4% / 0.7% / 0.2% |

A video-generation model of 507 million parameters, whose convolutions took
40% of its GPU time, trained 6 updates from the same seed, back to back with
the switch on and off: updates 2 to 6 took 30.2 s on average instead of 38.9
(29.8, 30.6, 31.2, 29.6, 29.9 against 37.6, 37.1, 41.9, 39.6, 38.6), the first
43.6 s instead of 54.4, and the loss after 6 updates was 1074 against 1077.
Peak memory 20.5 GB against 21.5.

A first try lost every update to a non-finite gradient: the `bf16` copy of the
output's gradient was let go at the end of the block that made it, before the
kernel that reads it was queued, so the next buffer took its memory. It was
right when each launch waited (`DOVY_METAL_PROFILE=1`), which is how it was
found; it is held to the end of the function now.

## 28 December: the sizes from which `bf16` products pay on an Apple GPU

A product in mixed precision first copies its inputs in `bf16`. On an M5 Pro
(all figures in `bench/results/2026-12-28-gpu-mixed-macos-arm64.md`):

- Large products take 0.35 to 0.5 of their `f32` time. Square ones pay from
  just above 256 x 256; at 128 the copies make them 1.4 times as long.
- It pays from ten million multiply-adds plus 64 for each input element
  copied. Past some six million elements in the three matrices they leave the
  GPU's cache: copies cost twice as much, and short sums gain nothing
  (64 products of 256 x 64 x 256 took 1.2 times as long).
- Large products with the left matrix transposed, a weight's gradient, went to
  Metal Performance Shaders in `f32` whatever the switch said. In `bf16` they
  take 0.4 to 0.67 of that.
- Two large models' steps in mixed precision: 14.2 to 10.8 ms (perceptron of
  4096 units), 79.5 to 61.3 ms (transformer of 6 blocks of 512).
- PyTorch 2.16 in mixed precision is still ahead on those two: 8.8 and 54.7 ms
  against 10.8 and 62.1. Not looked into; Dovy copies a weight again for each
  product that reads it.
