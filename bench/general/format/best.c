// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in C at its best: numbers written and read by small functions of
// the program, since printf reads its format again for every line.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// The decimal digits of `v`, which is not negative, written at `p`; the
// place after them. Two digits a step, as every fast formatter does.
static const char PAIRS[] =
    "0001020304050607080910111213141516171819202122232425262728293031323334353637383940414243444546474849"
    "5051525354555657585960616263646566676869707172737475767778798081828384858687888990919293949596979899";

static char *put_int(char *p, unsigned long long v) {
    char digits[20];
    int at = 20;
    while (v >= 100) at -= 2, memcpy(digits + at, PAIRS + v % 100 * 2, 2), v /= 100;
    if (v >= 10) at -= 2, memcpy(digits + at, PAIRS + v * 2, 2);
    else digits[--at] = (char)('0' + v);
    memcpy(p, digits + at, 20 - at);
    return p + (20 - at);
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000, total = 0, bytes = 0;
    char line[64];
    for (long long i = 0; i < size; i++) {
        char *p = line;
        memcpy(p, "item-", 5);
        p = put_int(p + 5, (unsigned long long)i);
        *p++ = ':';
        p = put_int(p, (unsigned long long)(i * 7 % 1000));
        bytes += p - line;
        const char *field = memchr(line, ':', (size_t)(p - line));
        long long value = 0;
        for (const char *q = field + 1; q < p; q++) value = value * 10 + (*q - '0');
        total += value;
    }
    printf("%lld %lld\n", total, bytes);
    return 0;
}
