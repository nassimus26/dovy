// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the GPU form of the gpu package's attention kernels (forward, then
// the two backward kernels) with each block's threads at once, and prints
// what tests/conformance/run/gpu_attention.dovy prints on the CPU
// fallback: src/compiler-rs/dovy_cli/tests/gpu.rs compares the two.
#include <math.h>
#include <stdlib.h>
#include "block_threads.h"

// `gpu.AttentionShape`.
typedef struct { long seqQ, seqK, dim, heads, causal, q[3], k[3], o[3], masked, m[4]; } Shape;

void attentionRows(float *, long, float *, long, float *, long, float *, long, float *, long, float *, long, Shape,
                   float, long, long *);
void attentionGradRows(float *, long, float *, long, float *, long, float *, long, float *, long, float *, long,
                       float *, long, float *, long, float *, long, Shape, float, long, long *);
void attentionGradKeys(float *, long, float *, long, float *, long, float *, long, float *, long, float *, long,
                       float *, long, float *, long, float *, long, Shape, float, long, long *);

static long failed = 0;
static float *q, *k, *v, *g, *o, *lse, *dq, *dk, *dv, *delta;
static long H, SQ, SK, D, C, NQ, NK;
static float scale;
static Shape S;
static void runForward(void) { attentionRows(q, NQ, k, NK, v, NK, o, NQ, lse, H * SQ, q, NQ, S, scale, H * SQ * 64, &failed); }
static void runRows(void) {
    attentionGradRows(q, NQ, k, NK, v, NK, o, NQ, lse, H * SQ, g, NQ, q, NQ, dq, NQ, delta, H * SQ, S, scale,
                      H * SQ * 64, &failed);
}
static void runKeys(void) {
    attentionGradKeys(q, NQ, k, NK, v, NK, lse, H * SQ, g, NQ, q, NQ, delta, H * SQ, dk, NK, dv, NK, S, scale,
                      H * SK * 64, &failed);
}

static float *values(long n, long seed) {
    float *out = malloc(sizeof(float) * (n ? n : 1));
    for (long i = 0; i < n; i++) out[i] = (float)((i * seed + 7) % 23) / 23.0f - 0.5f;
    return out;
}

static double worst(const float *got, const double *want, long n) {
    double w = 0;
    for (long i = 0; i < n; i++) w = fmax(w, fabs(got[i] - want[i]) / fmax(1.0, fabs(want[i])));
    return w;
}

static void check(long heads, long sq, long sk, long dim, int causal) {
    H = heads; SQ = sq; SK = sk; D = dim; C = causal; NQ = heads * sq * dim; NK = heads * sk * dim;
    scale = 1.0f / sqrtf((float)dim);
    S = (Shape){sq, sk, dim, 1, causal, {dim, 0, sq * dim}, {dim, 0, sk * dim}, {dim, 0, sq * dim}};
    q = values(NQ, 5); k = values(NK, 11); v = values(NK, 17); g = values(NQ, 3);
    o = calloc(NQ, 4); lse = calloc(heads * sq, 4); dq = calloc(NQ, 4); dk = calloc(NK, 4); dv = calloc(NK, 4);
    delta = calloc(heads * sq, 4);
    launch(heads * sq * 64, 64, runForward);
    launch(heads * sq * 64, 64, runRows);
    launch(heads * sk * 64, 64, runKeys);
    double sc = 1.0 / sqrt((double)dim);
    double *ro = calloc(NQ, 8), *rq = calloc(NQ, 8), *rk = calloc(NK, 8), *rv = calloc(NK, 8), *p = calloc(sk, 8);
    for (long h = 0; h < heads; h++)
        for (long i = 0; i < sq; i++) {
            long last = causal ? (sk - 1 < i + sk - sq ? sk - 1 : i + sk - sq) : sk - 1;
            if (last < 0) continue;
            const float *qi = q + (h * sq + i) * dim, *gi = g + (h * sq + i) * dim;
            double top = -1e300, sum = 0, dRow = 0;
            for (long j = 0; j <= last; j++) {
                double s = 0;
                for (long e = 0; e < dim; e++) s += (double)qi[e] * k[(h * sk + j) * dim + e];
                p[j] = s * sc;
                top = fmax(top, p[j]);
            }
            for (long j = 0; j <= last; j++) sum += (p[j] = exp(p[j] - top));
            for (long j = 0; j <= last; j++) {
                p[j] /= sum;
                for (long e = 0; e < dim; e++) ro[(h * sq + i) * dim + e] += p[j] * v[(h * sk + j) * dim + e];
            }
            for (long e = 0; e < dim; e++) dRow += (double)gi[e] * ro[(h * sq + i) * dim + e];
            for (long j = 0; j <= last; j++) {
                double dp = 0;
                for (long e = 0; e < dim; e++) dp += (double)gi[e] * v[(h * sk + j) * dim + e];
                double ds = p[j] * (dp - dRow) * sc;
                for (long e = 0; e < dim; e++) {
                    rq[(h * sq + i) * dim + e] += ds * k[(h * sk + j) * dim + e];
                    rk[(h * sk + j) * dim + e] += ds * qi[e];
                    rv[(h * sk + j) * dim + e] += p[j] * gi[e];
                }
            }
        }
    int ok = worst(o, ro, NQ) < 2e-5 && worst(dq, rq, NQ) < 2e-5 && worst(dk, rk, NK) < 2e-5 && worst(dv, rv, NK) < 2e-5;
    printf("heads %ld, %ld queries, %ld keys, dim %ld, causal %s: within 2e-5: %s\n", heads, sq, sk, dim,
           causal ? "true" : "false", ok ? "true" : "false");
}

int main(void) {
    check(2, 5, 37, 72, 0);
    check(2, 37, 37, 16, 1);
    check(1, 9, 4, 128, 1);
    printf("failed %ld\n", failed);
    return 0;
}
