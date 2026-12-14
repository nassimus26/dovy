// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in plain C, the reference for main.dovy: a document of SIZE
// records built as a tree of values, written out as JSON text, parsed
// back into a tree by a recursive-descent parser, summed, and written
// again. Each string and each array is an allocation of its own.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { NUL, BOOL, INT, STR, ARR, OBJ };

typedef struct Value Value;
struct Value {
    int tag;
    long long n;     // the bool or the integer
    char *s;         // the string
    long long len;   // its length, or the number of items
    Value *items;    // the array's items or the object's values
    char **keys;     // the object's keys
    long long room;
};

static void push(Value *v, const char *key, Value item) {
    if (v->len == v->room) {
        v->room = v->room ? v->room * 2 : 4;
        v->items = realloc(v->items, v->room * sizeof(Value));
        if (v->tag == OBJ) v->keys = realloc(v->keys, v->room * sizeof(char *));
    }
    if (v->tag == OBJ) v->keys[v->len] = strdup(key);
    v->items[v->len++] = item;
}

static Value str_of(const char *s) { return (Value){STR, 0, strdup(s), (long long)strlen(s), 0, 0, 0}; }
static Value int_of(long long n) { return (Value){INT, n, 0, 0, 0, 0, 0}; }
static Value tagged(int tag) { return (Value){tag, 0, 0, 0, 0, 0, 0}; }

static Value record(long long i, long long x) {
    char buf[32];
    Value tags = tagged(ARR);
    snprintf(buf, sizeof buf, "t%lld", x % 7), push(&tags, 0, str_of(buf));
    snprintf(buf, sizeof buf, "t%lld", x / 7 % 11), push(&tags, 0, str_of(buf));
    if (x % 3 == 0) snprintf(buf, sizeof buf, "t%lld", x / 77 % 13), push(&tags, 0, str_of(buf));
    Value pos = tagged(OBJ);
    push(&pos, "x", int_of(x % 640));
    push(&pos, "y", int_of(x / 640 % 480));
    Value r = tagged(OBJ);
    push(&r, "id", int_of(i));
    snprintf(buf, sizeof buf, "user-%lld", x % 10000), push(&r, "name", str_of(buf));
    Value active = tagged(BOOL);
    active.n = x % 2 == 0;
    push(&r, "active", active);
    push(&r, "score", int_of(x % 1000 - 500));
    push(&r, "tags", tags);
    push(&r, "pos", pos);
    if (x % 5 == 0) push(&r, "note", str_of("said \"hi\"\\\n\tbye"));
    if (x % 11 == 0) push(&r, "parent", tagged(NUL));
    return r;
}

typedef struct { char *p; long long len, room; } Buf;

static void put(Buf *b, const char *s, long long n) {
    if (b->len + n > b->room) {
        while (b->len + n > b->room) b->room = b->room ? b->room * 2 : 1024;
        b->p = realloc(b->p, b->room);
    }
    memcpy(b->p + b->len, s, n);
    b->len += n;
}

static void write_str(Buf *b, const char *s, long long n) {
    put(b, "\"", 1);
    long long start = 0;
    for (long long i = 0; i < n; i++) {
        const char *esc = s[i] == '"' ? "\\\"" : s[i] == '\\' ? "\\\\" : s[i] == '\n' ? "\\n" : s[i] == '\t' ? "\\t" : NULL;
        if (esc) {
            put(b, s + start, i - start);
            put(b, esc, 2);
            start = i + 1;
        }
    }
    put(b, s + start, n - start);
    put(b, "\"", 1);
}

