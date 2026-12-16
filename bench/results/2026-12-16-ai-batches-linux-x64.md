# The largest batch that fits, 2026-12-16

Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.30GHz); Dovy dovy 0.2.0, PyTorch 2.15.0+cu132 on every core. Each run trains 3 steps; peak memory is the process's maximum resident set. A batch marked + is all the training data: the model fits more.

| Model | 512 MB: Dovy | 512 MB: PyTorch | 1024 MB: Dovy | 1024 MB: PyTorch | 2048 MB: Dovy | 2048 MB: PyTorch |
|---|---|---|---|---|---|---|
| mlp (samples) | 8192+ | none | 8192+ | 8192+ | 8192+ | 8192+ |
| cnn (images) | 1024 | none | 2048 | 2048 | 4096+ | 4096+ |
| lm (windows of 64 tokens) | 256 | none | 512 | 256 | 1024+ | 1024+ |

## Peak memory by batch

| Model | Batch | Dovy MB | PyTorch MB | Dovy step ms | PyTorch step ms |
|---|---|---|---|---|---|
| mlp | 128 | 56 | 780 | 6 | 3 |
| mlp | 256 | 56 | 784 | 9 | 5 |
| mlp | 512 | 57 | 783 | 15 | 4 |
| mlp | 1024 | 64 | 786 | 24 | 5 |
| mlp | 2048 | 78 | 783 | 36 | 8 |
| mlp | 4096 | 111 | 787 | 70 | 15 |
| mlp | 8192 | 179 | 796 | 177 | 26 |
| cnn | 64 | 255 | 814 | 19 | 122 |
| cnn | 128 | 265 | 820 | 37 | 267 |
| cnn | 256 | 281 | 836 | 86 | 384 |
| cnn | 512 | 285 | 836 | 217 | 359 |
| cnn | 1024 | 403 | 858 | 573 | 386 |
| cnn | 2048 | 750 | 921 | 1244 | 131 |
| cnn | 4096 | 1473 | 1079 | 2886 | 311 |
| lm | 16 | 38 | 794 | 44 | 10 |
| lm | 32 | 44 | 796 | 82 | 18 |
| lm | 64 | 79 | 805 | 178 | 32 |
| lm | 128 | 152 | 826 | 321 | 56 |
| lm | 256 | 293 | 911 | 736 | 103 |
| lm | 512 | 560 | 1071 | 1817 | 235 |
| lm | 1024 | 1105 | 1378 | 3637 | 457 |
