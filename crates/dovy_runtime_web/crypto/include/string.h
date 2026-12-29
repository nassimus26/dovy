// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

#pragma once

#include "base.h"

// These four are the compiler's own.
void *memcpy(void *restrict to, const void *restrict from, size_t n);
void *memmove(void *to, const void *from, size_t n);
void *memset(void *to, int c, size_t n);
int memcmp(const void *a, const void *b, size_t n);

#define memchr dovy_c_memchr
#define strchr dovy_c_strchr
#define strcmp dovy_c_strcmp
#define strncmp dovy_c_strncmp
#define strlen dovy_c_strlen
#define strpbrk dovy_c_strpbrk
#define strcasecmp dovy_c_strcasecmp
#define strncasecmp dovy_c_strncasecmp
void *memchr(const void *s, int c, size_t n);
char *strchr(const char *s, int c);
int strcmp(const char *a, const char *b);
int strncmp(const char *a, const char *b, size_t n);
size_t strlen(const char *s);
char *strpbrk(const char *s, const char *any);
int strcasecmp(const char *a, const char *b);
int strncasecmp(const char *a, const char *b, size_t n);

static inline char *strerror(int n) { return (void)n, (char *)"error"; }
