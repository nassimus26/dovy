// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in C at its best: a tag beside the numbers of each shape, the
// shapes themselves in one array, and a switch on the tag.

#include <stdio.h>
#include <stdlib.h>

enum kind { CIRCLE, SQUARE, RECT };
typedef struct { enum kind kind; double a, b; } shape;

static double area(const shape *s) {
    switch (s->kind) {
    case CIRCLE: return 3.141592653589793 * s->a * s->a;
    case SQUARE: return s->a * s->a;
    default: return s->a * s->b;
    }
}

static double total(const shape *shapes, long long n) {
    double sum = 0;
    for (long long i = 0; i < n; i++) sum += area(&shapes[i]);
    return sum;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000, x = 1;
    shape *shapes = malloc(size * sizeof *shapes);
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        double d = (double)(x % 100) / 10.0;
        shapes[i] = (shape){(enum kind)(x % 3), d, d / 2.0};
    }
    double sum = 0;
    for (int k = 0; k < 10; k++) sum += total(shapes, size);
    printf("%.17g\n", sum);
    return 0;
}
