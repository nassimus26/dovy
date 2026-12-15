// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in C: the same records written as JSON into one buffer and read
// back by a recursive-descent reader into structs. C's standard library
// has no JSON, so both sides are written for this program's records.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { char *p; size_t len, cap; } buf;

static void put(buf *b, const char *s, size_t n) {
    if (b->len + n > b->cap) {
        while (b->len + n > b->cap) b->cap = b->cap ? b->cap * 2 : 4096;
        b->p = realloc(b->p, b->cap);
    }
    memcpy(b->p + b->len, s, n);
    b->len += n;
}
static void puts_(buf *b, const char *s) { put(b, s, strlen(s)); }

static void put_string(buf *b, const char *s) {
    put(b, "\"", 1);
    for (; *s; s++) {
        if (*s == '"' || *s == '\\') put(b, "\\", 1);
        put(b, s, 1);
    }
    put(b, "\"", 1);
}

typedef struct { long long id; char *name; int ntags; char *tags[4]; double score; int active; } rec;

static const char *at;
static void ws(void) { while (*at == ' ' || *at == '\n') at++; }
static char *read_string(void) {
    ws();
    at++;
    size_t cap = 16, n = 0;
    char *out = malloc(cap);
    while (*at != '"') {
        if (*at == '\\') at++;
        if (n + 1 >= cap) out = realloc(out, cap *= 2);
        out[n++] = *at++;
    }
    at++;
    out[n] = 0;
    return out;
}
static void expect(char c) { ws(); if (*at != c) { fprintf(stderr, "expected %c at %s\n", c, at); exit(1); } at++; }
static int eat(char c) { ws(); if (*at == c) { at++; return 1; } return 0; }

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    buf b = {0};
    char tmp[64];
    put(&b, "[", 1);
    for (long long i = 0; i < size; i++) {
        if (i) put(&b, ",", 1);
        snprintf(tmp, sizeof tmp, "{\"id\":%lld,\"name\":", i);
        puts_(&b, tmp);
        snprintf(tmp, sizeof tmp, "item \"%lld\"", i);
        put_string(&b, tmp);
        puts_(&b, ",\"tags\":[");
        snprintf(tmp, sizeof tmp, "t%lld", i % 5);
        put_string(&b, tmp);
        put(&b, ",", 1);
        snprintf(tmp, sizeof tmp, "u%lld", i % 3);
        put_string(&b, tmp);
        double score = (double)(i % 1000) / 8.0;
        snprintf(tmp, sizeof tmp, "],\"score\":%.17g,\"active\":%s}", score, i % 2 == 0 ? "true" : "false");
        puts_(&b, tmp);
    }
    put(&b, "]", 1);
    put(&b, "", 1);
    b.len--;
    // Read it back.
    at = b.p;
    rec *recs = malloc(sizeof(rec) * (size ? size : 1));
    long long n = 0;
    expect('[');
    while (!eat(']')) {
        eat(',');
        rec r = {0};
        expect('{');
        while (!eat('}')) {
            eat(',');
            char *key = read_string();
            expect(':');
            ws();
            if (!strcmp(key, "id")) r.id = strtoll(at, (char **)&at, 10);
            else if (!strcmp(key, "name")) r.name = read_string();
            else if (!strcmp(key, "tags")) {
                expect('[');
                while (!eat(']')) { eat(','); r.tags[r.ntags++] = read_string(); }
            } else if (!strcmp(key, "score")) r.score = strtod(at, (char **)&at);
            else if (!strcmp(key, "active")) { r.active = *at == 't'; at += r.active ? 4 : 5; }
            free(key);
        }
        recs[n++] = r;
    }
    long long ids = 0, chars = 0, tags = 0, active = 0;
    double score = 0;
    for (long long i = 0; i < n; i++) {
        ids += recs[i].id;
        chars += strlen(recs[i].name);
        tags += recs[i].ntags;
        score += recs[i].score;
        active += recs[i].active;
        free(recs[i].name);
        for (int t = 0; t < recs[i].ntags; t++) free(recs[i].tags[t]);
    }
    printf("%zu %lld %lld %lld %lld %lld %lld\n", b.len, n, ids, chars, tags, (long long)(score * 8.0), active);
    return 0;
}
