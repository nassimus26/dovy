// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// `parse` of main.dovy with libyaml: a tree with typed scalars, built from
// its events and freed after each turn. It reads all of YAML 1.1; like
// Dovy's it copies every text. Duplicate keys are not looked for.
#include <ctype.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <yaml.h>

static long x = 42;
static long next(long n) { x = (x * 1103515245 + 12345) % 2147483648; return x / 65536 % n; }
static long now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000L + t.tv_nsec; }

typedef enum { NIL, BOOL, INT, NUMBER, STR, ARRAY, OBJECT } Kind;
typedef struct Node {
    Kind kind;
    size_t count, room;           // the bytes of a text, or the items
    union { long whole; double number; char *text; struct Node *items; };
    char **keys;
} Node;

static char *copy(const char *s, size_t n) { char *c = malloc(n + 1); memcpy(c, s, n); c[n] = 0; return c; }

static Node scalar(const char *s, size_t n, int plain) {
    Node v = {STR, n, 0};
    if (plain) {
        if (n == 0 || !strcmp(s, "~") || !strcmp(s, "null")) { v.kind = NIL; return v; }
        if (!strcmp(s, "true") || !strcmp(s, "false")) { v.kind = BOOL; v.whole = s[0] == 't'; return v; }
        if (isdigit((unsigned char)s[0]) || s[0] == '-' || s[0] == '+' || s[0] == '.') {
            char *end;
            long w = strtol(s, &end, 10);
            if (*end == 0) { v.kind = INT; v.whole = w; return v; }
            double d = strtod(s, &end);
            if (*end == 0) { v.kind = NUMBER; v.number = d; return v; }
        }
    }
    v.text = copy(s, n);
    return v;
}

static void need(int ok) { if (!ok) { fprintf(stderr, "bad yaml\n"); exit(1); } }

static Node node(yaml_parser_t *p, yaml_event_t *e) {
    Node v = {NIL};
    if (e->type == YAML_SCALAR_EVENT) {
        v = scalar((char *)e->data.scalar.value, e->data.scalar.length, e->data.scalar.style == YAML_PLAIN_SCALAR_STYLE);
        yaml_event_delete(e);
        return v;
    }
    int map = e->type == YAML_MAPPING_START_EVENT;
    need(map || e->type == YAML_SEQUENCE_START_EVENT);
    v.kind = map ? OBJECT : ARRAY;
    yaml_event_delete(e);
    for (;;) {
        yaml_event_t i;
        need(yaml_parser_parse(p, &i));
        if (i.type == YAML_MAPPING_END_EVENT || i.type == YAML_SEQUENCE_END_EVENT) { yaml_event_delete(&i); return v; }
        if (v.count == v.room) {
            v.room = v.room ? 2 * v.room : 4;
            v.items = realloc(v.items, v.room * sizeof(Node));
            if (map) v.keys = realloc(v.keys, v.room * sizeof(char *));
        }
        if (map) {
            need(i.type == YAML_SCALAR_EVENT);
            v.keys[v.count] = copy((char *)i.data.scalar.value, i.data.scalar.length);
            yaml_event_delete(&i);
            need(yaml_parser_parse(p, &i));
        }
        v.items[v.count++] = node(p, &i);
    }
}

static Node parse(const char *s, size_t n) {
    yaml_parser_t p;
    yaml_event_t e;
    yaml_parser_initialize(&p);
    yaml_parser_set_input_string(&p, (const unsigned char *)s, n);
    for (;;) {
        need(yaml_parser_parse(&p, &e));
        if (e.type != YAML_STREAM_START_EVENT && e.type != YAML_DOCUMENT_START_EVENT) break;
        yaml_event_delete(&e);
    }
    Node v = node(&p, &e);
    need(yaml_parser_parse(&p, &e) && e.type == YAML_DOCUMENT_END_EVENT);
    yaml_event_delete(&e);
    yaml_parser_delete(&p);
    return v;
}

static void drop(Node *v) {
    if (v->kind == STR) free(v->text);
    if (v->kind < ARRAY) return;
    for (size_t i = 0; i < v->count; i++) { drop(&v->items[i]); if (v->keys) free(v->keys[i]); }
    free(v->items);
    free(v->keys);
}

static long check(const Node *v) {
    long n = 1;
    switch (v->kind) {
        case NIL: return 0;
        case BOOL: case INT: return v->whole;
        case NUMBER: return lround(v->number * 10);
        case STR: return v->count;
        default:
            for (size_t i = 0; i < v->count; i++) n += check(&v->items[i]) + (v->keys ? strlen(v->keys[i]) : 0);
            return n;
    }
}

int main(void) {
    static const char *names[] = {"Alice Martin", "Bruno Costa", "Chloé Dupont", "David Stone"};
    static const char *cities[] = {"Paris", "Lyon", "Berlin", "Oslo"};
    static const char *tags[] = {"new", "gift", "express", "fragile"};
    static const int sizes[] = {10, 2000};
    for (int s = 0; s < 2; s++) {
        int orders = sizes[s];
        char *t = malloc(1000 + 600 * (size_t)orders);
        size_t n = sprintf(t, "# The orders of the day\norders:\n");
        x = 42;
        for (long i = 1; i <= orders; i++) {
            n += sprintf(t + n, "  - id: %ld\n    customer:\n", i * 1000 + next(1000));
            n += sprintf(t + n, "      name: %s\n", names[next(4)]);
            n += sprintf(t + n, "      city: %s  # where it goes\n", cities[next(4)]);
            n += sprintf(t + n, "      vip: %s\n", next(2) == 1 ? "true" : "false");
            n += sprintf(t + n, "    note: \"Leave at door %ld: \\\"ring\\\" twice\"\n", next(100));
            const char *a = tags[next(4)], *b = tags[next(4)];
            n += sprintf(t + n, "    tags: [%s, %s]\n    lines:\n", a, b);
            for (long k = next(3); k >= 0; k--) {
                n += sprintf(t + n, "      - sku: A%ld\n", next(9000) + 1000);
                n += sprintf(t + n, "        count: %ld\n", next(20) + 1);
                long whole = next(300);
                n += sprintf(t + n, "        price: %ld.%ld\n", whole, next(9) + 1);
            }
        }
        int turns = 2000 / orders < 3 ? 3 : 2000 / orders;
        fprintf(stderr, "size %d %zu\n", orders, n);
        long sum = 0, start = 0;
        for (int k = -1; k < turns; k++) {
            if (k == 0) start = now();
            Node v = parse(t, n);
            if (k == turns - 1) sum = check(&v);
            drop(&v);
        }
        printf("parse %d %.1f %ld\n", orders, (double)(now() - start) / turns, sum);
        free(t);
    }
}
