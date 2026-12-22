// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the GPU form of the kernels of tests/conformance/run/gpu_shared.dovy
// on the CPU, as harness.c does for gpu_kernels.dovy, but with each
// block's threads running at once, one POSIX thread each, so that the
// kernels' barriers (`thread.sync()`, here `dovy_barrier`) are real ones
// and their shared arrays are shared. crates/dovy_cli/tests/gpu.rs
// compares what it prints with the CPU fallback.
#include <pthread.h>
#include <stdio.h>

static _Thread_local int g[4][3]; /* tid, ctaid, ntid, nctaid, by axis */
#define REG(name, i, axis, a) int dovy_sreg_##name##_##axis(void) { return g[i][a]; }
REG(tid, 0, x, 0) REG(tid, 0, y, 1) REG(tid, 0, z, 2)
REG(ctaid, 1, x, 0) REG(ctaid, 1, y, 1) REG(ctaid, 1, z, 2)
REG(ntid, 2, x, 0) REG(ntid, 2, y, 1) REG(ntid, 2, z, 2)
REG(nctaid, 3, x, 0) REG(nctaid, 3, y, 1) REG(nctaid, 3, z, 2)

static pthread_barrier_t barrier;
void dovy_barrier(void) { pthread_barrier_wait(&barrier); }

void blockSums(float *, long, float *, long, long, long *);
void reverseBlocks(long *, long, long *, long, long, long *);
void ownSlots(long *, long, long, long *);

typedef void (*Call)(void);
struct Run { int t, b, bl, nb; Call call; };
static void *one(void *p) {
    struct Run *r = p;
    for (int a = 0; a < 3; a++) { g[0][a] = 0; g[1][a] = 0; g[2][a] = 1; g[3][a] = 1; }
    g[0][0] = r->t; g[1][0] = r->b; g[2][0] = r->bl; g[3][0] = r->nb;
    r->call();
    return NULL;
}

/* Runs `call` for `threads` threads in blocks of `bl`, a block at a time. */
static void launch(int threads, int bl, Call call) {
    int nb = (threads + bl - 1) / bl;
    pthread_t ts[256];
    struct Run rs[256];
    pthread_barrier_init(&barrier, NULL, bl);
    for (int b = 0; b < nb; b++) {
        for (int t = 0; t < bl; t++) {
            rs[t] = (struct Run){t, b, bl, nb, call};
            pthread_create(&ts[t], NULL, one, &rs[t]);
        }
        for (int t = 0; t < bl; t++) pthread_join(ts[t], NULL);
    }
    pthread_barrier_destroy(&barrier);
}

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
