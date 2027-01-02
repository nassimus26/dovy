// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A stand-in for HIP (`libamdhip64`) that plays one gfx90a GPU on the CPU,
// for src/compiler-rs/dovy_cli/tests/gpu.rs: `gpu.Device.openRocm()` loads it
// through `DOVY_HIP_LIBRARY`. A code object it is given must be an AMDGPU
// ELF for gfx90a holding the kernel's descriptor (`name.kd`); one for
// another architecture is refused as a real GPU refuses it. A launch runs
// the kernel's host form (its LLVM IR built for the CPU, `name.host.ll`,
// linked into this library) over the blocks and threads a GPU would run,
// with the arguments the program packed. Memory is the process's.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

enum { OK = 0, INVALID_VALUE = 1, NO_BINARY = 209, INVALID_IMAGE = 200, NOT_FOUND = 500 };

typedef struct { unsigned char *image; size_t size; } Module;
typedef struct { char name[64]; } Function;

int hipInit(unsigned flags) { (void)flags; return OK; }
int hipDeviceGet(int *device, int ordinal) { *device = ordinal; return ordinal == 0 ? OK : INVALID_VALUE; }
int hipDeviceGetName(char *name, int len, int device) {
    (void)device;
    snprintf(name, (size_t)len, "AMD stand-in (gfx90a)");
    return OK;
}
int hipCtxCreate(void **ctx, unsigned flags, int device) { (void)flags; (void)device; *ctx = (void *)1; return OK; }
int hipCtxSetCurrent(void *ctx) { (void)ctx; return OK; }
int hipCtxSynchronize(void) { return OK; }
int hipDeviceGetAttribute(int *v, int attr, int device) { (void)attr; (void)device; *v = 0; return OK; }
const char *hipGetErrorString(int status) {
    switch (status) {
    case OK: return "hipSuccess";
    case NO_BINARY: return "hipErrorNoBinaryForGpu";
    case INVALID_IMAGE: return "hipErrorInvalidImage";
    case NOT_FOUND: return "hipErrorNotFound";
    default: return "hipErrorInvalidValue";
    }
}

// The size of an ELF64 file from its header: the section headers end it.
static size_t elf_size(const unsigned char *p) {
    uint64_t shoff; uint16_t shentsize, shnum;
    memcpy(&shoff, p + 0x28, 8);
    memcpy(&shentsize, p + 0x3a, 2);
    memcpy(&shnum, p + 0x3c, 2);
    return (size_t)(shoff + (uint64_t)shentsize * shnum);
}

int hipModuleLoadData(Module **module, const void *data) {
    const unsigned char *p = data;
    if (memcmp(p, "\x7f" "ELF", 4) != 0 || p[4] != 2) return INVALID_IMAGE;
    uint16_t machine; uint32_t flags;
    memcpy(&machine, p + 0x12, 2);
    memcpy(&flags, p + 0x30, 4);
    if (machine != 224) return INVALID_IMAGE; /* EM_AMDGPU */
    if ((flags & 0xff) != 0x3f) return NO_BINARY; /* EF_AMDGPU_MACH_AMDGCN_GFX90A */
    Module *m = malloc(sizeof *m);
    m->size = elf_size(p);
    m->image = malloc(m->size);
    memcpy(m->image, p, m->size);
    *module = m;
    return OK;
}

int hipModuleGetFunction(Function **f, Module *m, const char *name) {
    char kd[80];
    snprintf(kd, sizeof kd, "%s.kd", name);
    size_t n = strlen(kd) + 1; /* with its NUL, as the string table has it */
    int found = 0;
    for (size_t i = 0; i + n <= m->size && !found; i++) found = memcmp(m->image + i, kd, n) == 0;
    if (!found) return NOT_FOUND;
    *f = calloc(1, sizeof **f);
    snprintf((*f)->name, sizeof (*f)->name, "%s", name);
    return OK;
}

int hipMalloc(void **p, size_t size) { *p = malloc(size ? size : 1); return *p ? OK : INVALID_VALUE; }
int hipFree(void *p) { free(p); return OK; }
int hipMemcpyHtoD(void *dst, void *src, size_t n) { memcpy(dst, src, n); return OK; }
int hipMemcpyDtoH(void *dst, void *src, size_t n) { memcpy(dst, src, n); return OK; }
int hipMemsetD8(void *dst, unsigned char v, size_t n) { memset(dst, v, n); return OK; }

#define A(i, T) (*(T *)params[i])

static int run(const char *name, void **params) {
    if (!strcmp(name, "saxpy"))
        saxpy(A(0, float), A(1, float *), A(2, long), A(3, float *), A(4, long), A(5, long), A(6, long *));
    else if (!strcmp(name, "collatz"))
        collatz(A(0, long *), A(1, long), A(2, long *), A(3, long), A(4, long), A(5, long *));
    else if (!strcmp(name, "places"))
        places(A(0, long *), A(1, long), A(2, long), A(3, long *));
    else if (!strcmp(name, "rowSums"))
        rowSums(A(0, double *), A(1, long), A(2, long), A(3, double *), A(4, long), A(5, long), A(6, long *));
    else if (!strcmp(name, "outOfRange"))
        outOfRange(A(0, int *), A(1, long), A(2, long), A(3, long *));
    else
        return NOT_FOUND;
    return OK;
}

int hipModuleLaunchKernel(Function *f, unsigned gx, unsigned gy, unsigned gz, unsigned bx, unsigned by, unsigned bz,
                          unsigned shared, void *stream, void **params, void **extra) {
    (void)shared; (void)stream; (void)extra;
    if (gy != 1 || gz != 1 || by != 1 || bz != 1 || bx == 0 || bx > 1024) return INVALID_VALUE;
    for (int a = 0; a < 3; a++) { g[0][a] = 0; g[1][a] = 0; g[2][a] = 1; g[3][a] = 1; }
    g[2][0] = (int)bx;
    g[3][0] = (int)gx;
    fprintf(stderr, "stand-in: %s over %u blocks of %u\n", f->name, gx, bx);
    for (unsigned b = 0; b < gx; b++) {
        for (unsigned t = 0; t < bx; t++) {
            g[0][0] = (int)t;
            g[1][0] = (int)b;
            int r = run(f->name, params);
            if (r != OK) return r;
        }
    }
    return OK;
}
