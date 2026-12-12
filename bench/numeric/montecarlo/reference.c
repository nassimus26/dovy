// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in C, the loop of main.dovy.

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long x = 1, inside = 0, under = 0;
    double distance = 0.0;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        double u = (double)x / 2147483647.0;
        x = x * 48271 % 2147483647;
        double v = (double)x / 2147483647.0;
        double d2 = u * u + v * v;
        if (d2 < 1.0) {
            inside++;
            distance += sqrt(d2);
        }
        if (v < u * u) under++;
    }
    double pi = 4.0 * (double)inside / (double)size;
    printf("%lld %.17g %.17g %lld\n", inside, pi, distance, under);
    return 0;
}
