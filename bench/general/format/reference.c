// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in C: the line written into a buffer with snprintf, its separator
// found with strchr, the field read with strtoll.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000, total = 0, bytes = 0;
    char line[64];
    for (long long i = 0; i < size; i++) {
        bytes += snprintf(line, sizeof line, "item-%lld:%lld", i, i * 7 % 1000);
        char *field = strchr(line, ':');
        total += strtoll(field + 1, NULL, 10);
    }
    printf("%lld %lld\n", total, bytes);
    return 0;
}
