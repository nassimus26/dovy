// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in C: the nine steps of main.dovy. The customers and notes of the
// orders point into the text, the maps are open-addressing tables written
// here, macros stand for generics, a struct of a function and its numbers
// for a closure, and the JSON trees live in an arena. C has no light tasks:
// `track` gives the parcels to one thread per core.

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { ZONES = 64, TARIFFS = 8, TOUR = 100, THREADS = 4, DEPOTS = 16, LISTED = 1000, MOD = 1000000007 };
#define REPORT "parcels.json"

typedef struct { const char *p; int64_t n; } Str;
#define S(lit) ((Str){lit, sizeof(lit) - 1})

static const Str WORDS[32] = {
    S("amber"), S("birch"), S("cedar"), S("delta"), S("ember"), S("fjord"), S("grove"), S("haven"),
    S("inlet"), S("jetty"), S("knoll"), S("larch"), S("maple"), S("north"), S("ocean"), S("prism"),
    S("quartz"), S("ridge"), S("stone"), S("thorn"), S("umber"), S("vista"), S("water"), S("xenon"),
    S("yield"), S("zephyr"), S("bridge"), S("castle"), S("garden"), S("harbor"), S("island"), S("meadow"),
};
enum { STANDARD, EXPRESS, NIGHT, BULK };
static const Str SERVICES[4] = {S("standard"), S("express"), S("night"), S("bulk")};

static bool same(Str a, Str b) { return a.n == b.n && !memcmp(a.p, b.p, a.n); }
static int order(Str a, Str b) {
    int c = memcmp(a.p, b.p, a.n < b.n ? a.n : b.n);
    return c ? c : a.n < b.n ? -1 : a.n > b.n;
}

static int64_t next(int64_t *state, int64_t n) {
    *state = *state * 48271 % 2147483647;
    return *state % n;
}

static int64_t mix(int64_t check, int64_t n) { return (check * 31 + n) % MOD; }

static void *need(void *p) {
    if (!p) { fprintf(stderr, "out of memory\n"); exit(1); }
    return p;
}

// A text that grows.
typedef struct { char *p; int64_t n, cap; } Text;
static inline void room(Text *t, int64_t more) {
    if (t->n + more > t->cap) {
        t->cap = (t->cap + more) * 2;
        t->p = need(realloc(t->p, t->cap));
    }
}
static inline void put(Text *t, Str s) { room(t, s.n); memcpy(t->p + t->n, s.p, s.n); t->n += s.n; }
static inline void put_char(Text *t, char c) { room(t, 1); t->p[t->n++] = c; }
static inline void put_int(Text *t, int64_t v) {
    char d[20];
    int k = 20;
    do d[--k] = '0' + v % 10; while (v /= 10);
    put(t, (Str){d + k, 20 - k});
}

// ---------------------------------------------------------------- write

static Text write_orders(int64_t size) {
    int64_t customers = size / 256 + 1, dice = 1;
    Text t = {need(malloc(size * 72 + 64)), 0, size * 72 + 64};
    for (int64_t id = 0; id < size; id++) {
        Str family = WORDS[next(&dice, 32)];
        int64_t number = next(&dice, customers), zone = next(&dice, ZONES), grams = 100 + next(&dice, 29900);
        Str service = SERVICES[next(&dice, 4)];
        int64_t x = next(&dice, 10000), y = next(&dice, 10000);
        Str first = WORDS[next(&dice, 32)], second = WORDS[next(&dice, 32)];
        int64_t box = next(&dice, 1000);
        bool quoted = next(&dice, 8) == 0;
        int64_t damage = next(&dice, 40);
        put_int(&t, id); put_char(&t, ';'); put(&t, family); put_char(&t, '-'); put_int(&t, number);
        put_char(&t, ';'); put_int(&t, damage == 3 ? zone + ZONES : zone); put_char(&t, ';');
        put_int(&t, grams / 1000); put_char(&t, damage == 1 ? 'x' : '.');
        put_char(&t, '0' + grams / 100 % 10); put_char(&t, '0' + grams / 10 % 10); put_char(&t, '0' + grams % 10);
        put_char(&t, ';'); put(&t, damage == 2 ? S("rocket") : service);
        if (damage != 0) {
            put_char(&t, ';'); put_int(&t, x); put_char(&t, ';'); put_int(&t, y); put_char(&t, ';');
            if (quoted) {
                put_char(&t, '"'); put(&t, first); put(&t, S(" \"\"")); put(&t, second); put(&t, S("\"\"; box"));
                put_int(&t, box); put_char(&t, '"');
            } else {
                put(&t, first); put_char(&t, ' '); put(&t, second); put(&t, S(" box")); put_int(&t, box);
            }
        }
        put_char(&t, '\n');
    }
    return t;
}

// ---------------------------------------------------------------- parse

typedef struct {
    int64_t id;
    Str customer, note;
    int64_t zone, grams, x, y;
    int32_t account, service;
} Order;

typedef enum { FINE, MISSING, BAD_NUMBER, BAD_SERVICE, BAD_ZONE } Damage;

typedef struct { const char *p; int64_t at, n; } Reader;

static Damage field(Reader *r, Str *out) {
    int64_t start = r->at, i = start;
    while (r->p[i] != ';' && r->p[i] != '\n') i++;
    r->at = i;
    if (i == start) return MISSING;
    if (r->p[i] == ';') r->at = i + 1;
    *out = (Str){r->p + start, i - start};
    return FINE;
}

