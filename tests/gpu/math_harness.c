// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the GPU form of the kernels of tests/conformance/run/gpu_math.dovy
// on the CPU, as harness.c does for gpu_kernels.dovy: linked with their
// LLVM IR (`X.host.ll`), which carries the compiler's GPU math library in
// place of the C library. src/compiler-rs/dovy_cli/tests/gpu.rs compares what it
// prints with the CPU fallback, within the tolerances of chapter 27.
#include <stdio.h>

static int g[4][3]; /* tid, ctaid, ntid, nctaid, by axis */
#define REG(name, i, axis, a) int dovy_sreg_##name##_##axis(void) { return g[i][a]; }
REG(tid, 0, x, 0) REG(tid, 0, y, 1) REG(tid, 0, z, 2)
REG(ctaid, 1, x, 0) REG(ctaid, 1, y, 1) REG(ctaid, 1, z, 2)
REG(ntid, 2, x, 0) REG(ntid, 2, y, 1) REG(ntid, 2, z, 2)
REG(nctaid, 3, x, 0) REG(nctaid, 3, y, 1) REG(nctaid, 3, z, 2)

void activations(float *, long, float *, long, long, long *);
void science(double *, long, double *, long, long, long *);

#define LAUNCH(threads, block, call) do { \
    int bl = (block); int nb = ((threads) + bl - 1) / bl; \
    for (int a = 0; a < 3; a++) { g[0][a] = 0; g[1][a] = 0; g[2][a] = 1; g[3][a] = 1; } \
    g[2][0] = bl; g[3][0] = nb; \
    for (int b = 0; b < nb; b++) for (int t = 0; t < bl; t++) { g[0][0] = t; g[1][0] = b; call; } \
} while (0)

int main(void) {
    long failed = 0;
    float small[8] = {-3.5f, -1.25f, -0.5f, 0.0f, 0.03125f, 0.75f, 2.0f, 6.5f};
    float out[32] = {0};
    LAUNCH(8, 4, activations(small, 8, out, 32, 8, &failed));
    for (int i = 0; i < 32; i++) printf("%s%.9g", i ? ", " : "[", out[i]);
    printf("]\n");
    double wide[11] = {-7.25, -2.0, -0.875, -0.1, 0.0, 0.3, 0.5, 1.0, 2.5, 4.75, 7.5};
    double res[132] = {0};
    LAUNCH(11, 8, science(wide, 11, res, 132, 11, &failed));
    for (int i = 0; i < 132; i++) printf("%s%.17g", i ? ", " : "[", res[i]);
    printf("]\nfailed %ld\n", failed);
    return 0;
}
