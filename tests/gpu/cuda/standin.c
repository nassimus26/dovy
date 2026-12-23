// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A stand-in for the CUDA driver (`libcuda.so.1`) that plays one GPU on the
// CPU, for crates/dovy_cli/tests/gpu.rs: `gpu.Device.openCuda()` finds it
// through LD_LIBRARY_PATH. A module must be PTX with the kernel's entry; a
// launch runs the kernel's host form (its LLVM IR built for the CPU,
// `name.host.ll`, linked into this library), which `dispatch.h`, written by
// the test from the kernels' signatures, calls with the arguments packed.
//
// Launches wait in a queue, their arguments copied, and run when the driver
// would have to have run them: at a wait or a copy. So a program that reads
// or frees memory too early computes something else. New memory holds
// anything but zeros. It is not CUDA: that the PTX is right is `ptxas`'s to
// say, and how fast it runs a GPU's. With DOVY_CUBLAS_LIBRARY naming it, it
// is cuBLAS too.
//
// Like the driver it takes calls from any thread, one at a time: its one
// queue is shared by every context, in the order of the launches.
//
// It is HIP and rocBLAS as well (`DOVY_HIP_LIBRARY`,
// `DOVY_ROCBLAS_LIBRARY`), a gfx90a GPU: a module is then one of the
// kernel's AMD code objects, the one for that architecture.
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ucontext.h>

static int regs[4][3]; /* tid, ctaid, ntid, nctaid, by axis */
#define REG(name, i, axis, a) int dovy_sreg_##name##_##axis(void) { return regs[i][a]; }
REG(tid, 0, x, 0) REG(tid, 0, y, 1) REG(tid, 0, z, 2)
REG(ctaid, 1, x, 0) REG(ctaid, 1, y, 1) REG(ctaid, 1, z, 2)
REG(ntid, 2, x, 0) REG(ntid, 2, y, 1) REG(ntid, 2, z, 2)
REG(nctaid, 3, x, 0) REG(nctaid, 3, y, 1) REG(nctaid, 3, z, 2)

/* `int dispatch(const char *name, void **a)`, which calls the kernel, or
   says it knows none; `sizes(name, out)` gives its arguments' sizes and
   their count; `syncs(name)` whether it has a barrier. */
#include "dispatch.h"

enum { OK = 0, INVALID_VALUE = 1, OUT_OF_MEMORY = 2, INVALID_PTX = 218, NOT_FOUND = 500 };
enum { MOST = 40, STACK = 256 * 1024 };

/* A block's threads, handing over to each other at a barrier. */
static struct Fiber { ucontext_t context; char *stack; int done; } fibers[1024];
static int current;
static ucontext_t back;
static const char *running;
static void **arguments;

void dovy_barrier(void) {
    int me = current;
    swapcontext(&fibers[me].context, &back);
    regs[0][0] = me;
}

static void fiber(void) {
    dispatch(running, arguments);
    fibers[current].done = 1;
    swapcontext(&fibers[current].context, &back);
}

/* cuBLAS's product, as a launch of its own. */
typedef struct { int ta, tb, m, n, k, count; float alpha, beta; const float *a, *b; float *c; long lda, ldb, ldc, na, nb, nc; } Gemm;

static void multiply(const Gemm *g) {
    for (int i = 0; i < g->count; i++) {
        const float *a = g->a + i * g->na, *b = g->b + i * g->nb;
        float *c = g->c + i * g->nc;
        for (int q = 0; q < g->n; q++)
            for (int r = 0; r < g->m; r++) {
                float s = 0;
                for (int k = 0; k < g->k; k++)
                    s += (g->ta ? a[r * g->lda + k] : a[k * g->lda + r]) * (g->tb ? b[k * g->ldb + q] : b[q * g->ldb + k]);
                /* A factor of 0 does not read what is there. */
                c[q * g->ldc + r] = g->alpha * s + (g->beta != 0 ? g->beta * c[q * g->ldc + r] : 0);
            }
    }
}

/* Held through a call that reads or changes the queue. */
static pthread_mutex_t queue = PTHREAD_MUTEX_INITIALIZER;
typedef struct Launch { char name[96]; unsigned blocks, size; void *a[MOST]; struct Launch *next; } Launch;
static Launch *first, **last = &first;

