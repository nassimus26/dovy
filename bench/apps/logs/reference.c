// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in C, written as main.dovy is, as C programs have it: the text is
// cut in place, the fields are pointers into it, and the routes and hosts
// are in a small table with open addressing.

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
        n += sprintf(text + n, "2026-12-11T%02lld:%02lld:%02lldZ host-%lld %s %s", second / 3600, second / 60 % 60, second % 60, x % 20,
                     methods[x / 20 % 6], path);
        if (strncmp(path, "/api/", 5) == 0) n += sprintf(text + n, "/%lld", x / 720 % 100000);
        n += sprintf(text + n, " %d %lld\n", status, micros);
    }
    text[n] = 0;
    *len = n;
    return text;
}

static int by_value(const void *a, const void *b) {
    long long x = *(const long long *)a, y = *(const long long *)b;
    return (x > y) - (x < y);
}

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
            snprintf(key, sizeof key, "%s %.*s/:id", fields[2], (int)(third - fields[3]), fields[3]);
        } else {
            snprintf(key, sizeof key, "%s %s", fields[2], fields[3]);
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
    qsort(latencies, (size_t)n, sizeof(long long), by_value);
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
