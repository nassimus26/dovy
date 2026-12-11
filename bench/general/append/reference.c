// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in C, written as main.dovy is: a buffer that doubles when it is
// full, each piece written at its end.

#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long size = argc > 1 ? atol(argv[1]) : 1000;
    size_t room = 32, len = 0;
    char *text = malloc(room);
    for (long i = 0; i < size; i++) {
        if (room - len < 32) {
            room *= 2;
            text = realloc(text, room);
        }
        len += (size_t)sprintf(text + len, "x%ld,", i);
    }
    long sevens = 0;
    for (size_t i = 0; i < len; i++) {
        if (text[i] == '7') sevens++;
    }
    printf("%zu %ld\n", len, sevens);
    return 0;
}