static Damage number(Reader *r, char end, int64_t *out) {
    int64_t i = r->at, n = 0;
    while (r->p[i] >= '0' && r->p[i] <= '9') n = n * 10 + (r->p[i++] - '0');
    char c = r->p[i];
    if (i == r->at) return c == '\n' ? MISSING : BAD_NUMBER;
    r->at = i;
    if (c != end) return BAD_NUMBER;
    r->at = i + 1;
    *out = n;
    return FINE;
}

// The last field: the rest of the line, or a quoted text, which is copied
// over itself without its doubled quotes.
static Str note(Reader *r) {
    char *p = (char *)r->p;
    int64_t start = r->at;
    if (p[start] != '"') {
        while (p[r->at] != '\n') r->at++;
        return (Str){p + start, r->at - start};
    }
    int64_t to = ++start, i = start;
    for (;; i++) {
        if (p[i] == '"' && p[++i] != '"') break;
        p[to++] = p[i];
    }
    r->at = i;
    return (Str){p + start, to - start};
}

#define TRY(call) do { Damage d_ = call; if (d_ != FINE) return d_; } while (0)

static Damage read_order(Reader *r, Order *o) {
    int64_t whole, rest;
    Str service;
    TRY(number(r, ';', &o->id));
    TRY(field(r, &o->customer));
    TRY(number(r, ';', &o->zone));
    if (o->zone >= ZONES) return BAD_ZONE;
    TRY(number(r, '.', &whole));
    TRY(number(r, ';', &rest));
    o->grams = whole * 1000 + rest;
    TRY(field(r, &service));
    int s = 0;
    while (s < 4 && !same(service, SERVICES[s])) s++;
    if (s == 4) return BAD_SERVICE;
    o->service = s;
    TRY(number(r, ';', &o->x));
    TRY(number(r, ';', &o->y));
    o->note = note(r);
    o->account = 0;
    return FINE;
}

typedef struct { Order *p; int64_t n; } Orders;

static Orders parse_orders(Text text, int64_t size) {
    Orders out = {need(malloc(size * sizeof(Order))), 0};
    int64_t bad[5] = {0}, grams = 0, noted = 0;
    Reader r = {text.p, 0, text.n};
    while (r.at < r.n) {
        Order *o = &out.p[out.n];
        Damage d = read_order(&r, o);
        if (d == FINE) { grams += o->grams; noted += o->note.n; out.n++; } else bad[d]++;
        while (r.p[r.at] != '\n') r.at++;
        r.at++;
    }
    printf("parse %ld %ld %ld %ld %ld %ld %ld\n", out.n, bad[MISSING], bad[BAD_NUMBER], bad[BAD_SERVICE], bad[BAD_ZONE], grams, noted);
    return out;
}

// ---------------------------------------------------------------- group

typedef struct { Str name; int64_t orders, grams; uint64_t zones; int32_t index; } Account;
typedef struct { Account *p; int64_t n; } Accounts;
typedef struct { int32_t zone, service; } Lane;

static inline uint64_t blend(uint64_t a, uint64_t b) {
    __uint128_t m = (__uint128_t)a * b;
    return (uint64_t)m ^ (uint64_t)(m >> 64);
}
static inline uint64_t hash_int(int64_t v) { return blend(v ^ 0x9e3779b97f4a7c15ull, 0xe7037ed1a0b428dbull); }
static inline uint64_t hash_lane(Lane l) { return hash_int((int64_t)l.zone << 32 | l.service); }
static inline uint64_t hash_str(Str s) {
    uint64_t h = s.n, w;
    const char *p = s.p;
    int64_t n = s.n;
    for (; n >= 8; n -= 8, p += 8) { memcpy(&w, p, 8); h = blend(h ^ w, 0xe7037ed1a0b428dbull); }
    w = 0;
    if (n >= 4) { uint32_t a, b; memcpy(&a, p, 4); memcpy(&b, p + n - 4, 4); w = (uint64_t)a << 32 | b; }
    else if (n > 0) w = (uint64_t)(uint8_t)p[0] << 16 | (uint64_t)(uint8_t)p[n >> 1] << 8 | (uint8_t)p[n - 1];
    return blend(h ^ w, 0x9e3779b97f4a7c15ull);
}
static inline bool same_int(int64_t a, int64_t b) { return a == b; }
static inline bool same_lane(Lane a, Lane b) { return a.zone == b.zone && a.service == b.service; }

