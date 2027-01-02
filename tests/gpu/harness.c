// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the GPU form of the kernels of tests/conformance/run/gpu_kernels.dovy
// on the CPU: linked with their LLVM IR (`X.host.ll`, which reads the
// thread registers through the functions below), it loops over the blocks
// and threads a GPU would run, with the arguments `Device.run` packs.
// src/compiler-rs/dovy_cli/tests/gpu.rs compares what it prints with the CPU
// fallback of the launchers.
#include <stdio.h>

static int g[4][3]; /* tid, ctaid, ntid, nctaid, by axis */
#define REG(name, i, axis, a) int dovy_sreg_##name##_##axis(void) { return g[i][a]; }
REG(tid, 0, x, 0) REG(tid, 0, y, 1) REG(tid, 0, z, 2)
REG(ctaid, 1, x, 0) REG(ctaid, 1, y, 1) REG(ctaid, 1, z, 2)
REG(ntid, 2, x, 0) REG(ntid, 2, y, 1) REG(ntid, 2, z, 2)
REG(nctaid, 3, x, 0) REG(nctaid, 3, y, 1) REG(nctaid, 3, z, 2)

void saxpy(float, float *, long, float *, long, long, long *);
void collatz(long *, long, long *, long, long, long *);
void places(long *, long, long, long *);
void rowSums(double *, long, long, double *, long, long, long *);
void outOfRange(int *, long, long, long *);

#define LAUNCH(threads, block, call) do { \
    int bl = (block); int nb = ((threads) + bl - 1) / bl; \
    for (int a = 0; a < 3; a++) { g[0][a] = 0; g[1][a] = 0; g[2][a] = 1; g[3][a] = 1; } \
    g[2][0] = bl; g[3][0] = nb; \
    for (int b = 0; b < nb; b++) for (int t = 0; t < bl; t++) { g[0][0] = t; g[1][0] = b; call; } \
} while (0)

int main(void) {
    long failed = 0;
    float x[5] = {1, 2, 3, 4, 5}, y[5] = {10, 20, 30, 40, 50};
    LAUNCH(5, 2, saxpy(2.0f, x, 5, y, 5, 5, &failed));
    printf("[%.9g, %.9g, %.9g, %.9g, %.9g]\n", y[0], y[1], y[2], y[3], y[4]);
    long starts[5] = {1, 6, 7, 27, 97}, steps[5] = {0};
    LAUNCH(5, 256, collatz(starts, 5, steps, 5, 5, &failed));
    printf("[%ld, %ld, %ld, %ld, %ld]\n", steps[0], steps[1], steps[2], steps[3], steps[4]);
    double m[12], sums[3];
    for (int i = 0; i < 12; i++) m[i] = i;
    LAUNCH(3, 256, rowSums(m, 12, 4, sums, 3, 3, &failed));
    printf("[%.17g, %.17g, %.17g]\n", sums[0], sums[1], sums[2]);
    long p[7] = {0};
    LAUNCH(7, 3, places(p, 7, 7, &failed));
    printf("[%ld, %ld, %ld, %ld, %ld, %ld, %ld]\n", p[0], p[1], p[2], p[3], p[4], p[5], p[6]);
    printf("failed %ld\n", failed);
    int small[4] = {0};
    LAUNCH(4, 256, outOfRange(small, 4, 4, &failed));
    printf("kernel `outOfRange` failed in thread %ld\n", failed - 1);
    printf("[%d, %d, %d, %d]\n", small[0], small[1], small[2], small[3]);
    return 0;
}
