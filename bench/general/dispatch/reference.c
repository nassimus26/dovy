// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in C: shapes behind a table of function pointers, as a C
// program does virtual calls.

#include <stdio.h>
#include <stdlib.h>

typedef struct shape shape;
struct shape { double (*area)(const shape *); double a, b; };

static double circle(const shape *s) { return 3.141592653589793 * s->a * s->a; }
static double square(const shape *s) { return s->a * s->a; }
static double rect(const shape *s) { return s->a * s->b; }

static double total(shape **shapes, long long n) {
    double sum = 0;
    for (long long i = 0; i < n; i++) sum += shapes[i]->area(shapes[i]);
    return sum;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000, x = 1;
    shape **shapes = malloc(size * sizeof *shapes);
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        double d = (double)(x % 100) / 10.0;
        shape *s = malloc(sizeof *s);
        switch (x % 3) {
        case 0: *s = (shape){circle, d, 0}; break;
        case 1: *s = (shape){square, d, 0}; break;
        default: *s = (shape){rect, d, d / 2.0}; break;
        }
        shapes[i] = s;
    }
    double sum = 0;
    for (int k = 0; k < 10; k++) sum += total(shapes, size);
    printf("%.17g\n", sum);
    return 0;
}