// A map from K to a count, and `at`, which gives the place of a key's
// value, zero when it is new. A slot keeps its key's hash, never zero.
#define MAP(Name, K, hash_of, eq)                                                               \
    typedef struct { K key; int64_t value; uint64_t hash; } Name##Slot;                         \
    typedef struct { Name##Slot *slots; int64_t cap, n; } Name;                                 \
    static void Name##_grow(Name *m) {                                                          \
        Name old = *m;                                                                          \
        m->cap = old.cap ? old.cap * 2 : 16;                                                    \
        m->slots = need(calloc(m->cap, sizeof(Name##Slot)));                                    \
        for (int64_t i = 0; i < old.cap; i++) {                                                 \
            if (!old.slots[i].hash) continue;                                                   \
            uint64_t k = old.slots[i].hash & (m->cap - 1);                                      \
            while (m->slots[k].hash) k = (k + 1) & (m->cap - 1);                                \
            m->slots[k] = old.slots[i];                                                         \
        }                                                                                       \
        free(old.slots);                                                                        \
    }                                                                                           \
    static inline int64_t *Name##_at(Name *m, K key) {                                          \
        if ((m->n + 1) * 4 > m->cap * 3) Name##_grow(m);                                        \
        uint64_t hash = hash_of(key) | 1ull << 63, i = hash & (m->cap - 1);                     \
        for (; m->slots[i].hash; i = (i + 1) & (m->cap - 1))                                    \
            if (m->slots[i].hash == hash && eq(m->slots[i].key, key)) return &m->slots[i].value;\
        m->slots[i] = (Name##Slot){key, 0, hash};                                               \
        m->n++;                                                                                 \
        return &m->slots[i].value;                                                              \
    }
MAP(IntMap, int64_t, hash_int, same_int)
MAP(LaneMap, Lane, hash_lane, same_lane)
MAP(StrMap, Str, hash_str, same)

// `tally` for one kind of map: the sum of `amount` under each `key`, both
// expressions over the order `o`.
#define TALLY(Map, map, orders, key, amount)                                                    \
    for (int64_t i_ = 0; i_ < (orders).n; i_++) {                                               \
        const Order *o = &(orders).p[i_];                                                       \
        *Map##_at(&map, key) += amount;                                                         \
    }

static Accounts group_orders(Orders orders) {
    Accounts accounts = {NULL, 0};
    int64_t cap = 0;
    StrMap by_name = {0};
    for (int64_t i = 0; i < orders.n; i++) {
        Order *o = &orders.p[i];
        int64_t *known = StrMap_at(&by_name, o->customer);
        if (!*known) {
            if (accounts.n == cap) accounts.p = need(realloc(accounts.p, (cap = cap ? cap * 2 : 64) * sizeof(Account)));
            accounts.p[accounts.n] = (Account){.name = o->customer, .index = accounts.n};
            *known = ++accounts.n;
        }
        Account *a = &accounts.p[o->account = *known - 1];
        a->orders++;
        a->grams += o->grams;
        a->zones |= 1ull << o->zone;
    }
    free(by_name.slots);
    int64_t visited = 0;
    for (int64_t i = 0; i < accounts.n; i++) visited += __builtin_popcountll(accounts.p[i].zones);

    IntMap zones = {0};
    TALLY(IntMap, zones, orders, o->zone, o->grams)
    int64_t top = 0;
    for (int64_t z = 0; z < ZONES; z++) if (*IntMap_at(&zones, z) > *IntMap_at(&zones, top)) top = z;
    LaneMap lanes = {0};
    TALLY(LaneMap, lanes, orders, ((Lane){o->zone, o->service}), 1)
    int64_t busiest = 0;
    for (int64_t i = 0; i < lanes.cap; i++) if (lanes.slots[i].value > busiest) busiest = lanes.slots[i].value;

    StrMap words = {0};
    IntMap cells = {0};
    for (int64_t i = 0; i < orders.n; i++) {
        const Order *o = &orders.p[i];
        const char *p = o->note.p, *end = p + o->note.n;
        for (;;) {
            const char *q = p;
            while (q < end && *q != ' ') q++;
            ++*StrMap_at(&words, (Str){p, q - p});
            if (q == end) break;
            p = q + 1;
        }
        IntMap_at(&cells, o->x / 50 * 200 + o->y / 50);
    }
    Str word = {"", 0};
    int64_t uses = 0;
    for (int64_t i = 0; i < words.cap; i++) {
        StrMapSlot *s = &words.slots[i];
        if (s->hash && (s->value > uses || (s->value == uses && order(s->key, word) < 0))) { word = s->key; uses = s->value; }
    }
    printf("group %ld %ld %ld %ld %ld %ld %ld %.*s %ld %ld\n", accounts.n, visited, top, *IntMap_at(&zones, top), lanes.n,
           busiest, words.n, (int)word.n, word.p, uses, cells.n);
    free(zones.slots); free(lanes.slots); free(words.slots); free(cells.slots);
    return accounts;
}

// ---------------------------------------------------------------- price

// A rule: a function and what it needs, called through its pointer.
typedef struct Rule Rule;
struct Rule {
    int64_t (*apply)(const Rule *self, const Order *o, int64_t cents);
    int64_t a, b, c;
    const int64_t *table;
    const Account *accounts;
};
static int64_t base(const Rule *r, const Order *o, int64_t cents) { return cents + r->table[o->service]; }
static int64_t weight(const Rule *r, const Order *o, int64_t cents) { return o->grams > r->a ? cents + (o->grams - r->a) * r->b / 1000 : cents; }
static int64_t distance(const Rule *r, const Order *o, int64_t cents) { return cents + (labs(o->x - r->a) + labs(o->y - r->b)) * r->c / 100; }
static int64_t surcharge(const Rule *r, const Order *o, int64_t cents) { return cents + r->table[o->zone]; }
static int64_t loyalty(const Rule *r, const Order *o, int64_t cents) { return r->accounts[o->account].orders >= r->a ? cents - cents * r->b / 100 : cents; }

// A promotion: a function with the numbers or promotions it captured.
typedef struct Promotion Promotion;
struct Promotion {
    int64_t (*call)(const Promotion *self, const Order *o, int64_t cents);
    int64_t n, percent;
    const Promotion *first, *second;
};
static int64_t every_nth(const Promotion *p, const Order *o, int64_t cents) { return o->id % p->n == 0 ? cents - cents * p->percent / 100 : cents; }
static int64_t heavy(const Promotion *p, const Order *o, int64_t cents) { return o->grams > p->n ? cents - cents * p->percent / 100 : cents; }
static int64_t round_up(const Promotion *p, const Order *o, int64_t cents) { (void)o; return (cents + p->n - 1) / p->n * p->n; }
static int64_t chain(const Promotion *p, const Order *o, int64_t cents) { return p->second->call(p->second, o, p->first->call(p->first, o, cents)); }

static int64_t *price_orders(Orders orders, Accounts accounts) {
    int64_t *best = need(malloc(orders.n * sizeof(int64_t))), check = 0, total = 0;
    for (int64_t i = 0; i < orders.n; i++) best[i] = 1ll << 40;
    for (int64_t t = 0; t < TARIFFS; t++) {
        int64_t surcharges[ZONES], prices[4] = {400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t};
        for (int64_t z = 0; z < ZONES; z++) surcharges[z] = (z * 37 + t * 11) % 90;
        Rule rules[5] = {
            {.apply = base, .table = prices},
            {.apply = weight, .a = 1000 + 500 * t, .b = 80 + 5 * t},
            {.apply = distance, .a = 1400 * t, .b = 10000 - 1400 * t, .c = 12 + t},
            {.apply = surcharge, .table = surcharges},
        };
        int64_t count = 4, sum = 0;
        if (t % 2 == 1) rules[count++] = (Rule){.apply = loyalty, .a = 4 + t, .b = 3 + t, .accounts = accounts.p};
        Promotion nth = {.call = every_nth, .n = 7 + t, .percent = 10}, big = {.call = heavy, .n = 20000 - 500 * t, .percent = 5};
        Promotion up = {.call = round_up, .n = 5}, two = {.call = chain, .first = &nth, .second = &big};
        Promotion promotion = {.call = chain, .first = &two, .second = &up};
        for (int64_t i = 0; i < orders.n; i++) {
            const Order *o = &orders.p[i];
            int64_t cents = 0;
            for (int64_t k = 0; k < count; k++) cents = rules[k].apply(&rules[k], o, cents);
            cents = promotion.call(&promotion, o, cents);
            sum += cents;
            if (cents < best[i]) best[i] = cents;
        }
        check = mix(check, sum);
    }
    for (int64_t i = 0; i < orders.n; i++) total += best[i];
    printf("price %ld %ld\n", total, check);
    return best;
}

// ---------------------------------------------------------------- sort

typedef struct { int64_t zone, cents, id, at; } Ranked;
typedef struct { int64_t grams, id; } Load;
typedef const Account *AccountRef;
typedef struct { Str name; int64_t index; } Named;

// A quicksort of `T`, with `less` put inline: every turn moves the smaller
// elements left of the pivot without a branch the processor could guess
// wrong, and short runs are sorted by insertion.
#define SORT(Name, T, less)                                                                                   \
    static inline T Name##_middle(T a, T b, T c) {                                                            \
        return less(a, b) ? (less(b, c) ? b : less(a, c) ? c : a) : (less(a, c) ? a : less(b, c) ? c : b);    \
    }                                                                                                         \
    static void Name(T *a, int64_t n) {                                                                       \
        while (n > 20) {                                                                                      \
            int64_t e = n / 8, small = 0;                                                                     \
            T pivot = Name##_middle(Name##_middle(a[0], a[e], a[2 * e]), Name##_middle(a[3 * e], a[4 * e], a[5 * e]),\
                                    Name##_middle(a[6 * e], a[7 * e], a[n - 1]));                             \
            for (int64_t i = 0; i < n; i++) {                                                                 \
                T v = a[i];                                                                                   \
                a[i] = a[small];                                                                              \
                a[small] = v;                                                                                 \
                small += less(v, pivot);                                                                      \
            }                                                                                                 \
            /* The pivot is one of the rest: it goes first there. */                                          \
            int64_t at = small;                                                                               \
            while (less(pivot, a[at])) at++;                                                                  \
            a[at] = a[small];                                                                                 \
            a[small] = pivot;                                                                                 \
            int64_t rest = n - small - 1;                                                                     \
            if (small < rest) { Name(a, small); a += small + 1; n = rest; }                                   \
            else { Name(a + small + 1, rest); n = small; }                                                    \
        }                                                                                                     \
        for (int64_t i = 1; i < n; i++) {                                                                     \
            T v = a[i];                                                                                       \
            int64_t j = i;                                                                                    \
            for (; j > 0 && less(v, a[j - 1]); j--) a[j] = a[j - 1];                                          \
            a[j] = v;                                                                                         \
        }                                                                                                     \
    }
static inline bool ranked_less(Ranked a, Ranked b) {
    // Without a branch, since the processor could not guess it.
    return (a.zone < b.zone) | ((a.zone == b.zone) & ((a.cents > b.cents) | ((a.cents == b.cents) & (a.id < b.id))));
}
static inline bool name_less(Named a, Named b) { return order(a.name, b.name) < 0; }
SORT(sort_ranked, Ranked, ranked_less)
SORT(sort_names, Named, name_less)

// A binary heap of `T`, whose first element is the one `before` puts
// first, and `largest`: the `k` elements that `before` puts last.
#define HEAP(Name, T, before)                                                                   \
    typedef struct { T *items; int64_t n; } Name;                                               \
    static void Name##_push(Name *h, T item) {                                                  \
        int64_t i = h->n++;                                                                     \
        while (i > 0 && before(item, h->items[(i - 1) / 2])) { h->items[i] = h->items[(i - 1) / 2]; i = (i - 1) / 2; } \
        h->items[i] = item;                                                                     \
    }                                                                                           \
    static T Name##_pop(Name *h) {                                                              \
        T first = h->items[0], last = h->items[--h->n];                                         \
        int64_t i = 0, n = h->n;                                                                \
        for (int64_t c; (c = 2 * i + 1) < n; i = c) {                                           \
            if (c + 1 < n && before(h->items[c + 1], h->items[c])) c++;                         \
            if (!before(h->items[c], last)) break;                                              \
            h->items[i] = h->items[c];                                                          \
        }                                                                                       \
        h->items[i] = last;                                                                     \
        return first;                                                                           \
    }                                                                                           \
    static inline void Name##_offer(Name *h, int64_t k, T item) {                               \
        if (h->n < k) Name##_push(h, item);                                                     \
        else if (before(h->items[0], item)) { Name##_pop(h); Name##_push(h, item); }            \
    }
