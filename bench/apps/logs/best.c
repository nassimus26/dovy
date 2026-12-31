// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in C at its best: reference.c with the numbers and the keys written by
// hand and the latencies sorted by a radix sort.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    char *name;
    long long count, errors, total, worst;
} Entry;

typedef struct {
    Entry *slots;
    size_t room, used;
} Table;

static unsigned long long hash(const char *s) {
    unsigned long long h = 1469598103934665603ULL;
    for (; *s; s++) h = (h ^ (unsigned char)*s) * 1099511628211ULL;
    return h;
}

static Entry *entry(Table *t, const char *name) {
    if (t->used * 2 >= t->room) {
        size_t old = t->room;
        Entry *slots = t->slots;
        t->room = old ? old * 2 : 64;
        t->slots = calloc(t->room, sizeof(Entry));
        for (size_t i = 0; i < old; i++) {
            if (slots[i].name) {
                size_t at = hash(slots[i].name) & (t->room - 1);
                while (t->slots[at].name) at = (at + 1) & (t->room - 1);
                t->slots[at] = slots[i];
            }
        }
        free(slots);
    }
    size_t at = hash(name) & (t->room - 1);
    while (t->slots[at].name) {
        if (strcmp(t->slots[at].name, name) == 0) return &t->slots[at];
        at = (at + 1) & (t->room - 1);
    }
    t->slots[at].name = strdup(name);
    t->used++;
    return &t->slots[at];
}

// Writes `v`, which is not negative, in decimal at `p`; gives the end.
static char *digits(char *p, long long v) {
    char buf[20];
    int n = 0;
    do buf[n++] = '0' + v % 10;
    while (v /= 10);
    while (n > 0) *p++ = buf[--n];
    return p;
}

static char *two(char *p, long long v) {
    *p++ = '0' + v / 10, *p++ = '0' + v % 10;
    return p;
}

static char *put(char *p, const char *s) {
    size_t n = strlen(s);
    memcpy(p, s, n);
    return p + n;
}

static char *make_log(long long size, size_t *len) {
    static const char *methods[] = {"GET", "GET", "GET", "POST", "PUT", "DELETE"};
    static const char *paths[] = {"/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"};
    size_t room = 1024, n = 0;
    char *text = malloc(room);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        if (room - n < 128) text = realloc(text, room *= 2);
        x = x * 48271 % 2147483647;
        long long second = i * 86400 / size;
        const char *path = paths[x / 120 % 6];
        long long roll = x / 7 % 100;
        int status = roll < 90 ? 200 : roll < 94 ? 404 : roll < 97 ? 500 : 503;
        long long micros = 100 + x / 3 % 5000 + (status >= 500 ? 20000 : 0);
        char *p = text + n;
        p = put(p, "2026-12-11T");
        p = two(p, second / 3600), *p++ = ':';
        p = two(p, second / 60 % 60), *p++ = ':';
        p = two(p, second % 60);
        p = digits(put(p, "Z host-"), x % 20), *p++ = ' ';
        p = put(p, methods[x / 20 % 6]), *p++ = ' ';
        p = put(p, path);
        if (path[1] == 'a') *p++ = '/', p = digits(p, x / 720 % 100000);
        *p++ = ' ', p = digits(p, status);
        *p++ = ' ', p = digits(p, micros);
        *p++ = '\n';
        n = p - text;
    }
    text[n] = 0;
    *len = n;
    return text;
}