static void write(Buf *b, const Value *v) {
    char buf[32];
    switch (v->tag) {
    case NUL: put(b, "null", 4); break;
    case BOOL: v->n ? put(b, "true", 4) : put(b, "false", 5); break;
    case INT: put(b, buf, snprintf(buf, sizeof buf, "%lld", v->n)); break;
    case STR: write_str(b, v->s, v->len); break;
    case ARR:
        put(b, "[", 1);
        for (long long i = 0; i < v->len; i++) {
            if (i > 0) put(b, ",", 1);
            write(b, &v->items[i]);
        }
        put(b, "]", 1);
        break;
    default:
        put(b, "{", 1);
        for (long long i = 0; i < v->len; i++) {
            if (i > 0) put(b, ",", 1);
            write_str(b, v->keys[i], (long long)strlen(v->keys[i]));
            put(b, ":", 1);
            write(b, &v->items[i]);
        }
        put(b, "}", 1);
    }
}

static const char *s;
static long long at;

static void skip(void) {
    while (s[at] == ' ' || s[at] == '\n' || s[at] == '\t' || s[at] == '\r') at++;
}

static char *string(long long *len) {
    at++;  // the opening quote
    long long room = 16, n = 0;
    char *out = malloc(room);
    for (;;) {
        char c = s[at];
        if (c == '"') {
            at++;
            out[n] = 0;
            *len = n;
            return out;
        }
        if (c == '\\') {
            char e = s[at + 1];
            c = e == 'n' ? '\n' : e == 't' ? '\t' : e;
            at += 2;
        } else {
            at++;
        }
        if (n + 1 >= room) out = realloc(out, room *= 2);
        out[n++] = c;
    }
}

static Value value(void) {
    skip();
    char c = s[at];
    if (c == '{') {
        at++;
        Value v = tagged(OBJ);
        skip();
        if (s[at] == '}') {
            at++;
            return v;
        }
        for (;;) {
            skip();
            long long len;
            char *key = string(&len);
            skip();
            at++;  // the colon
            Value item = value();
            push(&v, key, item);
            free(key);
            skip();
            if (s[at++] == '}') return v;
        }
    }
    if (c == '[') {
        at++;
        Value v = tagged(ARR);
        skip();
        if (s[at] == ']') {
            at++;
            return v;
        }
        for (;;) {
            Value item = value();
            push(&v, 0, item);
            skip();
            if (s[at++] == ']') return v;
        }
    }
    if (c == '"') {
        Value v = tagged(STR);
        v.s = string(&v.len);
        return v;
    }
    if (c == 't') {
        at += 4;
        Value v = tagged(BOOL);
        v.n = 1;
        return v;
    }
    if (c == 'f') {
        at += 5;
        return tagged(BOOL);
    }
    if (c == 'n') {
        at += 4;
        return tagged(NUL);
    }
    int negative = c == '-';
    if (negative) at++;
    long long n = 0;
    while (s[at] >= '0' && s[at] <= '9') n = n * 10 + (s[at++] - '0');
    return int_of(negative ? -n : n);
}

static const Value *field(const Value *obj, const char *key) {
    for (long long i = 0; i < obj->len; i++) {
        if (strcmp(obj->keys[i], key) == 0) return &obj->items[i];
    }
    return NULL;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    Value records = tagged(ARR);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        push(&records, 0, record(i, x));
    }
    Buf text = {0};
    write(&text, &records);
    put(&text, "", 1);
    text.len--;
    s = text.p;
    at = 0;
    Value doc = value();
    long long active = 0, score = 0, tags = 0, names = 0, notes = 0;
    for (long long i = 0; i < doc.len; i++) {
        const Value *r = &doc.items[i];
        if (field(r, "active")->n) {
            active++;
            score += field(r, "score")->n;
        }
        tags += field(r, "tags")->len;
        names += field(r, "name")->len;
        const Value *pos = field(r, "pos");
        score += field(pos, "x")->n * field(pos, "y")->n % 7;
        const Value *note = field(r, "note");
        if (note) notes += note->len;
    }
    Buf again = {0};
    write(&again, &doc);
    printf("%lld %lld %lld %lld %lld %lld %lld %lld\n", text.len, again.len, doc.len, active, score, tags, names, notes);
    return 0;
}
