// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in C, written as main.dovy is.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static long long min3(long long a, long long b, long long c) { long long m = b < a ? b : a; return c < m ? c : m; }
static long long distance(const char *a, long long la, const char *b, long long lb) {
    const char *s = la <= lb ? a : b, *t = la <= lb ? b : a;
    long long m = la <= lb ? la : lb, n = la <= lb ? lb : la;
    long long *prev = malloc((m + 1) * 8), *curr = malloc((m + 1) * 8);
    for (long long j = 0; j <= m; j++) { prev[j] = j; curr[j] = 0; }
    for (long long i = 1; i <= n; i++) {
        curr[0] = i;
        char c = t[i - 1];
        for (long long j = 1; j <= m; j++) {
            long long cost = s[j - 1] == c ? 0 : 1;
            curr[j] = min3(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
        }
        long long *tmp = prev; prev = curr; curr = tmp;
    }
    long long r = prev[m];
    free(prev); free(curr);
    return r;
}
int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 60;
    char **words = malloc(size * sizeof(char *));
    long long *lens = malloc(size * 8);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        long long len = 8 + x % 57;
        words[i] = malloc(len + 1);
        for (long long k = 0; k < len; k++) { x = x * 48271 % 2147483647; words[i][k] = "abcd"[x % 4]; }
        words[i][len] = 0; lens[i] = len;
    }
    long long sum = 0, pairs = 0;
    for (long long i = 0; i < size; i++)
        for (long long j = i + 1; j < size; j++) { sum += distance(words[i], lens[i], words[j], lens[j]); pairs++; }
    printf("%lld %lld\n", pairs, sum);
}
