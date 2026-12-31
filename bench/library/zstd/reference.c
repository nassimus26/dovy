// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The same as main.dovy with libzstd at level 1, 2 or 3 (the argument).
// `write` and `read` make what they need for each frame, as Dovy's
// functions do; `write_kept` and `read_kept` keep one context for all.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <zstd.h>

static long x = 42;
static long next(void) { x = (x * 1103515245 + 12345) % 2147483648; return x / 65536; }
static long now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000L + t.tv_nsec; }

// XXH64 of what was read, as the frame keeps it, to compare with Dovy's.
static unsigned long rotl(unsigned long v, int r) { return v << r | v >> (64 - r); }
#define P1 0x9E3779B185EBCA87UL
#define P2 0xC2B2AE3D27D4EB4FUL
#define P3 0x165667B19E3779F9UL
#define P4 0x85EBCA77C2B2AE63UL
#define P5 0x27D4EB2F165667C5UL
static unsigned long rnd(unsigned long a, unsigned long w) { return rotl(a + w * P2, 31) * P1; }
static unsigned long xxh(const unsigned char *p, size_t n) {
    const unsigned char *end = p + n;
    unsigned long h = P5, w;
    unsigned v;
    if (n >= 32) {
        unsigned long s[4] = {P1 + P2, P2, 0, -P1};
        for (; p + 32 <= end; p += 32)
            for (int k = 0; k < 4; k++) { memcpy(&w, p + 8 * k, 8); s[k] = rnd(s[k], w); }
        h = rotl(s[0], 1) + rotl(s[1], 7) + rotl(s[2], 12) + rotl(s[3], 18);
        for (int k = 0; k < 4; k++) h = (h ^ rnd(0, s[k])) * P1 + P4;
    }
    h += n;
    for (; p + 8 <= end; p += 8) { memcpy(&w, p, 8); h = rotl(h ^ rnd(0, w), 27) * P1 + P4; }
    if (p + 4 <= end) { memcpy(&v, p, 4); h = rotl(h ^ v * P1, 23) * P2 + P3; p += 4; }
    for (; p < end; p++) h = rotl(h ^ *p * P5, 11) * P1;
    h ^= h >> 33; h *= P2; h ^= h >> 29; h *= P3;
    return h ^ h >> 32;
}

int main(int argc, char **argv) {
    int level = argc > 1 ? atoi(argv[1]) : 1;
    static const char *names[] = {"alice", "bruno", "chloe", "david", "elena", "farid", "grace", "hugo"};
    static const char *cities[] = {"Paris", "Lyon", "Berlin", "Madrid", "Oslo", "Rome", "Vienna", "Prague"};
    static const char *states[] = {"pending", "paid", "shipped", "cancelled"};
    static const size_t sizes[] = {100, 300, 1000, 3000, 10000, 100000, 1000000};
    for (int s = 0; s < 7; s++) {
        size_t size = sizes[s], n = 0;
        char *data = malloc(size + 200);
        x = 42;
        while (n < size) {
            long id = next() * 7; id += next() % 7;
            const char *name = names[next() % 8], *city = cities[next() % 8], *state = states[next() % 4];
            long cents = next();
            n += sprintf(data + n, "{\"id\":%ld,\"name\":\"%s\",\"city\":\"%s\",\"state\":\"%s\",\"total\":%ld.%ld}\n",
                         id, name, city, state, cents / 100, cents % 90 + 10);
        }
        size_t room = ZSTD_compressBound(size);
        int turns = 20000000 / (size + 10000);
        if (turns < 5) turns = 5;
        for (int kept = 0; kept < 2; kept++) {
            ZSTD_CCtx *c = ZSTD_createCCtx();
            ZSTD_DCtx *d = ZSTD_createDCtx();
            size_t packed = 0;
            char *z = malloc(room);
            unsigned long sum = 0;
            long start = 0;
            for (int t = -1; t < turns; t++) {
                if (t == 0) start = now();
                ZSTD_CCtx *cc = kept ? c : ZSTD_createCCtx();
                ZSTD_CCtx_setParameter(cc, ZSTD_c_compressionLevel, level);
                ZSTD_CCtx_setParameter(cc, ZSTD_c_checksumFlag, 1);
                char *out = malloc(room);
                packed = ZSTD_compress2(cc, out, room, data, size);
                if (t == turns - 1) memcpy(z, out, packed);
                free(out);
                if (!kept) ZSTD_freeCCtx(cc);
            }
            double wrote = (double)(now() - start) / turns;
            for (int t = -1; t < turns; t++) {
                if (t == 0) start = now();
                ZSTD_DCtx *dd = kept ? d : ZSTD_createDCtx();
                char *out = malloc(size);
                size_t got = ZSTD_decompressDCtx(dd, out, size, z, packed);
                if (got != size) return 1;
                if (t == turns - 1) sum = xxh((unsigned char *)out, size) % 1000000007;
                free(out);
                if (!kept) ZSTD_freeDCtx(dd);
            }
            double read = (double)(now() - start) / turns;
            const char *tail = kept ? "_kept" : "";
            printf("write%s %zu %.1f %lu\n", tail, size, wrote, sum);
            printf("read%s %zu %.1f %lu\n", tail, size, read, sum);
            if (!kept) fprintf(stderr, "size %zu %zu\n", size, packed);
            free(z);
            ZSTD_freeCCtx(c);
            ZSTD_freeDCtx(d);
        }
        free(data);
    }
}
