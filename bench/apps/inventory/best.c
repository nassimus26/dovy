// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in C at its best: reference.c with the names written by hand,
// and the customers' orders found through a hash map, as in every other
// language (reference.c uses the customer's number as an index).

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PRODUCTS 1000
#define SLOTS 2048

typedef struct Entry {
    struct Entry *next;
    long long price, stock;  // the shelf's product, or the revenue in price
    char name[16];
} Entry;

typedef struct {
    Entry *slots[SLOTS];
    long long len;
} StrMap;

static unsigned hash(const char *s) {
    unsigned h = 2166136261u;
    while (*s) h = (h ^ (unsigned char)*s++) * 16777619u;
    return h;
}

static Entry *find(StrMap *m, const char *name) {
    for (Entry *e = m->slots[hash(name) & (SLOTS - 1)]; e; e = e->next)
        if (strcmp(e->name, name) == 0) return e;
    return NULL;
}

static Entry *insert(StrMap *m, const char *name, long long price, long long stock) {
    Entry *e = malloc(sizeof(Entry));
    unsigned i = hash(name) & (SLOTS - 1);
    strcpy(e->name, name);
    e->price = price;
    e->stock = stock;
    e->next = m->slots[i];
    m->slots[i] = e;
    m->len++;
    return e;
}

static void erase(StrMap *m, const char *name) {
    Entry **at = &m->slots[hash(name) & (SLOTS - 1)];
    while (strcmp((*at)->name, name) != 0) at = &(*at)->next;
    Entry *e = *at;
    *at = e->next;
    free(e);
    m->len--;
}

typedef struct {
    long long *keys;
    size_t cap, len;
} IntSet;

static void set_add(IntSet *s, long long key) {
    if ((s->len + 1) * 4 > s->cap * 3) {
        IntSet bigger = {calloc(s->cap * 2, sizeof(long long)), s->cap * 2, 0};
        for (size_t i = 0; i < s->cap; i++)
            if (s->keys[i]) set_add(&bigger, s->keys[i] - 1);
        free(s->keys);
        *s = bigger;
    }
    size_t i = (size_t)((unsigned long long)(key + 1) * 0x9E3779B97F4A7C15ull >> 24) & (s->cap - 1);
    while (s->keys[i] && s->keys[i] != key + 1) i = (i + 1) & (s->cap - 1);
    if (!s->keys[i]) {
        s->keys[i] = key + 1;  // 0 marks an empty slot
        s->len++;
    }
}

typedef struct {
    long long *v;
    size_t len, cap;
} Vec;

// The orders of each customer: the customers in the order they came, and a
// table of their places with linear probing.
typedef struct {
    long long customer;
    Vec orders;
} Buyer;

typedef struct {
    unsigned *slots;  // the place in `all`, plus one; 0 is empty
    Buyer *all;
    size_t cap, len;
} BuyerMap;

static size_t place(const BuyerMap *m, long long customer) {
    size_t i = (size_t)((unsigned long long)customer * 0x9E3779B97F4A7C15ull >> 24) & (m->cap - 1);
    while (m->slots[i] && m->all[m->slots[i] - 1].customer != customer) i = (i + 1) & (m->cap - 1);
    return i;
}

// The orders of `customer`, empty if it has none yet.
static Vec *orders_of(BuyerMap *m, long long customer) {
    size_t i = place(m, customer);
    if (m->slots[i]) return &m->all[m->slots[i] - 1].orders;
    if ((m->len + 1) * 4 > m->cap * 3) {
        m->cap *= 2;
        free(m->slots);
        m->slots = calloc(m->cap, sizeof(unsigned));
        m->all = realloc(m->all, m->cap * sizeof(Buyer));
        for (size_t b = 0; b < m->len; b++) m->slots[place(m, m->all[b].customer)] = (unsigned)b + 1;
        i = place(m, customer);
    }
    m->all[m->len] = (Buyer){customer, {0}};
    m->slots[i] = (unsigned)++m->len;
    return &m->all[m->len - 1].orders;
}

static int by_value(const void *a, const void *b) {
    long long x = *(const long long *)a, y = *(const long long *)b;
    return (x > y) - (x < y);
}

static int by_revenue(const void *a, const void *b) {
    const Entry *x = *(Entry *const *)a, *y = *(Entry *const *)b;
    if (x->price != y->price) return x->price > y->price ? -1 : 1;
    return strcmp(x->name, y->name);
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

static void name_of(char *p, long long k) {
    memcpy(p, "sku-", 4);
    *digits(p + 4, k) = 0;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long customers = size / 10 + 1;
    static StrMap shelf, revenue;
    char name[16];
    for (int k = 0; k < PRODUCTS; k++) {
        name_of(name, k);
        insert(&shelf, name, 1 + k % 97, 50 + k % 50);
    }
    BuyerMap buyers = {calloc(16, sizeof(unsigned)), malloc(16 * sizeof(Buyer)), 16, 0};
    IntSet pairs = {calloc(16, sizeof(long long)), 16, 0};
    long long rejected = 0, removed = 0, restocks = 0, x = 1;
    for (long long n = 0; n < size; n++) {
        x = x * 48271 % 2147483647;
        long long c = x % customers, k = x / 13 % PRODUCTS, qty = 1 + x / 7 % 5;
        name_of(name, k);
        Entry *p = find(&shelf, name);
        if (!p) {
            insert(&shelf, name, 1 + k % 97, 100);
            restocks++;
            continue;
        }
        if (p->stock < qty) {
            rejected++;
            erase(&shelf, name);
            removed++;
            continue;
        }
        p->stock -= qty;
        long long total = qty * p->price;
        Entry *r = find(&revenue, name);
        if (!r) r = insert(&revenue, name, 0, 0);
        r->price += total;
        Vec *o = orders_of(&buyers, c);
        if (o->len == o->cap) {
            o->cap = o->cap ? o->cap * 2 : 4;
            o->v = realloc(o->v, o->cap * sizeof(long long));
        }
        o->v[o->len++] = total;
        set_add(&pairs, c * PRODUCTS + k);
    }
    Entry **ranked = malloc(revenue.len * sizeof(Entry *));
    size_t nr = 0;
    for (int i = 0; i < SLOTS; i++)
        for (Entry *e = revenue.slots[i]; e; e = e->next) ranked[nr++] = e;
    qsort(ranked, nr, sizeof(Entry *), by_revenue);
    for (size_t i = 0; i < nr && i < 3; i++) printf("%s %lld\n", ranked[i]->name, ranked[i]->price);
    const Buyer *best = NULL;
    long long best_spent = -1;
    for (size_t b = 0; b < buyers.len; b++) {
        const Buyer *who = &buyers.all[b];
        long long spent = 0;
        for (size_t i = 0; i < who->orders.len; i++) spent += who->orders.v[i];
        if (spent > best_spent || (spent == best_spent && who->customer < best->customer)) {
            best = who;
            best_spent = spent;
        }
    }
    const Vec *mine = &best->orders;
    qsort(mine->v, mine->len, sizeof(long long), by_value);
    long long stock_left = 0;
    for (int i = 0; i < SLOTS; i++)
        for (Entry *e = shelf.slots[i]; e; e = e->next) stock_left += e->stock;
    printf("%zu %lld %lld %lld\n", buyers.len, best->customer, best_spent, mine->v[mine->len / 2]);
    printf("%zu %lld %lld %lld %lld\n", pairs.len, rejected, removed, restocks, stock_left);
    return 0;
}
