// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Compiled into a program for WASI that links C's library: what C wrote
// and still holds goes out as the program ends.

void dovy_wasi_at_end(void (*f)(void));
__attribute__((weak)) int fflush(void *);

static void end(void) {
    if (fflush) fflush(0);
}

__attribute__((constructor)) static void start(void) { dovy_wasi_at_end(end); }
