// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in C, written as main.dovy is: two arrays of rows, each row its
// own allocation, the same loops.

#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 20;
    double **grid = malloc(n * sizeof(double *)), **next = malloc(n * sizeof(double *));
    for (long long i = 0; i < n; i++) {
        grid[i] = malloc(n * sizeof(double));
        next[i] = calloc(n, sizeof(double));
        for (long long j = 0; j < n; j++) grid[i][j] = (double)((i * 31 + j * 17) % 10);
    }
    for (int step = 0; step < 20; step++) {
        for (long long i = 1; i < n - 1; i++)
            for (long long j = 1; j < n - 1; j++)
                next[i][j] = (grid[i - 1][j] + grid[i + 1][j] + grid[i][j - 1] + grid[i][j + 1] + grid[i][j]) * 0.2;
        double **t = grid;
        grid = next;
        next = t;
    }
    double sum = 0;
    for (long long i = 0; i < n; i++)
        for (long long j = 0; j < n; j++) sum += grid[i][j];
    printf("%.17g\n%.17g\n", sum, grid[n / 2][n / 2]);
    return 0;
}