static inline bool load_before(Load a, Load b) { return a.grams < b.grams || (a.grams == b.grams && a.id < b.id); }
static inline bool account_before(AccountRef a, AccountRef b) { return a->grams < b->grams || (a->grams == b->grams && a->index < b->index); }
HEAP(LoadHeap, Load, load_before)
HEAP(AccountHeap, AccountRef, account_before)

static Ranked *sort_orders(Orders orders, const int64_t *prices, Accounts accounts) {
    Ranked *ranked = need(malloc((orders.n + 1) * sizeof(Ranked)));
    for (int64_t i = 0; i < orders.n; i++) ranked[i] = (Ranked){orders.p[i].zone, prices[i], orders.p[i].id, i};
    sort_ranked(ranked, orders.n);
    int64_t check = 0, names = 0, heaviest = 0, loyal = 0;
    for (int64_t i = 0; i < orders.n; i++) check = mix(check, ranked[i].id);
    Named *by_name = need(malloc((accounts.n + 1) * sizeof(Named)));
    for (int64_t i = 0; i < accounts.n; i++) by_name[i] = (Named){accounts.p[i].name, i};
    sort_names(by_name, accounts.n);
    for (int64_t i = 0; i < accounts.n; i++) names = mix(names, by_name[i].index);
    free(by_name);
    Load loads[1000];
    LoadHeap lh = {loads, 0};
    for (int64_t i = 0; i < orders.n; i++) LoadHeap_offer(&lh, 1000, (Load){orders.p[i].grams, orders.p[i].id});
    while (lh.n > 0) heaviest = mix(heaviest, LoadHeap_pop(&lh).id);
    AccountRef refs[1000];
    AccountHeap ah = {refs, 0};
    for (int64_t i = 0; i < accounts.n; i++) AccountHeap_offer(&ah, 1000, &accounts.p[i]);
    while (ah.n > 0) loyal = mix(loyal, AccountHeap_pop(&ah)->index);
    printf("sort %ld %ld %ld %ld\n", check, names, heaviest, loyal);
    return ranked;
}

