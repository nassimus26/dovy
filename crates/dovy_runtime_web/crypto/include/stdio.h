// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

#pragma once

#include "base.h"

// A program for WebAssembly has no files here: opening one fails.
typedef struct dovy_c_file FILE;

#define EOF (-1)
#define BUFSIZ 1024
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#define stdin ((FILE *)0)
#define stdout ((FILE *)0)
#define stderr ((FILE *)0)

#define snprintf dovy_c_snprintf
#define vsnprintf dovy_c_vsnprintf
int snprintf(char *to, size_t size, const char *format, ...);
int vsnprintf(char *to, size_t size, const char *format, va_list args);

static inline FILE *fopen(const char *path, const char *mode) { return (void)path, (void)mode, (FILE *)0; }
static inline int fclose(FILE *f) { return (void)f, 0; }
static inline int feof(FILE *f) { return (void)f, 1; }
static inline int ferror(FILE *f) { return (void)f, 1; }
static inline int fflush(FILE *f) { return (void)f, 0; }
static inline char *fgets(char *to, int n, FILE *f) { return (void)to, (void)n, (void)f, (char *)0; }
static inline int fputs(const char *s, FILE *f) { return (void)s, (void)f, 0; }
static inline int fprintf(FILE *f, const char *format, ...) { return (void)f, (void)format, 0; }
static inline int printf(const char *format, ...) { return (void)format, 0; }
static inline int fseek(FILE *f, long at, int from) { return (void)f, (void)at, (void)from, -1; }
static inline long ftell(FILE *f) { return (void)f, -1; }
static inline size_t fread(void *to, size_t size, size_t n, FILE *f) {
    return (void)to, (void)size, (void)n, (void)f, 0;
}
static inline size_t fwrite(const void *from, size_t size, size_t n, FILE *f) {
    return (void)from, (void)size, (void)n, (void)f, 0;
}