static void run(Launch *l) {
    if (!strcmp(l->name, "cublas")) { multiply(l->a[0]); return; }
    for (int a = 0; a < 3; a++) { regs[0][a] = 0; regs[1][a] = 0; regs[2][a] = 1; regs[3][a] = 1; }
    regs[2][0] = (int)l->size;
    regs[3][0] = (int)l->blocks;
    running = l->name;
    arguments = l->a;
    int together = syncs(l->name);
    for (unsigned b = 0; b < l->blocks; b++) {
        regs[1][0] = (int)b;
        if (!together) {
            for (unsigned t = 0; t < l->size; t++) {
                regs[0][0] = (int)t;
                dispatch(l->name, l->a);
            }
            continue;
        }
        for (unsigned t = 0; t < l->size; t++) {
            struct Fiber *f = &fibers[t];
            if (!f->stack) f->stack = malloc(STACK);
            f->done = 0;
            getcontext(&f->context);
            f->context.uc_stack.ss_sp = f->stack;
            f->context.uc_stack.ss_size = STACK;
            f->context.uc_link = NULL;
            makecontext(&f->context, fiber, 0);
        }
        for (int left = 1; left;) {
            left = 0;
            for (current = 0; current < (int)l->size; current++) {
                if (fibers[current].done) continue;
                regs[0][0] = current;
                swapcontext(&back, &fibers[current].context);
                left |= !fibers[current].done;
            }
        }
    }
}

/* With the queue held. */
static void drain(void) {
    while (first) {
        Launch *l = first;
        run(l);
        first = l->next;
        if (!first) last = &first;
        for (int i = 0; i < MOST; i++) free(l->a[i]);
        free(l);
    }
}

static void put(Launch *l) {
    pthread_mutex_lock(&queue);
    *last = l;
    last = &l->next;
    pthread_mutex_unlock(&queue);
}

int cuInit(unsigned flags) { (void)flags; return OK; }
int cuDeviceGet(int *device, int ordinal) { *device = ordinal; return ordinal == 0 ? OK : INVALID_VALUE; }
int cuDeviceGetName(char *name, int len, int device) {
    (void)device;
    snprintf(name, (size_t)len, "CUDA stand-in");
    return OK;
}
int cuDeviceGetAttribute(int *v, int attribute, int device) {
    (void)device;
    *v = attribute == 75 ? 9 : 0; /* sm_90 */
    return OK;
}
int cuCtxCreate_v2(void **context, unsigned flags, int device) { (void)flags; (void)device; *context = (void *)1; return OK; }
int cuCtxSetCurrent(void *context) { return context == (void *)1 ? OK : INVALID_VALUE; }
int cuCtxSynchronize(void) {
    pthread_mutex_lock(&queue);
    drain();
    pthread_mutex_unlock(&queue);
    return OK;
}
int cuGetErrorString(int status, const char **text) {
    *text = status == INVALID_PTX ? "a PTX JIT compilation failed" : status == NOT_FOUND ? "named symbol not found" : "invalid argument";
    return OK;
}

int cuModuleLoadData(void **module, const void *image) {
    if (strncmp(image, "//", 2) != 0 || !strstr(image, ".target sm_")) return INVALID_PTX;
    *module = strdup(image);
    return OK;
}

int cuModuleGetFunction(void **f, void *module, const char *name) {
    char entry[128];
    snprintf(entry, sizeof entry, ".entry %s(", name);
    if (!strstr(module, entry)) return NOT_FOUND;
    *f = strdup(name);
    return OK;
}

/* A block's size goes before it. */
int cuMemAlloc_v2(uint64_t *p, size_t n) {
    char *at = malloc(n + 64);
    if (!at) return OUT_OF_MEMORY;
    memcpy(at, &n, sizeof n);
    memset(at + 64, 0xA5, n);
    *p = (uint64_t)(uintptr_t)(at + 64);
    return OK;
}
int cuMemFree_v2(uint64_t p) {
    char *at = (char *)(uintptr_t)p - 64;
    size_t n;
    /* The driver does not wait: what still runs finds the memory gone. */
    memcpy(&n, at, sizeof n);
    memset(at + 64, 0x5A, n);
    return OK;
}
int cuMemcpyHtoD_v2(uint64_t to, const void *from, size_t n) {
    pthread_mutex_lock(&queue);
    drain();
    memcpy((void *)(uintptr_t)to, from, n);
    pthread_mutex_unlock(&queue);
    return OK;
}
int cuMemcpyDtoH_v2(void *to, uint64_t from, size_t n) {
    pthread_mutex_lock(&queue);
    drain();
    memcpy(to, (void *)(uintptr_t)from, n);
    pthread_mutex_unlock(&queue);
    return OK;
}
int cuMemsetD8_v2(uint64_t to, unsigned char v, size_t n) {
    pthread_mutex_lock(&queue);
    drain();
    memset((void *)(uintptr_t)to, v, n);
    pthread_mutex_unlock(&queue);
    return OK;
}