// ---------------------------------------------------------------- index

typedef struct Node { int64_t key, at; struct Node *left, *right; } Node;

static int64_t insert(Node **root, int64_t key, int64_t at) {
    int64_t depth = 1;
    Node **link = root;
    for (; *link; depth++) link = key < (*link)->key ? &(*link)->left : &(*link)->right;
    Node *n = need(malloc(sizeof(Node)));
    *n = (Node){key, at, NULL, NULL};
    *link = n;
    return depth;
}

static const Node *find(const Node *n, int64_t key) {
    while (n && n->key != key) n = key < n->key ? n->left : n->right;
    return n;
}

static bool take(Node **root, int64_t key) {
    Node **link = root;
    while (*link && (*link)->key != key) link = key < (*link)->key ? &(*link)->left : &(*link)->right;
    Node *n = *link;
    if (!n) return false;
    if (n->left && n->right) {
        // The smallest of the right side takes this node's place.
        link = &n->right;
        while ((*link)->left) link = &(*link)->left;
        Node *least = *link;
        n->key = least->key;
        n->at = least->at;
        n = least;
        *link = n->right;
    } else {
        *link = n->left ? n->left : n->right;
    }
    free(n);
    return true;
}

static int64_t walk(const Node *n, int64_t check) { return n ? walk(n->right, mix(walk(n->left, check), n->at)) : check; }
static void drop(Node *n) { if (n) { drop(n->left); drop(n->right); free(n); } }
static int64_t key_of(int64_t id) { return id * 2654435761 % 4294967296; }

static void index_orders(Orders orders, int64_t size) {
    Node *root = NULL;
    int64_t depth = 0, found = 0, sum = 0, removed = 0;
    for (int64_t i = 0; i < orders.n; i++) {
        int64_t d = insert(&root, key_of(orders.p[i].id), i);
        if (d > depth) depth = d;
    }
    for (int64_t q = 0; q < 2 * size; q++) {
        const Node *n = find(root, key_of(q));
        if (n) { found++; sum += n->at; }
    }
    for (int64_t q = 0; q < size; q += 2) removed += take(&root, key_of(q));
    printf("index %ld %ld %ld %ld %ld\n", depth, found, sum, removed, walk(root, 0));
    drop(root);
}

// ---------------------------------------------------------------- route

typedef struct { int64_t x, y, id; } Stop;
typedef struct { int64_t millis, check; } Tour;
static const Stop HUB = {5000, 5000, 0};

static inline double between(Stop a, Stop b) {
    int64_t dx = a.x - b.x, dy = a.y - b.y;
    return sqrt((double)(dx * dx + dy * dy));
}

