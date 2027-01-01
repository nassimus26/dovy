// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the GPU form of the gpu package's own kernels (src/std/gpu/kernels.dovy)
// with each block's threads at once, and prints what
// tests/conformance/run/gpu_own_kernels.dovy prints on the CPU fallback:
// src/compiler-rs/dovy_cli/tests/gpu.rs compares the two.
#include <math.h>
#include "block_threads.h"

void matmulTiles(float *, long, float *, long, float *, long, long, long, long, long, long *);
void softmaxRowTiles(float *, long, float *, long, long, long, long *);
void layerNormRowTiles(float *, long, float *, long, float *, long, float *, long, long, float, long, long *);

enum { M = 37, K = 29, N = 21, ROWS = 3, COLS = 150 };
static long failed = 0;
static float a[M * K], b[K * N], c[M * N];
static float x[ROWS * COLS], y[ROWS * COLS], z[ROWS * COLS], gam[COLS], bet[COLS];
static int tiles;
static void runMatmul(void) { matmulTiles(a, M * K, b, K * N, c, M * N, M, K, N, tiles * 256, &failed); }
static void runSoftmax(void) { softmaxRowTiles(x, ROWS * COLS, y, ROWS * COLS, COLS, ROWS * 64, &failed); }
static void runNorm(void) {
    layerNormRowTiles(x, ROWS * COLS, gam, COLS, bet, COLS, z, ROWS * COLS, COLS, 1e-5f, ROWS * 64, &failed);
}

static const char *yes(int b) { return b ? "true" : "false"; }

int main(void) {
    for (int i = 0; i < M * K; i++) a[i] = (float)(i % 11) * 0.25f - 1.0f;
    for (int i = 0; i < K * N; i++) b[i] = (float)(i % 5) * 0.5f - 0.75f;
    tiles = ((M + 15) / 16) * ((N + 15) / 16);
    launch(tiles * 256, 256, runMatmul);
    int same = 1;
    for (int r = 0; r < M; r++)
        for (int col = 0; col < N; col++) {
            float s = 0;
            for (int p = 0; p < K; p++) s += a[r * K + p] * b[p * N + col];
            same = same && s == c[r * N + col];
        }
    printf("matmul as a loop: %s, c[0] = %.9g, c[last] = %.9g\n", yes(same), c[0], c[M * N - 1]);

    for (int i = 0; i < ROWS * COLS; i++) x[i] = (float)(i % 13) * 0.3f - 2.0f;
    launch(ROWS * 64, 64, runSoftmax);
    double worst = 0;
    for (int r = 0; r < ROWS; r++) {
        float top = x[r * COLS];
        for (int j = 0; j < COLS; j++) top = fmaxf(top, x[r * COLS + j]);
        double sum = 0;
        for (int j = 0; j < COLS; j++) sum += exp((double)(x[r * COLS + j] - top));
        for (int j = 0; j < COLS; j++) {
            double want = exp((double)(x[r * COLS + j] - top)) / sum;
            worst = fmax(worst, fabs(y[r * COLS + j] - want) / want);
        }
    }
    printf("softmax within 1e-5: %s\n", yes(worst < 1e-5));

    for (int j = 0; j < COLS; j++) {
        gam[j] = 1.0f + (float)(j % 3) * 0.5f;
        bet[j] = (float)(j % 4) * 0.25f;
    }
    launch(ROWS * 64, 64, runNorm);
    double off = 0;
    for (int r = 0; r < ROWS; r++) {
        double mean = 0, v = 0;
        for (int j = 0; j < COLS; j++) mean += x[r * COLS + j];
        mean /= COLS;
        for (int j = 0; j < COLS; j++) v += (x[r * COLS + j] - mean) * (x[r * COLS + j] - mean);
        double inv = 1.0 / sqrt(v / COLS + 1e-5);
        for (int j = 0; j < COLS; j++)
            off = fmax(off, fabs(z[r * COLS + j] - ((x[r * COLS + j] - mean) * inv * gam[j] + bet[j])));
    }
    printf("layer norm within 1e-5: %s\nfailed %ld\n", yes(off < 1e-5), failed);
    return 0;
}