int cuLaunchKernel(void *f, unsigned gx, unsigned gy, unsigned gz, unsigned bx, unsigned by, unsigned bz, unsigned shared,
                   void *stream, void **params, void **extra) {
    (void)shared; (void)stream; (void)extra;
    if (gy != 1 || gz != 1 || by != 1 || bz != 1 || gx == 0 || bx == 0 || bx > 1024) return INVALID_VALUE;
    size_t size[MOST];
    int n = sizes(f, size);
    if (n < 0) return NOT_FOUND;
    Launch *l = calloc(1, sizeof *l);
    snprintf(l->name, sizeof l->name, "%s", (char *)f);
    l->blocks = gx;
    l->size = bx;
    for (int i = 0; i < n; i++) {
        l->a[i] = malloc(size[i]);
        memcpy(l->a[i], params[i], size[i]);
    }
    put(l);
    if (getenv("DOVY_CUDA_LOG")) fprintf(stderr, "stand-in CUDA: %s over %u blocks of %u\n", l->name, gx, bx);
    return OK;
}

int cublasCreate_v2(void **handle) { *handle = (void *)2; return OK; }

int cublasSgemmStridedBatched(void *handle, int ta, int tb, int m, int n, int k, const float *alpha, const float *a, int lda,
                              long long na, const float *b, int ldb, long long nb, const float *beta, float *c, int ldc,
                              long long nc, int count) {
    if (handle != (void *)2 || m < 0 || n < 0 || k < 0 || lda < (ta ? k : m) || ldb < (tb ? n : k) || ldc < m) return 7;
    Gemm *g = malloc(sizeof *g);
    *g = (Gemm){ta, tb, m, n, k, count, *alpha, *beta, a, b, c, lda, ldb, ldc, na, nb, nc};
    Launch *l = calloc(1, sizeof *l);
    strcpy(l->name, "cublas");
    l->a[0] = g;
    put(l);
    if (getenv("DOVY_CUDA_LOG")) fprintf(stderr, "stand-in CUDA: cublas of %d x %d x %d\n", n, k, m);
    return OK;
}

/* HIP, whose module API is CUDA's by other names. */
int hipInit(unsigned flags) { return cuInit(flags); }
int hipDeviceGet(int *device, int ordinal) { return cuDeviceGet(device, ordinal); }
int hipDeviceGetName(char *name, int len, int device) { (void)device; snprintf(name, (size_t)len, "HIP stand-in"); return OK; }
int hipDeviceGetAttribute(int *v, int attribute, int device) { (void)attribute; (void)device; *v = 0; return OK; }
int hipCtxCreate(void **context, unsigned flags, int device) { return cuCtxCreate_v2(context, flags, device); }
int hipCtxSetCurrent(void *context) { return cuCtxSetCurrent(context); }
int hipCtxSynchronize(void) { return cuCtxSynchronize(); }
const char *hipGetErrorString(int status) { return status == 209 ? "hipErrorNoBinaryForGpu" : "hipErrorInvalidValue"; }
int hipModuleLoadData(void **module, const void *image) {
    const unsigned char *p = image;
    uint32_t flags;
    if (memcmp(p, "\x7f" "ELF", 4) != 0 || p[0x12] != 224) return 200;
    memcpy(&flags, p + 0x30, 4);
    *module = (void *)3;
    return (flags & 0xff) == 0x3f ? OK : 209; /* EF_AMDGPU_MACH_AMDGCN_GFX90A */
}
int hipModuleGetFunction(void **f, void *module, const char *name) {
    size_t size[MOST];
    if (module != (void *)3 || sizes(name, size) < 0) return NOT_FOUND;
    *f = strdup(name);
    return OK;
}
int hipMalloc(uint64_t *p, size_t n) { return cuMemAlloc_v2(p, n); }
int hipFree(uint64_t p) { return cuMemFree_v2(p); }
int hipMemcpyHtoD(uint64_t to, const void *from, size_t n) { return cuMemcpyHtoD_v2(to, from, n); }
int hipMemcpyDtoH(void *to, uint64_t from, size_t n) { return cuMemcpyDtoH_v2(to, from, n); }
int hipMemsetD8(uint64_t to, unsigned char v, size_t n) { return cuMemsetD8_v2(to, v, n); }
int hipModuleLaunchKernel(void *f, unsigned gx, unsigned gy, unsigned gz, unsigned bx, unsigned by, unsigned bz,
                          unsigned shared, void *stream, void **params, void **extra) {
    return cuLaunchKernel(f, gx, gy, gz, bx, by, bz, shared, stream, params, extra);
}

int rocblas_create_handle(void **handle) { return cublasCreate_v2(handle); }
int rocblas_sgemm_strided_batched(void *handle, int ta, int tb, int m, int n, int k, const float *alpha, const float *a,
                                  int lda, int64_t na, const float *b, int ldb, int64_t nb, const float *beta, float *c,
                                  int ldc, int64_t nc, int count) {
    if (ta < 111 || ta > 112 || tb < 111 || tb > 112) return 11; /* rocblas_operation_none, _transpose */
    return cublasSgemmStridedBatched(handle, ta - 111, tb - 111, m, n, k, alpha, a, lda, na, b, ldb, nb, beta, c, ldc, nc, count);
}
