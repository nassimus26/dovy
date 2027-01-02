// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A stand-in for the CUDA driver (`libcuda.so.1`) that plays one GPU on the
// CPU, for src/compiler-rs/dovy_cli/tests/gpu.rs: `gpu.Device.openCuda()` finds it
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
// `DOVY_STANDIN_GPUS=n` makes it a machine with `n` GPUs. A context is one
// GPU's, and memory is that of the context it was asked in: a kernel given
// another GPU's memory is refused at its launch, and so is a copy whose side
// is not where it says, which a real machine would answer with a fault or
// with wrong numbers.
//
// It is NCCL too (`DOVY_NCCL_LIBRARY`, `DOVY_RCCL_LIBRARY`), which adds up
// what every GPU gives it and refuses memory or a stream of another GPU.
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

/* The GPUs, and the memory of each. */
enum { GPUS = 8 };
static int gpus(void) {
    const char *n = getenv("DOVY_STANDIN_GPUS");
    int k = n ? atoi(n) : 1;
    return k < 0 ? 0 : k > GPUS ? GPUS : k;
}
static __thread int here = 1; /* the current context: its GPU, plus one */
typedef struct Block { uint64_t at; size_t n; int gpu; struct Block *next; } Block;
static Block *blocks;
static pthread_mutex_t memory = PTHREAD_MUTEX_INITIALIZER;

/* The GPU, plus one, whose memory `p` is in; 0 for none. */
static int gpu_of(uint64_t p) {
    int gpu = 0;
    pthread_mutex_lock(&memory);
    for (Block *b = blocks; b && !gpu; b = b->next)
        if (p >= b->at && p < b->at + b->n) gpu = b->gpu;
    pthread_mutex_unlock(&memory);
    return gpu;
}
static int elsewhere(const char *what, uint64_t p) {
    int gpu = gpu_of(p);
    if (!gpu || gpu == here) return 0;
    fprintf(stderr, "stand-in CUDA: %s on GPU %d with memory of GPU %d\n", what, here - 1, gpu - 1);
    return 1;
}

