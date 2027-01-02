// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the variants for CUDA and ROCm of tests/gpu/groups.dovy on the CPU,
// each block's threads at once, with what a warp or a wave of WIDTH threads
// has (`gpu.cuda`, `gpu.rocm`) made of a block's barrier: every thread leaves
// its number, and reads those of the others. So it checks what the kernels and
// the functions of the packages compute, not the GPU's instructions.
// src/compiler-rs/dovy_cli/tests/gpu.rs compares what it prints with the
// portable kernel's.
#include "block_threads.h"

static float numbers[256];
static long bits[256];
static int here(void) { return dovy_regs[0][0]; }
static int group(void) { return here() / WIDTH * WIDTH; }

static float read_at(float x, int lane) {
    numbers[here()] = x;
    dovy_barrier();
    float v = numbers[group() + lane];
    dovy_barrier();
    return v;
}
static long votes(int a) {
    bits[here()] = (a & 255) != 0;
    dovy_barrier();
    long v = 0;
    for (int i = 0; i < WIDTH; i++) v |= bits[group() + i] << i;
    dovy_barrier();
    return v;
}
static const unsigned long ALL = WIDTH == 64 ? ~0ul : (1ul << (WIDTH % 64)) - 1;

long dovy_own_lane(void) { return here() % WIDTH; }
long dovy_own_laneCount(void) { return WIDTH; }
long dovy_own_warp(void) { return here() / WIDTH; }
float dovy_own_shuffle(float x, long lane) { return read_at(x, (int)lane); }
float dovy_own_shuffleXor(float x, long mask) { return read_at(x, here() % WIDTH ^ (int)mask); }
float dovy_own_readLane(float x, long lane) { return read_at(x, (int)lane); }
float dovy_own_readFirst(float x) { return read_at(x, 0); }
long dovy_own_ballot(int a) { return votes(a); }
long dovy_own_countIf(int a) { return __builtin_popcountl((unsigned long)votes(a)); }
unsigned char dovy_own_any(int a) { return votes(a) != 0; }
unsigned char dovy_own_all(int a) { return (unsigned long)votes(a) == ALL; }

void KERNEL(float *, long, float *, long, long, long *);
static long failed = 0;
static float xs[320], out[30];
static void run(void) { KERNEL(xs, 320, out, 30, 320, &failed); }

int main(void) {
    for (int i = 0; i < 320; i++)
        xs[i] = (float)((i * 37 + 11) % 101 - (i / 64 == 3 ? 0 : 50) + (i / 64 == 4 ? -60 : 1));
    launch(320, 64, run);
    for (int b = 0; b < 5; b++) {
        for (int i = 0; i < 6; i++) printf("%s%.9g", i ? ", " : "[", out[b * 6 + i]);
        printf("]\n");
    }
    printf("failed %ld\n", failed);
    return 0;
}
