# Mixed precision on an Apple GPU, 2026-12-28

Machine: Apple M5 Pro, 24 GB, macOS 26.7.2, other work running beside (load 8 to 17). dovy 0.5.3.

## Single products

`bench/ai/gpu/mixed.dovy`, 9 rounds of about 10 ms a side, `f32` and mixed in turns; two runs. Microseconds for one product queued among many; then mixed over `f32`, the median of the rounds' ratios, with `bf16` for every size (`DOVY_METAL_MIXED=always`) and as `dev.useMixedPrecision()` chooses. `left` and `right` say which matrix is stored transposed; `8*` is a batch of 8. None of these shapes was used to choose the rule. A product left in `f32` gives the noise: 0.99 to 1.06.

| m x k x n | `f32`, us | As chosen, us | Always, two runs | As chosen, two runs |
|---|---|---|---|---|
| 200x200x200 | 8 | 8 | 1.12, 1.16 | 0.99, 1 |
| 280x280x280 | 16.6 | 11.1 | 0.67, 0.66 | 0.67, 0.67 |
| 448x448x448 | 35.5 | 18.1 | 0.53, 0.53 | 0.51, 0.53 |
| 640x320x640 | 43.4 | 20.4 | 0.47, 0.47 | 0.47, 0.48 |
| 96x768x768 | 25.6 | 23.7 | 0.93, 0.93 | 0.93, 0.93 |
| 384x768x3072 | 262.4 | 119.6 | 0.46, 0.46 | 0.46, 0.49 |
| 768x3072x384 | 308.9 | 133.5 | 0.42, 0.42 | 0.43, 0.47 |
| 1536x768x768 | 261.3 | 111.7 | 0.43, 0.44 | 0.43, 0.46 |
| 1536x24x1536 | 27.4 | 25.7 | 0.94, 0.9 | 0.94, 0.94 |
| 128x128x4096 | 23.9 | 18.5 | 0.78, 0.77 | 0.77, 0.78 |
| 12*128x64x128 | 8.4 | 8.4 | 1.1, 1.13 | 0.99, 1 |
| 12*256x64x256 | 19.4 | 17.7 | 0.91, 0.9 | 0.91, 0.92 |
| 48*256x64x256 | 64.1 | 69.2 | 1.01, 1.08 | 1.06, 1.02 |
| 20*512x64x512 | 100.5 | 100.5 | 1, 1.12 | 1, 0.99 |
| 40*512x64x512 | 217.5 | 227.2 | 1.24, 1.27 | 1.04, 1 |
| 12*1024x64x1024 | 247.5 | 248.4 | 1.04, 0.99 | 1.01, 1.04 |
| 8*1024x128x1024 | 297.7 | 199.4 | 0.67, 0.68 | 0.67, 0.69 |
| 24*384x96x384 | 99.9 | 83.5 | 0.79, 0.8 | 0.84, 0.83 |
| 48*384x384x64 | 195.1 | 193.4 | 1.5, 1.55 | 0.99, 1.03 |
| 768x1536x768 left | 300.8 | 118.5 | 0.39, 0.39 | 0.39, 0.41 |
| 3072x1536x768 left | 1023.3 | 473.1 | 0.45, 0.46 | 0.46, 0.46 |
| 192x1536x192 left | 27.9 | 28.2 | 0.95, 1.01 | 1.02, 1.01 |
| 384x4096x384 left | 223.3 | 114.8 | 0.5, 0.52 | 0.51, 0.51 |
| 1536x768x768 right | 255.9 | 110.3 | 0.42, 0.43 | 0.43, 0.45 |

## Training steps, Dovy and PyTorch

`bench/ai/gpu/compare.py`, 4 rounds, a process for each figure, the four taking turns. PyTorch 2.16.0 on MPS with its fused AdamW; mixed is `autocast` to `bf16`. The two draw different first weights, so their losses are not to be compared; each agrees with its own CPU run.

| Model | | Step, ms | The rounds | First step, ms | Peak memory, MB | Loss |
|---|---|---|---|---|---|---|
| mlp | Dovy | 0.158 | 0.154 to 0.162 | 31 | 114 | 0.2491 |
| mlp | PyTorch | 0.502 | 0.483 to 0.534 | 127 | 353 | 0.1580 |
| mlp | Dovy, mixed | 0.154 | 0.150 to 0.159 | 48 | 114 | 0.2462 |
| mlp | PyTorch, mixed | 0.599 | 0.574 to 0.626 | 131 | 355 | 0.1624 |
| cnn | Dovy | 0.452 | 0.449 to 0.454 | 79 | 119 | 1.5373 |
| cnn | PyTorch | 0.585 | 0.578 to 0.596 | 136 | 387 | 1.4993 |
| cnn | Dovy, mixed | 0.454 | 0.452 to 0.456 | 68 | 118 | 1.5373 |
| cnn | PyTorch, mixed | 0.708 | 0.630 to 0.717 | 147 | 360 | 1.4996 |
| gru | Dovy | 3.094 | 3.087 to 3.122 | 42 | 131 | 2.1641 |
| gru | PyTorch | 29.628 | 24.433 to 30.716 | 200 | 382 | 2.1651 |
| gru | Dovy, mixed | 3.154 | 3.140 to 3.165 | 74 | 135 | 2.1641 |
| gru | PyTorch, mixed | 32.635 | 31.758 to 33.154 | 202 | 375 | 2.1652 |
| lm | Dovy | 0.999 | 0.990 to 1.014 | 46 | 124 | 2.1903 |
| lm | PyTorch | 2.926 | 2.717 to 3.186 | 186 | 369 | 3.1355 |
| lm | Dovy, mixed | 1.004 | 0.991 to 1.012 | 65 | 125 | 2.1903 |
| lm | PyTorch, mixed | 3.485 | 3.306 to 3.562 | 189 | 371 | 3.1357 |
| mlp-large | Dovy | 25.498 | 25.219 to 26.314 | 192 | 751 | 2.1113 |
| mlp-large | PyTorch | 25.077 | 24.303 to 25.712 | 160 | 1487 | 2.0279 |
| mlp-large | Dovy, mixed | 10.781 | 10.685 to 11.072 | 770 | 806 | 2.1098 |
| mlp-large | PyTorch, mixed | 8.785 | 8.627 to 8.790 | 165 | 1490 | 1.9866 |
| lm-large | Dovy | 143.195 | 142.340 to 145.386 | 459 | 1741 | 5.3015 |
| lm-large | PyTorch | 137.898 | 133.905 to 143.200 | 259 | 2625 | 4.7452 |
| lm-large | Dovy, mixed | 62.095 | 60.040 to 63.725 | 1095 | 1787 | 5.3005 |
| lm-large | PyTorch, mixed | 54.717 | 52.916 to 54.940 | 241 | 1596 | 4.7454 |

Dovy loses in mixed precision on the two large models (1.23 and 1.13 times PyTorch's step), in the first step there (0.8 and 1.1 s against 0.2: it checks the `bf16` kernels against `f32` first), and in memory on the large transformer in mixed precision. In `f32` the large models differ by less than the runs do.

## What choosing by size changed

The library before this change and after, mixed precision, 4 rounds in turns, median ms a step: mlp-large 14.24 and 10.77, lm-large 79.5 and 61.3. In `f32` nothing changed beyond the noise.
