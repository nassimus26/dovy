// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in C at its best: a key lies beside its value, numbers are written by
// hand, and a string without escapes is a view of the text it was read from.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { NUL, BOOL, INT, STR, ARR, OBJ };

typedef struct { const char *p; long long len; } Text;
typedef struct Value Value;
typedef struct Field Field;
struct Value {
    int tag;
    union {
        long long n;  // the bool or the integer
        Text s;       // the string
        struct {
            // The array's values or the object's fields; there is room for
            // the next power of two of `len`, and at least 4.
            union { Value *items; Field *fields; };
            long long len;
        };
    };
};
struct Field {
    Text key;
    Value value;
};

// The new last place of a list of `len` elements of `size` bytes.
static void *grown(void *list, long long len, size_t size) {
    return len == 0 ? malloc(4 * size) : len >= 4 && (len & (len - 1)) == 0 ? realloc(list, 2 * len * size) : list;
}

static void add(Value *v, Value item) {
    v->items = grown(v->items, v->len, sizeof(Value));
    v->items[v->len++] = item;
}

static void set(Value *v, Text key, Value item) {
    v->fields = grown(v->fields, v->len, sizeof(Field));
    v->fields[v->len++] = (Field){key, item};
}

#define TEXT(s) ((Text){s, sizeof(s) - 1})

static char *digits(char *p, long long v) {
    char buf[20];
    int n = 0;
    unsigned long long u = v;
    if (v < 0) *p++ = '-', u = -u;
    do buf[n++] = '0' + u % 10;
    while (u /= 10);
    while (n > 0) *p++ = buf[--n];
    return p;
}

// The start and a number, as a string of its own.
static Value name_of(Text start, long long n) {
    char *p = malloc(start.len + 20);
    memcpy(p, start.p, start.len);
    char *end = digits(p + start.len, n);
    return (Value){.tag = STR, .s = {p, end - p}};
}

static Value int_of(long long n) { return (Value){.tag = INT, .n = n}; }
static Value tagged(int tag) { return (Value){.tag = tag}; }

static Value record(long long i, long long x) {
    Value tags = tagged(ARR);
    add(&tags, name_of(TEXT("t"), x % 7));
    add(&tags, name_of(TEXT("t"), x / 7 % 11));
    if (x % 3 == 0) add(&tags, name_of(TEXT("t"), x / 77 % 13));
    Value pos = tagged(OBJ);
    set(&pos, TEXT("x"), int_of(x % 640));
    set(&pos, TEXT("y"), int_of(x / 640 % 480));
    Value r = tagged(OBJ);
    set(&r, TEXT("id"), int_of(i));
    set(&r, TEXT("name"), name_of(TEXT("user-"), x % 10000));
    set(&r, TEXT("active"), (Value){.tag = BOOL, .n = x % 2 == 0});
    set(&r, TEXT("score"), int_of(x % 1000 - 500));
    set(&r, TEXT("tags"), tags);
    set(&r, TEXT("pos"), pos);
    if (x % 5 == 0) set(&r, TEXT("note"), (Value){.tag = STR, .s = TEXT("said \"hi\"\\\n\tbye")});
    if (x % 11 == 0) set(&r, TEXT("parent"), tagged(NUL));
    return r;
}

typedef struct { char *p; long long len, room; } Buf;

static inline void put(Buf *b, const char *s, long long n) {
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
    case INT: put(b, buf, digits(buf, v->n) - buf); break;
    case STR: write_str(b, v->s.p, v->s.len); break;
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
            write_str(b, v->fields[i].key.p, v->fields[i].key.len);
            put(b, ":", 1);
            write(b, &v->fields[i].value);
        }
        put(b, "}", 1);
    }
}

static const char *s;
static long long at;

static void skip(void) {
    while (s[at] == ' ' || s[at] == '\n' || s[at] == '\t' || s[at] == '\r') at++;
}

static Text string(void) {
    long long start = ++at;  // after the opening quote
    while (s[at] != '"' && s[at] != '\\') at++;
    if (s[at] == '"') return (Text){s + start, at++ - start};
    Buf out = {0};
    for (;;) {
        put(&out, s + start, at - start);
        if (s[at] == '"') {
            at++;
            return (Text){out.p, out.len};
        }
        char e = s[at + 1];
        e = e == 'n' ? '\n' : e == 't' ? '\t' : e;
        put(&out, &e, 1);
        start = at += 2;
        while (s[at] != '"' && s[at] != '\\') at++;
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
            Text key = string();
            skip();
            at++;  // the colon
            Value item = value();
            set(&v, key, item);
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
            add(&v, item);
            skip();
            if (s[at++] == ']') return v;
        }
    }
    if (c == '"') {
        Value v = tagged(STR);
        v.s = string();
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

static const Value *field(const Value *obj, Text key) {
    for (long long i = 0; i < obj->len; i++) {
        const Field *f = &obj->fields[i];
        if (f->key.len == key.len && memcmp(f->key.p, key.p, key.len) == 0) return &f->value;
    }
    return NULL;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    Value records = tagged(ARR);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        add(&records, record(i, x));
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
        if (field(r, TEXT("active"))->n) {
            active++;
            score += field(r, TEXT("score"))->n;
        }
        tags += field(r, TEXT("tags"))->len;
        names += field(r, TEXT("name"))->s.len;
        const Value *pos = field(r, TEXT("pos"));
        score += field(pos, TEXT("x"))->n * field(pos, TEXT("y"))->n % 7;
        const Value *note = field(r, TEXT("note"));
        if (note) notes += note->s.len;
    }
    Buf again = {0};
    write(&again, &doc);
    printf("%lld %lld %lld %lld %lld %lld %lld %lld\n", text.len, again.len, doc.len, active, score, tags, names, notes);
    return 0;
}