// The keys are not negative.
#define RADIX_SORT(NAME, T, KEY)                                             \
    static void NAME(T *a, long long n) {                                    \
        T *src = a, *dst = malloc((n > 0 ? n : 1) * sizeof *dst), *buf = dst; \
        static long long counts[8][256];                                     \
        memset(counts, 0, sizeof counts);                                    \
        for (long long i = 0; i < n; i++)                                    \
            for (int b = 0; b < 8; b++) counts[b][(KEY(a[i]) >> (8 * b)) & 255]++; \
        for (int b = 0; b < 8; b++) {                                        \
            long long *c = counts[b], at = 0;                                \
            if (n == 0 || c[(KEY(a[0]) >> (8 * b)) & 255] == n) continue;    \
            for (int d = 0; d < 256; d++) { long long k = c[d]; c[d] = at; at += k; } \
            for (long long i = 0; i < n; i++) dst[c[(KEY(src[i]) >> (8 * b)) & 255]++] = src[i]; \
            T *t = src; src = dst; dst = t;                                  \
        }                                                                    \
        if (src != a) memcpy(a, src, n * sizeof *a);                         \
        free(buf);                                                           \
    }

#define SELF(v) (v)
RADIX_SORT(sort_numbers, long long, SELF)

static int by_count(const void *a, const void *b) {
    const Entry *x = a, *y = b;
    if (x->count != y->count) return x->count < y->count ? 1 : -1;
    return strcmp(x->name, y->name);
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    size_t len;
    char *text = make_log(size, &len);
    Table routes = {0}, hosts = {0};
    long long hours[24] = {0};
    long long *latencies = malloc((size_t)size * sizeof(long long));
    long long n = 0, errors = 0;
    char *line = text;
    while (*line) {
        char *end = strchr(line, '\n');
        *end = 0;
        char *fields[6];
        int count = 0;
        for (char *p = line; count < 6; count++) {
            fields[count] = p;
            char *space = strchr(p, ' ');
            if (!space) break;
            *space = 0;
            p = space + 1;
        }
        // The path's parts: an id after two names makes it a route.
        char key[96];
        char *second = strchr(fields[3] + 1, '/');
        char *third = second ? strchr(second + 1, '/') : NULL;
        if (third) {
            char *p = put(key, fields[2]);
            *p++ = ' ';
            memcpy(p, fields[3], third - fields[3]);
            memcpy(p + (third - fields[3]), "/:id", 5);
        } else {
            char *p = put(key, fields[2]);
            *p++ = ' ';
            *put(p, fields[3]) = 0;
        }
        int status = atoi(fields[4]);
        long long micros = atoll(fields[5]);
        Entry *route = entry(&routes, key);
        route->count++;
        route->total += micros;
        if (micros > route->worst) route->worst = micros;
        if (status >= 500) {
            route->errors++;
            errors++;
            entry(&hosts, fields[1])->count++;
        }
        hours[(fields[0][11] - '0') * 10 + (fields[0][12] - '0')]++;
        latencies[n++] = micros;
        line = end + 1;
    }
    sort_numbers(latencies, n);
    printf("%lld %zu %lld %lld %lld\n", n, routes.used, errors, latencies[n / 2], latencies[n * 99 / 100]);
    Entry *busiest = malloc(routes.used * sizeof(Entry));
    size_t made = 0;
    for (size_t i = 0; i < routes.room; i++) {
        if (routes.slots[i].name) busiest[made++] = routes.slots[i];
    }
    qsort(busiest, made, sizeof(Entry), by_count);
    for (size_t i = 0; i < made && i < 5; i++) {
        Entry *r = &busiest[i];
        printf("%s %lld %lld %lld %lld\n", r->name, r->count, r->errors, r->total / r->count, r->worst);
    }
    const char *worst_host = "";
    long long worst_count = 0;
    for (size_t i = 0; i < hosts.room; i++) {
        Entry *h = &hosts.slots[i];
        if (h->name && (h->count > worst_count || (h->count == worst_count && strcmp(h->name, worst_host) < 0))) {
            worst_host = h->name;
            worst_count = h->count;
        }
    }
    int hour = 0;
    for (int h = 0; h < 24; h++) {
        if (hours[h] > hours[hour]) hour = h;
    }
    printf("%s %lld %d %lld\n", worst_host, worst_count, hour, hours[hour]);
    return 0;
}
