// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The little of C's library that AWS-LC calls, for WebAssembly: memory,
// the clock and random bytes are the runtime's (`../src/crypto.rs`).

#include <ctype.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

void *dovy_crypto_alloc(size_t n);
void *dovy_crypto_realloc(void *p, size_t n);
void dovy_crypto_free(void *p);
void dovy_crypto_random(void *to, size_t n);
long long dovy_crypto_wall(void);

int errno;

// A program for WebAssembly frees nothing of AWS-LC's as it ends.
__attribute__((weak)) int __cxa_atexit(void (*f)(void *), void *with, void *library) {
    return (void)f, (void)with, (void)library, 0;
}

void *malloc(size_t n) { return dovy_crypto_alloc(n ? n : 1); }

void *calloc(size_t n, size_t size) {
    size_t all;
    if (__builtin_mul_overflow(n, size, &all)) return NULL;
    void *p = malloc(all);
    if (p) memset(p, 0, all);
    return p;
}

void *realloc(void *p, size_t n) { return p ? dovy_crypto_realloc(p, n ? n : 1) : malloc(n); }

void free(void *p) {
    if (p) dovy_crypto_free(p);
}

int getentropy(void *to, size_t n) {
    dovy_crypto_random(to, n);
    return 0;
}

int clock_gettime(clockid_t clock, struct timespec *to) {
    (void)clock;
    long long now = dovy_crypto_wall();
    to->tv_sec = now / 1000000000;
    to->tv_nsec = (long)(now % 1000000000);
    return 0;
}

time_t time(time_t *to) {
    time_t now = dovy_crypto_wall() / 1000000000;
    if (to) *to = now;
    return now;
}

void *memchr(const void *s, int c, size_t n) {
    for (const unsigned char *p = s; n; p++, n--)
        if (*p == (unsigned char)c) return (void *)p;
    return NULL;
}

size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

char *strchr(const char *s, int c) {
    for (;; s++) {
        if (*s == (char)c) return (char *)s;
        if (!*s) return NULL;
    }
}

char *strpbrk(const char *s, const char *any) {
    for (; *s; s++)
        if (strchr(any, *s)) return (char *)s;
    return NULL;
}

int strncmp(const char *a, const char *b, size_t n) {
    for (; n; a++, b++, n--)
        if (*a != *b || !*a) return (unsigned char)*a - (unsigned char)*b;
    return 0;
}

int strcmp(const char *a, const char *b) { return strncmp(a, b, (size_t)-1); }

int strncasecmp(const char *a, const char *b, size_t n) {
    for (; n; a++, b++, n--) {
        int x = tolower((unsigned char)*a), y = tolower((unsigned char)*b);
        if (x != y || !x) return x - y;
    }
    return 0;
}

int strcasecmp(const char *a, const char *b) { return strncasecmp(a, b, (size_t)-1); }

void *bsearch(const void *key, const void *base, size_t n, size_t size, int (*compare)(const void *, const void *)) {
    const char *at = base;
    while (n) {
        const char *middle = at + n / 2 * size;
        int order = compare(key, middle);
        if (!order) return (void *)middle;
        if (order > 0) {
            at = middle + size;
            n--;
        }
        n /= 2;
    }
    return NULL;
}

// The lists sorted here have a few entries (the parts of a certificate).
void qsort(void *base, size_t n, size_t size, int (*compare)(const void *, const void *)) {
    char *all = base;
    for (size_t i = 1; i < n; i++)
        for (size_t j = i; j && compare(all + (j - 1) * size, all + j * size) > 0; j--)
            for (size_t k = 0; k < size; k++) {
                char swap = all[(j - 1) * size + k];
                all[(j - 1) * size + k] = all[j * size + k];
                all[j * size + k] = swap;
            }
}

unsigned long strtoul(const char *s, char **end, int base) {
    const char *start = s;
    while (isspace((unsigned char)*s)) s++;
    int minus = *s == '-';
    if (*s == '-' || *s == '+') s++;
    if ((base == 0 || base == 16) && s[0] == '0' && (s[1] | 32) == 'x' && isxdigit((unsigned char)s[2])) {
        s += 2;
        base = 16;
    }
    if (base == 0) base = *s == '0' ? 8 : 10;
    unsigned long out = 0;
    int any = 0, over = 0;
    for (;; s++, any = 1) {
        int c = tolower((unsigned char)*s);
        int digit = isdigit(c) ? c - '0' : islower(c) ? c - 'a' + 10 : 99;
        if (digit >= base) break;
        over |= __builtin_mul_overflow(out, (unsigned long)base, &out);
        over |= __builtin_add_overflow(out, (unsigned long)digit, &out);
    }
    if (end) *end = (char *)(any ? s : start);
    if (over) {
        errno = ERANGE;
        return (unsigned long)-1;
    }
    return minus ? 0 - out : out;
}