// The stops from the hub and back: each time the nearest one next, then
// pairs of legs crossed over while that makes the tour shorter.
static Tour plan(Stop *stops, int64_t n) {
    Stop from = HUB;
    for (int64_t i = 0; i < n; i++) {
        int64_t best = i, least = 1ll << 62;
        for (int64_t j = i; j < n; j++) {
            int64_t dx = stops[j].x - from.x, dy = stops[j].y - from.y, d = dx * dx + dy * dy;
            if (d < least) { least = d; best = j; }
        }
        from = stops[best];
        stops[best] = stops[i];
        stops[i] = from;
    }
    bool better = true;
    for (int pass = 0; better && pass < 4; pass++) {
        better = false;
        for (int64_t i = 0; i < n - 1; i++) {
            Stop a = i == 0 ? HUB : stops[i - 1], b = stops[i];
            double ab = between(a, b);
            for (int64_t j = i + 1; j < n; j++) {
                Stop c = stops[j], d = j + 1 == n ? HUB : stops[j + 1];
                if (between(a, c) + between(b, d) < ab + between(c, d) - 0.0000001) {
                    for (int64_t l = i, r = j; l < r; l++, r--) { Stop t = stops[l]; stops[l] = stops[r]; stops[r] = t; }
                    b = c;
                    ab = between(a, b);
                    better = true;
                }
            }
        }
    }
    double length = 0;
    int64_t check = 0;
    from = HUB;
    for (int64_t i = 0; i < n; i++) {
        length += between(from, stops[i]);
        check = mix(check, stops[i].id);
        from = stops[i];
    }
    length += between(from, HUB);
    return (Tour){(int64_t)floor(length * 1000), check};
}

typedef struct { Stop *stops; int64_t n; Tour tour; } Job;
static Job *jobs;
static int64_t job_count;
static atomic_long next_job;

static void *route_worker(void *arg) {
    (void)arg;
    for (long i; (i = atomic_fetch_add(&next_job, 1)) < job_count;) jobs[i].tour = plan(jobs[i].stops, jobs[i].n);
    return NULL;
}

static void route_orders(Orders orders, const Ranked *ranked) {
    Stop *stops = need(malloc((orders.n + 1) * sizeof(Stop)));
    jobs = need(malloc((orders.n / TOUR + ZONES + 1) * sizeof(Job)));
    for (int64_t i = 0, zone = -1; i < orders.n; i++) {
        const Order *o = &orders.p[ranked[i].at];
        if (o->zone != zone || jobs[job_count - 1].n == TOUR) jobs[job_count++] = (Job){.stops = &stops[i]};
        zone = o->zone;
        jobs[job_count - 1].n++;
        stops[i] = (Stop){o->x, o->y, o->id};
    }
    pthread_t threads[THREADS];
    for (int t = 0; t < THREADS; t++) pthread_create(&threads[t], NULL, route_worker, NULL);
    for (int t = 0; t < THREADS; t++) pthread_join(threads[t], NULL);
    int64_t millis = 0, check = 0;
    for (int64_t i = 0; i < job_count; i++) { millis += jobs[i].tour.millis; check = mix(check, jobs[i].tour.check); }
    printf("route %ld %ld %ld\n", job_count, millis, check);
    free(stops);
    free(jobs);
}

// ---------------------------------------------------------------- track

typedef struct { int64_t minutes; bool delivered; } Arrival;
typedef struct { pthread_mutex_t lock; int64_t parcels, minutes; } Depot;
enum { BOOKED, LOADED, MOVING, HELD, DELIVERED };

// A bounded channel: a ring, a lock and two conditions.
enum { CAPACITY = 1024 };
static Arrival ring[CAPACITY];
static int64_t ring_head, ring_len;
static pthread_mutex_t ring_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t not_empty = PTHREAD_COND_INITIALIZER, not_full = PTHREAD_COND_INITIALIZER;
static int waiting_empty, waiting_full;

static void send(Arrival a) {
    pthread_mutex_lock(&ring_lock);
    while (ring_len == CAPACITY) { waiting_full++; pthread_cond_wait(&not_full, &ring_lock); waiting_full--; }
    ring[(ring_head + ring_len++) % CAPACITY] = a;
    if (waiting_empty) pthread_cond_signal(&not_empty);
    pthread_mutex_unlock(&ring_lock);
}

static Arrival receive(void) {
    pthread_mutex_lock(&ring_lock);
    while (ring_len == 0) { waiting_empty++; pthread_cond_wait(&not_empty, &ring_lock); waiting_empty--; }
    Arrival a = ring[ring_head];
    ring_head = (ring_head + 1) % CAPACITY;
    ring_len--;
    if (waiting_full) pthread_cond_signal(&not_full);
    pthread_mutex_unlock(&ring_lock);
    return a;
}

// What happens to a parcel in at most 24 scans.
static Arrival journey(int64_t id) {
    int64_t dice = id + 1, minutes = 0;
    int state = BOOKED;
    for (int k = 0; k < 24 && state != DELIVERED; k++) {
        int64_t roll = next(&dice, 240), event = roll % 4;
        minutes += roll / 4;
        switch (state) {
            case BOOKED: state = event == 0 ? BOOKED : LOADED; break;
            case LOADED: state = event == 1 ? HELD : MOVING; break;
            case MOVING: state = event == 3 ? HELD : event == 2 ? DELIVERED : MOVING; break;
            case HELD: minutes += 30; state = MOVING; break;
        }
    }
    return (Arrival){minutes, state == DELIVERED};
}

static Orders tracked;
static atomic_long next_parcel;
static Depot depots[DEPOTS];

static void *track_worker(void *arg) {
    (void)arg;
    for (long i; (i = atomic_fetch_add(&next_parcel, 1)) < tracked.n;) {
        Arrival a = journey(tracked.p[i].id);
        Depot *d = &depots[tracked.p[i].zone % DEPOTS];
        pthread_mutex_lock(&d->lock);
        d->parcels++;
        d->minutes += a.minutes;
        pthread_mutex_unlock(&d->lock);
        send(a);
    }
    return NULL;
}

