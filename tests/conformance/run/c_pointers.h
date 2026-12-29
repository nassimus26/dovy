// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

#ifndef C_POINTERS_H
#define C_POINTERS_H
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Pointers and sizes inside structs, whose places depend on how wide an
// address is.
typedef struct Name {
    unsigned char kind;
    const char *text;
    short rank;
    size_t length;
} Name;

typedef struct Pair {
    Name first;
    Name *second;
} Pair;

// One pointer: passed as itself on some targets.
typedef struct Handle {
    const char *text;
} Handle;

typedef int (*Visit)(const Name *name, void *data);
typedef Name (*Rename)(Name name, size_t n);

typedef struct Table {
    int version;
    Visit visit;
    void *data;
} Table;

static const char *const words[] = {"zero", "one", "two", "three", NULL};

static inline const char *const *all_words(void) { return words; }

static inline Name name_of(int i) {
    Name n = {(unsigned char)i, words[i], (short)-i, strlen(words[i])};
    return n;
}

static inline long name_sum(Name n) { return n.kind + n.rank + (long)n.length + n.text[0]; }

static inline Pair pair_of(Name *second) {
    Pair p = {name_of(1), second};
    return p;
}

static inline bool pair_same(Pair p) { return p.first.text == p.second->text; }

static inline Handle open_handle(Name n) {
    Handle h = {n.text};
    return h;
}

static inline char handle_first(Handle h) { return h.text[0]; }

static inline int visit_all(Table t) {
    int sum = t.version;
    for (int i = 0; words[i]; i++) {
        Name n = name_of(i);
        sum += t.visit(&n, t.data);
    }
    return sum;
}

static inline size_t renamed(Rename f, int i) {
    Name n = f(name_of(i), 10);
    return n.length * 100 + n.kind;
}

static inline Name *new_names(size_t n) { return (Name *)calloc(n, sizeof(Name)); }

static inline int say(const char *text) { return printf("%s, says C\n", text) + fflush(stdout); }

#endif
