# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""PyTorch side of matmul.dovy: AI_THREADS sets the thread count."""
import torch, time, os, sys
torch.set_num_threads(int(os.environ.get("AI_THREADS","4")))
shapes = [[2048, 512, 2048], [1024, 64, 256], [1024, 256, 64], [128, 784, 256], [128, 256, 128], [2048, 512, 512], [256, 256, 256], [64, 64, 64], [4096, 72, 16], [512, 512, 512], [1000,1000,1000]]
for m,k,n in shapes:
  for mode in (0,1):
    a=torch.randn(m,k); b=torch.randn(n,k) if mode else torch.randn(k,n)
    reps=max(3,min(2000,2000000000//(m*k*n))); best=1e9
    for _ in range(reps):
        t=time.perf_counter(); c = a@b.t() if mode else a@b; best=min(best,time.perf_counter()-t)
    print(f"{m}x{k}x{n} {'a@b.t' if mode else 'a@b'} {m*k*n/best/1e9:.1f} GMAC/s {best*1000:.3f} ms")
