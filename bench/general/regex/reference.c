// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// regex in C, with the regular expressions of POSIX (<regex.h>, extended
// syntax): what the C library of the machine provides. REG_STARTEND, a
// BSD extension that glibc has too, searches from a place in the text
// without measuring the rest of it again for every match.

#include <regex.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char *text;
static long long len, cap;

static void put(const char *s) {
    long long n = strlen(s);
    if (len + n + 1 > cap) text = realloc(text, cap = (cap + n) * 2);
    memcpy(text + len, s, n);
    len += n;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    char piece[96];
    long long x = 1;
    cap = 64; text = malloc(cap);
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        long long k = x % 7;
        if (k == 0) snprintf(piece, sizeof piece, "user%lld@mail%lld.example.com ", x % 1000, x % 50);
        else if (k == 1) snprintf(piece, sizeof piece, "2026-12-%lld ", 10 + x % 20);
        else if (k == 2) snprintf(piece, sizeof piece, "call +33 6 %lld now ", 1000 + x % 9000);
        else snprintf(piece, sizeof piece, "lorem ipsum dolor %lld sit amet ", x % 100000);
        put(piece);
    }
    text[len] = 0;
    regex_t re;
    regmatch_t g[4];
    long long mails = 0, mail_bytes = 0, days = 0, words = 0, digits = 0;
    regcomp(&re, "[a-z0-9]+@[a-z0-9]+\\.[a-z.]+", REG_EXTENDED);
    for (long long at = 0; at <= len;) {
        g[0].rm_so = at; g[0].rm_eo = len;
        if (regexec(&re, text, 1, g, REG_STARTEND)) break;
        mails++; mail_bytes += g[0].rm_eo - g[0].rm_so;
        at = g[0].rm_eo;
    }
    regfree(&re);
    regcomp(&re, "([0-9]{4})-([0-9]{2})-([0-9]{2})", REG_EXTENDED);
    for (long long at = 0; at <= len;) {
        g[0].rm_so = at; g[0].rm_eo = len;
        if (regexec(&re, text, 4, g, REG_STARTEND)) break;
        days += (text[g[3].rm_so] - '0') * 10 + (text[g[3].rm_so + 1] - '0');
        at = g[0].rm_eo;
    }
    regfree(&re);
    regcomp(&re, "(lorem|dolor|amet) ([0-9]+)", REG_EXTENDED);
    for (long long at = 0; at <= len;) {
        g[0].rm_so = at; g[0].rm_eo = len;
        if (regexec(&re, text, 3, g, REG_STARTEND)) break;
        words++; digits += g[2].rm_eo - g[2].rm_so;
        at = g[0].rm_eo;
    }
    regfree(&re);
    printf("%lld %lld %lld %lld %lld %lld\n", len, mails, mail_bytes, days, words, digits);
    return 0;
}
