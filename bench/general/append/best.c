// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in C at its best: a buffer that doubles when it is full, the digits
// written by a function of the program, since sprintf reads its format again
// for every piece.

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
    long size = argc > 1 ? atol(argv[1]) : 1000;
    size_t room = 32, len = 0;
    char *text = malloc(room);
    for (long i = 0; i < size; i++) {
        if (room - len < 32) text = realloc(text, room *= 2);
        char *p = text + len;
        *p++ = 'x';
        p = put_int(p, (unsigned long long)i);
        *p++ = ',';
        len = (size_t)(p - text);
    }
    long sevens = 0;
    for (size_t i = 0; i < len; i++) sevens += text[i] == '7';
    printf("%zu %ld\n", len, sevens);
    return 0;
}
