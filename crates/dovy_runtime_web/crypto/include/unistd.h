// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

#pragma once

#include <sys/types.h>

#define getentropy dovy_c_getentropy
int getentropy(void *to, size_t n);

static inline int close(int fd) { return (void)fd, 0; }
static inline ssize_t read(int fd, void *to, size_t n) { return (void)fd, (void)to, (void)n, -1; }
static inline ssize_t write(int fd, const void *from, size_t n) { return (void)fd, (void)from, (void)n, -1; }
static inline off_t lseek(int fd, off_t at, int from) { return (void)fd, (void)at, (void)from, -1; }