long strtol(const char *s, char **end, int base) {
    const char *at = s;
    while (isspace((unsigned char)*at)) at++;
    int minus = *at == '-';
    unsigned long out = strtoul(s, end, base);
    unsigned long size = minus ? 0 - out : out;
    unsigned long most = (unsigned long)__LONG_MAX__ + (unsigned long)minus;
    if (size > most || (errno == ERANGE && out == (unsigned long)-1)) {
        errno = ERANGE;
        return minus ? -__LONG_MAX__ - 1 : __LONG_MAX__;
    }
    return (long)out;
}

struct out {
    char *to;
    size_t size, n;
};

static void put(struct out *o, char c) {
    if (o->n + 1 < o->size) o->to[o->n] = c;
    o->n++;
}

// `%d %i %u %x %X %c %s %p %%` with `-`, `0`, a width, a precision and the
// lengths `hh h l ll z j t`: what AWS-LC writes.
int vsnprintf(char *to, size_t size, const char *format, va_list args) {
    struct out o = {to, size, 0};
    for (; *format; format++) {
        if (*format != '%') {
            put(&o, *format);
            continue;
        }
        int left = 0, zero = 0, width = 0, precision = -1, wide = 0;
        for (format++; *format == '-' || *format == '0'; format++) {
            if (*format == '-') left = 1;
            else zero = 1;
        }
        if (*format == '*') {
            width = va_arg(args, int);
            format++;
        }
        for (; isdigit((unsigned char)*format); format++) width = width * 10 + (*format - '0');
        if (*format == '.') {
            precision = 0;
            format++;
            if (*format == '*') {
                precision = va_arg(args, int);
                format++;
            }
            for (; isdigit((unsigned char)*format); format++) precision = precision * 10 + (*format - '0');
        }
        for (; strchr("hlzjt", *format) && *format; format++) {
            if (*format == 'j' || (*format == 'l' && format[1] == 'l')) wide = 1;
        }
        char digits[24];
        const char *text = digits;
        int n = 0;
        char sign = 0;
        switch (*format) {
        case 'c':
            digits[0] = (char)va_arg(args, int);
            n = 1;
            zero = 0;
            break;
        case 's':
            text = va_arg(args, const char *);
            if (!text) text = "(null)";
            while ((precision < 0 || n < precision) && text[n]) n++;
            zero = 0;
            break;
        case 'd':
        case 'i':
        case 'u':
        case 'x':
        case 'X':
        case 'p': {
            unsigned long long v;
            if (*format == 'd' || *format == 'i') {
                long long signed_ = wide ? va_arg(args, long long) : va_arg(args, int);
                if (signed_ < 0) sign = '-';
                v = signed_ < 0 ? 0 - (unsigned long long)signed_ : (unsigned long long)signed_;
            } else {
                v = wide ? va_arg(args, unsigned long long) : va_arg(args, unsigned);
            }
            unsigned base = *format == 'd' || *format == 'i' || *format == 'u' ? 10 : 16;
            const char *names = *format == 'X' ? "0123456789ABCDEF" : "0123456789abcdef";
            char *at = digits + sizeof digits;
            if (precision > 20) precision = 20;
            while (v || n < precision || (!n && precision < 0)) {
                *--at = names[v % base];
                v /= base;
                n++;
            }
            text = at;
            if (precision >= 0) zero = 0;
            break;
        }
        case '%':
            put(&o, '%');
            continue;
        default:
            // Not one that AWS-LC writes.
            __builtin_trap();
        }
        int pad = width - n - (sign != 0);
        if (!left && !zero)
            for (; pad > 0; pad--) put(&o, ' ');
        if (sign) put(&o, sign);
        if (!left)
            for (; pad > 0; pad--) put(&o, '0');
        for (int i = 0; i < n; i++) put(&o, text[i]);
        for (; pad > 0; pad--) put(&o, ' ');
    }
    if (size) to[o.n < size ? o.n : size - 1] = 0;
    return (int)o.n;
}

int snprintf(char *to, size_t size, const char *format, ...) {
    va_list args;
    va_start(args, format);
    int n = vsnprintf(to, size, format, args);
    va_end(args);
    return n;
}
