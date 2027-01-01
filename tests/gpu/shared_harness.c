// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the GPU form of the kernels of tests/conformance/run/gpu_shared.dovy
// on the CPU, as harness.c does for gpu_kernels.dovy, but with each
// block's threads running at once, one POSIX thread each, so that the
// kernels' barriers (`thread.sync()`, here `dovy_barrier`) are real ones
// and their shared arrays are shared. src/compiler-rs/dovy_cli/tests/gpu.rs
// compares what it prints with the CPU fallback.
#include "block_threads.h"

void blockSums(float *, long, float *, long, long, long *);
void reverseBlocks(long *, long, long *, long, long, long *);
void ownSlots(long *, long, long, long *);

static long failed = 0;
static float xs[256], sums[4];
static long ints[16], rev[16], own[8];
static void runSums(void) { blockSums(xs, 200, sums, 4, 256, &failed); }
static void runReverse(void) { reverseBlocks(ints, 16, rev, 16, 16, &failed); }
static void runOwn(void) { ownSlots(own, 8, 8, &failed); }

int main(void) {
    for (int i = 0; i < 200; i++) xs[i] = (float)(i % 7) * 0.5f;
    launch(256, 64, runSums);
    printf("[%.9g, %.9g, %.9g, %.9g]\n", sums[0], sums[1], sums[2], sums[3]);
    for (int i = 0; i < 16; i++) ints[i] = i + 1;
    launch(16, 8, runReverse);
    for (int i = 0; i < 16; i++) printf("%s%ld", i ? ", " : "[", rev[i]);
    printf("]\n");
    launch(8, 4, runOwn);
    for (int i = 0; i < 8; i++) printf("%s%ld", i ? ", " : "[", own[i]);
    printf("]\nfailed %ld\n", failed);
    return 0;
}
