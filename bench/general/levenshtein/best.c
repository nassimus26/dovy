// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in C at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.

#include <immintrin.h>
#include <stdio.h>
#include <stdlib.h>

// No word is longer than 64 letters; a row has room for whole vectors.
#define ROW 80

static long long distance(const char *a, long long la, const char *b, long long lb) {
    const char *s = la <= lb ? a : b, *t = la <= lb ? b : a;
    long long m = la <= lb ? la : lb, n = la <= lb ? lb : la;
    int letters[ROW], rows[2][ROW], *prev = rows[0], *curr = rows[1];
    for (int j = 0; j < m; j++) letters[j] = s[j];
    for (int j = 0; j <= m; j++) prev[j] = j;
    const __m256i one = _mm256_set1_epi32(1), two = _mm256_set1_epi32(2), four = _mm256_set1_epi32(4);
    const __m256i steps = _mm256_setr_epi32(1, 2, 3, 4, 5, 6, 7, 8);
    const __m256i by1 = _mm256_setr_epi32(0, 0, 1, 2, 3, 4, 5, 6);
    const __m256i by2 = _mm256_setr_epi32(0, 0, 0, 1, 2, 3, 4, 5);
    const __m256i by4 = _mm256_setr_epi32(0, 0, 0, 0, 0, 1, 2, 3);
    for (long long i = 0; i < n; i++) {
        __m256i c = _mm256_set1_epi32(t[i]);
        for (long long j = 0; j < m; j += 8) {
            __m256i up = _mm256_loadu_si256((const __m256i *)(prev + j + 1));
            __m256i diagonal = _mm256_loadu_si256((const __m256i *)(prev + j));
            // -1 where the letters are the same.
            __m256i same = _mm256_cmpeq_epi32(_mm256_loadu_si256((const __m256i *)(letters + j)), c);
            __m256i cell = _mm256_add_epi32(_mm256_min_epi32(up, _mm256_add_epi32(diagonal, same)), one);
            _mm256_storeu_si256((__m256i *)(curr + j + 1), cell);
        }
        // What comes from the left: the smallest so far, plus one for each
        // step from it, by steps of one, two and four, then from the eight
        // cells before.
        __m256i left = _mm256_set1_epi32(curr[0] = (int)i + 1);
        for (long long j = 1; j <= m; j += 8) {
            __m256i x = _mm256_loadu_si256((const __m256i *)(curr + j));
            x = _mm256_min_epi32(x, _mm256_add_epi32(_mm256_permutevar8x32_epi32(x, by1), one));
            x = _mm256_min_epi32(x, _mm256_add_epi32(_mm256_permutevar8x32_epi32(x, by2), two));
            x = _mm256_min_epi32(x, _mm256_add_epi32(_mm256_permutevar8x32_epi32(x, by4), four));
            x = _mm256_min_epi32(x, _mm256_add_epi32(left, steps));
            _mm256_storeu_si256((__m256i *)(curr + j), x);
            left = _mm256_permutevar8x32_epi32(x, _mm256_set1_epi32(7));
        }
        int *tmp = prev; prev = curr; curr = tmp;
    }
    return prev[m];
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
