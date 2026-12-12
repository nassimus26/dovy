# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# fft in Python, written as main.dovy is, over two lists of floats.

import math
import sys

ROUNDS = 5


def fft(re, im, wr, wi, inverse):
    n = len(re)
    j = 0
    for i in range(1, n):
        bit = n >> 1
        while j & bit:
            j ^= bit
            bit >>= 1
        j |= bit
        if i < j:
            re[i], re[j] = re[j], re[i]
            im[i], im[j] = im[j], im[i]
    sign = -1.0 if inverse else 1.0
    size = 2
    while size <= n:
        half, step = size // 2, n // size
        for start in range(0, n, size):
            for k in range(half):
                a = start + k
                b = a + half
                c = wr[k * step]
                s = sign * wi[k * step]
                tr = re[b] * c - im[b] * s
                ti = re[b] * s + im[b] * c
                re[b] = re[a] - tr
                im[b] = im[a] - ti
                re[a] = re[a] + tr
                im[a] = im[a] + ti
        size *= 2


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1024
    re, im = [], []
    x = 1
    for _ in range(n):
        x = x * 48271 % 2147483647
        re.append((x % 2001 - 1000) / 1000.0)
        im.append(0.0)
    c, s = -1.0, 0.0
    m = 2
    while m < n:
        half = math.sqrt((1.0 + c) / 2.0)
        s = 1.0 if m == 2 else s / (2.0 * half)
        c = half
        m *= 2
    wr, wi = [], []
    r, i = 1.0, 0.0
    for _ in range(n // 2):
        wr.append(r)
        wi.append(i)
        r, i = r * c + i * s, i * c - r * s
    scale = 1.0 / n
    for _ in range(ROUNDS):
        fft(re, im, wr, wi, False)
        fft(re, im, wr, wi, True)
        for k in range(n):
            re[k] *= scale
            im[k] *= scale
    fft(re, im, wr, wi, False)
    energy = 0.0
    for k in range(n):
        energy += re[k] * re[k] + im[k] * im[k]
    print(repr(energy), repr(re[1]), repr(im[1]))


main()