static void track_orders(Orders orders) {
    tracked = orders;
    for (int i = 0; i < DEPOTS; i++) pthread_mutex_init(&depots[i].lock, NULL);
    long cores = sysconf(_SC_NPROCESSORS_ONLN);
    pthread_t *threads = need(malloc(cores * sizeof(pthread_t)));
    for (long t = 0; t < cores; t++) pthread_create(&threads[t], NULL, track_worker, NULL);
    int64_t minutes = 0, longest = 0, delivered = 0, hours[64] = {0}, spread = 0, check = 0;
    for (int64_t i = 0; i < orders.n; i++) {
        Arrival a = receive();
        minutes += a.minutes;
        if (a.minutes > longest) longest = a.minutes;
        delivered += a.delivered;
        hours[a.minutes / 60]++;
    }
    for (long t = 0; t < cores; t++) pthread_join(threads[t], NULL);
    free(threads);
    for (int h = 0; h < 64; h++) spread = mix(spread, hours[h]);
    for (int i = 0; i < DEPOTS; i++) check = mix(check, depots[i].parcels * 1000003 + depots[i].minutes);
    printf("track %ld %ld %ld %ld %ld\n", minutes, longest, delivered, spread, check);
}

// ---------------------------------------------------------------- report

// An arena: blocks given out in order and freed together.
typedef struct Block { struct Block *before; } Block;
typedef struct { Block *blocks; char *at, *end; } Arena;
static void *arena(Arena *a, int64_t n) {
    n = (n + 15) & ~15ll;
    if (n > a->end - a->at) {
        int64_t size = n > 1 << 20 ? n : 1 << 20;
        Block *b = need(malloc(size + 16));
        b->before = a->blocks;
        a->blocks = b;
        a->at = (char *)b + 16;
        a->end = a->at + size;
    }
    void *p = a->at;
    a->at += n;
    return p;
}
static void arena_free(Arena *a) {
    for (Block *b = a->blocks, *before; b; b = before) { before = b->before; free(b); }
    *a = (Arena){0};
}

typedef enum { FLAG, NUMBER, TEXT, ARRAY, OBJECT } Kind;
typedef struct Json Json;
typedef struct Field Field;
struct Json {
    Kind kind;
    union {
        bool on;
        int64_t number;
        Str text;
        struct { Json *items; int64_t count; };
        struct { Field *fields; int64_t field_count; };
    };
};
struct Field { Str key; Json item; };

// A list that grows in an arena.
#define PUSH(a, list, n, cap, item)                                                             \
    do {                                                                                        \
        if ((n) == (cap)) {                                                                     \
            int64_t cap_ = (cap) ? (cap) * 2 : 4;                                               \
            void *p_ = arena(a, cap_ * sizeof(*(list)));                                        \
            if (n) memcpy(p_, list, (n) * sizeof(*(list)));                                     \
            (list) = p_;                                                                        \
            (cap) = cap_;                                                                       \
        }                                                                                       \
        (list)[(n)++] = (item);                                                                 \
    } while (0)

static void write_text(Str s, Text *out) {
    put_char(out, '"');
    int64_t start = 0;
    for (int64_t i = 0; i < s.n; i++)
        if (s.p[i] == '"' || s.p[i] == '\\') {
            put(out, (Str){s.p + start, i - start});
            put_char(out, '\\');
            start = i;
        }
    put(out, (Str){s.p + start, s.n - start});
    put_char(out, '"');
}

static void write_json(const Json *v, Text *out) {
    switch (v->kind) {
        case FLAG: put(out, v->on ? S("true") : S("false")); break;
        case NUMBER: put_int(out, v->number); break;
        case TEXT: write_text(v->text, out); break;
        case ARRAY:
            put_char(out, '[');
            for (int64_t i = 0; i < v->count; i++) {
                if (i > 0) put_char(out, ',');
                write_json(&v->items[i], out);
            }
            put_char(out, ']');
            break;
        case OBJECT:
            put_char(out, '{');
            for (int64_t i = 0; i < v->field_count; i++) {
                if (i > 0) put_char(out, ',');
                write_text(v->fields[i].key, out);
                put_char(out, ':');
                write_json(&v->fields[i].item, out);
            }
            put_char(out, '}');
            break;
    }
}

// The text ends with a zero byte, which no rule accepts.
typedef struct { const char *p; int64_t at, n; Arena *arena; } JsonReader;

static bool expect(JsonReader *r, char c) {
    if (r->p[r->at] != c) return false;
    r->at++;
    return true;
}

// A string without escapes points into the text.
static bool read_string(JsonReader *r, Str *out) {
    if (!expect(r, '"')) return false;
    int64_t start = r->at, i = start;
    while (r->p[i] != '"' && r->p[i] != '\\') if (i++ >= r->n) return false;
    if (r->p[i] == '"') {
        *out = (Str){r->p + start, i - start};
        r->at = i + 1;
        return true;
    }
    int64_t end = i;
    while (r->p[end] != '"') {
        if (r->p[end] == '\\') end++;
        if (end++ >= r->n) return false;
    }
    char *to = arena(r->arena, end - start);
    int64_t n = i - start;
    memcpy(to, r->p + start, n);
    for (; i < end; i++) {
        if (r->p[i] == '\\') i++;
        to[n++] = r->p[i];
    }
    *out = (Str){to, n};
    r->at = end + 1;
    return true;
}

static bool word(JsonReader *r, Str w) {
    if (r->n - r->at < w.n || memcmp(r->p + r->at, w.p, w.n)) return false;
    r->at += w.n;
    return true;
}

