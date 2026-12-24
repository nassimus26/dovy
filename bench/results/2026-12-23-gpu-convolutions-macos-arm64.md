# Convolutions on an Apple GPU, 2026-12-23

Machine: Apple M5 Pro, 24 GB, macOS 26.7.2, other work running beside (load 7 to 8). dovy 0.5.0. Before: the library of a8017af9; after: this branch. Two runs of each of `bench/ai/gpu/conv.dovy`, in turns; the better of the two. Windows of 3 by 3, stride 1, padding 1. Microseconds, queued.

| Input, filters | Forward, before | after | Weights' gradient, before | after | All the way back, before | after |
|---|---|---|---|---|---|---|
| 8 x 1 x 256^2, 3 filters | 204 | 143 | 2399 | 220 | 2465 | 299 |
| 8 x 3 x 256^2, 16 | 1028 | 595 | 2781 | 752 | 3759 | 1701 |
| 8 x 16 x 128^2, 4 | 305 | 303 | 682 | 402 | 1066 | 548 |
| 8 x 16 x 128^2, 16 | 1149 | 347 | 2437 | 422 | 3694 | 738 |
| 8 x 28 x 64^2, 28 | 862 | 165 | 1736 | 212 | 2688 | 347 |
| 8 x 56 x 64^2, 56 | 901 | 447 | 961 | 523 | 1639 | 942 |
| 8 x 84 x 64^2, 84 | 1415 | 802 | 1630 | 951 | 2814 | 1720 |
| 8 x 112 x 64^2, 112 | 2131 | 1373 | 2444 | 1604 | 4268 | 2942 |
| 8 x 128 x 16^2, 128 | 192 | 191 | 231 | 219 | 349 | 337 |

Group norm of 8 x 64 x 64^2 in 8 groups: 614 before, 260 after; its way back 621 and 230.

The small CNN of `bench/ai/gpu/train.dovy`, ms a step, three runs in turns: 0.521, 0.521, 0.522 before; 0.448, 0.468, 0.450 after. PyTorch 2.16.0 on MPS took 0.544 on this machine earlier the same day. The mlp, gru and lm did not change beyond 3%.
