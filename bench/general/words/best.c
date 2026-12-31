// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in C at its best: every word a view of the text, an open-addressing
// map from word to count, and the upper-case copy of a word on the stack.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef struct { char *p; long long n; } str;
typedef struct { str *keys; long long *vals; long long cap, len; } map;
static unsigned long long hash(str s) { unsigned long long h = 1469598103934665603ull; for (long long i = 0; i < s.n; i++) h = (h ^ (unsigned char)s.p[i]) * 1099511628211ull; return h; }
static long long *slot(map *m, str k) {
    unsigned long long i = hash(k) & (m->cap - 1);
    while (m->keys[i].p) { if (m->keys[i].n == k.n && !memcmp(m->keys[i].p, k.p, k.n)) return &m->vals[i]; i = (i + 1) & (m->cap - 1); }
    m->keys[i] = k; m->vals[i] = 0; m->len++; return &m->vals[i];
}
static void grow(map *m) {
    map n = {calloc(m->cap * 2, sizeof(str)), calloc(m->cap * 2, 8), m->cap * 2, 0};
    for (long long i = 0; i < m->cap; i++) if (m->keys[i].p) *slot(&n, m->keys[i]) = m->vals[i];
    free(m->keys); free(m->vals); *m = n;
}
int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    const char *syl[] = {"ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"};
    long long cap = 64, len = 0; char *text = malloc(cap);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        long long parts = 1 + x % 3, y = x;
        if (len + 8 > cap) text = realloc(text, cap *= 2);
        for (long long k = 0; k < parts; k++) { memcpy(text + len, syl[y % 12], 2); len += 2; y /= 12; }
        text[len++] = ' ';
    }
    while (len > 0 && text[len - 1] == ' ') len--;
    /* split: each word a view of the text */
    long long wcap = 16, wn = 0; str *words = malloc(wcap * sizeof(str));
    for (long long a = 0; a <= len;) {
        long long b = a; while (b < len && text[b] != ' ') b++;
        if (wn == wcap) words = realloc(words, (wcap *= 2) * sizeof(str));
        words[wn++] = (str){text + a, b - a};
        a = b + 1;
    }
    map m = {calloc(8, sizeof(str)), calloc(8, 8), 8, 0};
    for (long long i = 0; i < wn; i++) { if ((m.len + 1) * 4 > m.cap * 3) grow(&m); *slot(&m, words[i]) += 1; }
    long long best = 0, once = 0;
    for (long long i = 0; i < m.cap; i++) if (m.keys[i].p) { if (m.vals[i] > best) best = m.vals[i]; if (m.vals[i] == 1) once += m.keys[i].n; }
    long long upper = 0;
    for (long long i = 0; i < wn; i++) {
        char u[8]; /* no word is longer than 6 letters */
        for (long long k = 0; k < words[i].n; k++) { char l = words[i].p[k]; u[k] = l >= 'a' && l <= 'z' ? (char)(l - 32) : l; }
        if (words[i].n >= 2 && u[0] == 'K' && u[1] == 'A') upper++;
    }
    printf("%lld %lld %lld %lld %lld\n", wn, m.len, best, once, upper);
    return 0;
}