static bool read_json(JsonReader *r, Json *out) {
    char c = r->p[r->at];
    if (c == '{') {
        r->at++;
        *out = (Json){.kind = OBJECT};
        int64_t cap = 0;
        do {
            Field f;
            if (!read_string(r, &f.key) || !expect(r, ':') || !read_json(r, &f.item)) return false;
            PUSH(r->arena, out->fields, out->field_count, cap, f);
        } while (expect(r, ','));
        return expect(r, '}');
    }
    if (c == '[') {
        r->at++;
        *out = (Json){.kind = ARRAY};
        int64_t cap = 0;
        if (r->p[r->at] != ']')
            do {
                Json item;
                if (!read_json(r, &item)) return false;
                PUSH(r->arena, out->items, out->count, cap, item);
            } while (expect(r, ','));
        return expect(r, ']');
    }
    if (c == '"') { out->kind = TEXT; return read_string(r, &out->text); }
    if (c == 't') { *out = (Json){.kind = FLAG, .on = true}; return word(r, S("true")); }
    if (c == 'f') { *out = (Json){.kind = FLAG, .on = false}; return word(r, S("false")); }
    int64_t start = r->at, n = 0;
    while (r->p[r->at] >= '0' && r->p[r->at] <= '9') n = n * 10 + (r->p[r->at++] - '0');
    *out = (Json){.kind = NUMBER, .number = n};
    return r->at > start;
}

typedef struct { int64_t values, numbers, texts, flags; } Totals;

static void count_json(const Json *v, Totals *t) {
    t->values++;
    switch (v->kind) {
        case FLAG: t->flags += v->on; break;
        case NUMBER: t->numbers += v->number; break;
        case TEXT: t->texts += v->text.n; break;
        case ARRAY: for (int64_t i = 0; i < v->count; i++) count_json(&v->items[i], t); break;
        case OBJECT: for (int64_t i = 0; i < v->field_count; i++) count_json(&v->fields[i].item, t); break;
    }
}

static Json number_of(int64_t n) { return (Json){.kind = NUMBER, .number = n}; }
static Json text_of(Str s) { return (Json){.kind = TEXT, .text = s}; }

static void fail(const char *what) { perror(what); exit(1); }

static void report_orders(Orders orders, const Ranked *ranked) {
    Arena a = {0};
    Json *zones = NULL, *parcels = NULL;
    int64_t zone_count = 0, zone_cap = 0, count = 0, cap = 0, cents = 0;
    for (int64_t i = 0; i < orders.n; i++) {
        const Ranked *r = &ranked[i];
        const Order *o = &orders.p[r->at];
        cents += r->cents;
        if (count < LISTED) {
            Field *f = arena(&a, 5 * sizeof(Field));
            f[0] = (Field){S("id"), number_of(o->id)};
            f[1] = (Field){S("customer"), text_of(o->customer)};
            f[2] = (Field){S("cents"), number_of(r->cents)};
            f[3] = (Field){S("heavy"), {.kind = FLAG, .on = o->grams > 20000}};
            f[4] = (Field){S("note"), text_of(o->note)};
            Json item = {.kind = OBJECT, .fields = f, .field_count = 5};
            PUSH(&a, parcels, count, cap, item);
        }
        if (i + 1 == orders.n || ranked[i + 1].zone != r->zone) {
            Field *f = arena(&a, 3 * sizeof(Field));
            f[0] = (Field){S("zone"), number_of(r->zone)};
            f[1] = (Field){S("cents"), number_of(cents)};
            f[2] = (Field){S("parcels"), {.kind = ARRAY, .items = parcels, .count = count}};
            Json item = {.kind = OBJECT, .fields = f, .field_count = 3};
            PUSH(&a, zones, zone_count, zone_cap, item);
            parcels = NULL;
            count = cap = cents = 0;
        }
    }
    Text out = {0};
    write_json(&(Json){.kind = ARRAY, .items = zones, .count = zone_count}, &out);
    FILE *f = fopen(REPORT, "wb");
    if (!f || fwrite(out.p, 1, out.n, f) != (size_t)out.n || fclose(f)) fail(REPORT);
    f = fopen(REPORT, "rb");
    if (!f || fseek(f, 0, SEEK_END)) fail(REPORT);
    int64_t n = ftell(f);
    rewind(f);
    char *text = need(malloc(n + 1));
    if (fread(text, 1, n, f) != (size_t)n || fclose(f) || remove(REPORT)) fail(REPORT);
    text[n] = 0;
    JsonReader r = {text, 0, n, &a};
    Json tree;
    if (!read_json(&r, &tree)) { fprintf(stderr, "not JSON at byte %ld\n", r.at); exit(1); }
    Totals t = {0};
    count_json(&tree, &t);
    printf("report %ld %ld %ld %ld %ld\n", n, t.values, t.numbers, t.texts, t.flags);
    free(out.p);
    free(text);
    arena_free(&a);
}

// ----------------------------------------------------------------

static void lap(const char *step) {
    static struct timespec last;
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    if (step) fprintf(stderr, "%s %ld\n", step, (now.tv_sec - last.tv_sec) * 1000000 + (now.tv_nsec - last.tv_nsec) / 1000);
    last = now;
}

int main(int argc, char **argv) {
    int64_t size = argc > 1 ? atoll(argv[1]) : 1000;
    lap(NULL);
    Text text = write_orders(size);
    printf("write %ld\n", text.n);
    lap("write");
    Orders orders = parse_orders(text, size);
    lap("parse");
    Accounts accounts = group_orders(orders);
    lap("group");
    int64_t *prices = price_orders(orders, accounts);
    lap("price");
    Ranked *ranked = sort_orders(orders, prices, accounts);
    lap("sort");
    index_orders(orders, size);
    lap("index");
    route_orders(orders, ranked);
    lap("route");
    track_orders(orders);
    lap("track");
    report_orders(orders, ranked);
    lap("report");
    free(ranked); free(prices); free(accounts.p); free(orders.p); free(text.p);
    return 0;
}