int cuInit(unsigned flags) { (void)flags; return OK; }
int cuDeviceGet(int *device, int ordinal) { *device = ordinal; return ordinal >= 0 && ordinal < gpus() ? OK : INVALID_VALUE; }
int cuDeviceGetCount(int *n) { *n = gpus(); return OK; }
int cuDeviceGetUuid(void *uuid, int device) {
    for (int i = 0; i < 16; i++) ((unsigned char *)uuid)[i] = (unsigned char)(16 * device + i);
    return OK;
}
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
int cuCtxCreate_v2(void **context, unsigned flags, int device) {
    (void)flags;
    here = device + 1;
    *context = (void *)(intptr_t)here;
    return OK;
}
int cuCtxSetCurrent(void *context) {
    int gpu = (int)(intptr_t)context;
    if (gpu < 1 || gpu > gpus()) return INVALID_VALUE;
    here = gpu;
    return OK;
}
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
    Block *b = malloc(sizeof *b);
    pthread_mutex_lock(&memory);
    *b = (Block){*p, n, here, blocks};
    blocks = b;
    pthread_mutex_unlock(&memory);
    return OK;
}
int cuMemFree_v2(uint64_t p) {
    char *at = (char *)(uintptr_t)p - 64;
    size_t n;
    if (elsewhere("cuMemFree", p)) return INVALID_VALUE;
    /* The memory is never given back, so no later block has its address. */
    /* The driver does not wait: what still runs finds the memory gone. */
    memcpy(&n, at, sizeof n);
    memset(at + 64, 0x5A, n);
    return OK;
}
int cuMemcpyHtoD_v2(uint64_t to, const void *from, size_t n) {
    if (elsewhere("cuMemcpyHtoD", to)) return INVALID_VALUE;
    pthread_mutex_lock(&queue);
    drain();
    memcpy((void *)(uintptr_t)to, from, n);
    pthread_mutex_unlock(&queue);
    return OK;
}
static int across(uint64_t to, uint64_t from, size_t n) {
    pthread_mutex_lock(&queue);
    drain();
    memcpy((void *)(uintptr_t)to, (void *)(uintptr_t)from, n);
    pthread_mutex_unlock(&queue);
    if (getenv("DOVY_CUDA_LOG")) fprintf(stderr, "stand-in CUDA: %zu bytes from GPU %d to GPU %d\n", n, gpu_of(from) - 1, gpu_of(to) - 1);
    return OK;
}
int cuMemcpyPeer(uint64_t to, void *into, uint64_t from, void *of, size_t n) {
    if (gpu_of(to) != (int)(intptr_t)into || gpu_of(from) != (int)(intptr_t)of || getenv("DOVY_STANDIN_NO_PEER")) return INVALID_VALUE;
    return across(to, from, n);
}
int cuMemcpyDtoH_v2(void *to, uint64_t from, size_t n) {
    if (elsewhere("cuMemcpyDtoH", from)) return INVALID_VALUE;
    pthread_mutex_lock(&queue);
    drain();
    memcpy(to, (void *)(uintptr_t)from, n);
    pthread_mutex_unlock(&queue);
    return OK;
}
int cuMemsetD8_v2(uint64_t to, unsigned char v, size_t n) {
    if (elsewhere("cuMemsetD8", to)) return INVALID_VALUE;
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
    for (int i = 0; i < n; i++)
        for (size_t at = 0; at + 8 <= size[i]; at += 8) {
            uint64_t word;
            memcpy(&word, (char *)params[i] + at, 8);
            if (elsewhere(f, word)) return INVALID_VALUE;
        }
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
    if (elsewhere("cublas", (uintptr_t)a) || elsewhere("cublas", (uintptr_t)b) || elsewhere("cublas", (uintptr_t)c)) return 7;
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
/* A GPU's primary context is the one contexts stand for here. */
int cuDevicePrimaryCtxRetain(void **context, int device) { return cuCtxCreate_v2(context, 0, device); }
/* A stream is its GPU, plus one. */
int cuStreamCreate(void **stream, unsigned flags) { (void)flags; *stream = (void *)(intptr_t)here; return OK; }
int cuStreamSynchronize(void *stream) { return (int)(intptr_t)stream == here ? cuCtxSynchronize() : INVALID_VALUE; }

/* NCCL, and RCCL under the same names: a sum over every GPU, told in one
   group, which ends with a call for each of them. */
static struct { int gpu, called; float *from, *to; size_t n; } ranks[GPUS];
static int ranked, grouped;
int ncclCommInitAll(void **comms, int n, const int *devices) {
    if (n < 1 || n > gpus()) return 4;
    for (int i = 0; i < n; i++) {
        for (int k = 0; k < i; k++) if (devices[k] == devices[i]) return 4;
        if (devices[i] < 0 || devices[i] >= gpus()) return 4;
        ranks[i].gpu = devices[i] + 1;
        ranks[i].called = 0;
        comms[i] = &ranks[i];
    }
    ranked = n;
    return 0;
}
int ncclGroupStart(void) { grouped++; return 0; }
int ncclAllReduce(const void *from, void *to, size_t n, int type, int op, void *comm, void *stream) {
    int i = (int)((char *)comm - (char *)ranks) / (int)sizeof ranks[0];
    if (!grouped || type != 7 || op != 0 || i < 0 || i >= ranked || ranks[i].called) return 4;
    if ((int)(intptr_t)stream != ranks[i].gpu || gpu_of((uintptr_t)from) != ranks[i].gpu || gpu_of((uintptr_t)to) != ranks[i].gpu) return 4;
    ranks[i].called = 1;
    ranks[i].from = (float *)(uintptr_t)from;
    ranks[i].to = to;
    ranks[i].n = n;
    return 0;
}
int ncclGroupEnd(void) {
    int called = 0;
    if (--grouped) return 0;
    for (int i = 0; i < ranked; i++) {
        called += ranks[i].called;
        ranks[i].called = 0;
        if (ranks[i].n != ranks[0].n) return 4;
    }
    if (!called) return 0;
    /* The library would wait for the others without end. */
    if (called != ranked) return 3;
    cuCtxSynchronize();
    for (size_t k = 0; k < ranks[0].n; k++) {
        float s = 0;
        for (int i = 0; i < ranked; i++) s += ranks[i].from[k];
        for (int i = 0; i < ranked; i++) ranks[i].to[k] = s;
    }
    if (getenv("DOVY_CUDA_LOG")) fprintf(stderr, "stand-in CUDA: a sum of %zu over %d GPUs\n", ranks[0].n, ranked);
    return 0;
}
int ncclCommDestroy(void *comm) { return comm ? 0 : 4; }
const char *ncclGetErrorString(int status) { return status == 4 ? "invalid argument" : status == 3 ? "internal error" : "no error"; }

int hipInit(unsigned flags) { return cuInit(flags); }
int hipDeviceGet(int *device, int ordinal) { return cuDeviceGet(device, ordinal); }
int hipGetDeviceCount(int *n) { return cuDeviceGetCount(n); }
/* The digits themselves, as AMD's driver gives them. */
int hipDeviceGetUuid(void *uuid, int device) {
    char text[17];
    snprintf(text, sizeof text, "%016x", 0xabc0 + device);
    memcpy(uuid, text, 16);
    return OK;
}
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
int hipMemcpyDtoD(uint64_t to, uint64_t from, size_t n) { return getenv("DOVY_STANDIN_NO_PEER") ? INVALID_VALUE : across(to, from, n); }
int hipDevicePrimaryCtxRetain(void **context, int device) { return cuDevicePrimaryCtxRetain(context, device); }
int hipStreamCreateWithFlags(void **stream, unsigned flags) { return cuStreamCreate(stream, flags); }
int hipStreamSynchronize(void *stream) { return cuStreamSynchronize(stream); }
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
