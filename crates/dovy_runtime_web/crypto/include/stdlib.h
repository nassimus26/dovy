// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

#pragma once

#include "base.h"
#include <alloca.h>

#define EXIT_FAILURE 1
#define EXIT_SUCCESS 0

#define malloc dovy_c_malloc
#define calloc dovy_c_calloc
#define realloc dovy_c_realloc
#define free dovy_c_free
#define bsearch dovy_c_bsearch
#define qsort dovy_c_qsort
#define strtol dovy_c_strtol
#define strtoul dovy_c_strtoul
void *malloc(size_t n);
void *calloc(size_t n, size_t size);
void *realloc(void *p, size_t n);
void free(void *p);
void *bsearch(const void *key, const void *base, size_t n, size_t size, int (*compare)(const void *, const void *));
void qsort(void *base, size_t n, size_t size, int (*compare)(const void *, const void *));
long strtol(const char *s, char **end, int base);
unsigned long strtoul(const char *s, char **end, int base);

_Noreturn static inline void abort(void) { __builtin_trap(); }
static inline char *getenv(const char *name) { return (void)name, (char *)0; }
static inline int abs(int n) { return n < 0 ? -n : n; }
