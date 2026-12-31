// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in C# at its best: the same radix-2 passes, the factors of each pass side
// by side, so that four butterflies are done at a time.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

static class Program {
    const int Rounds = 5;

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void Butterflies(Span<double> re, Span<double> im, int half, double[] wr, double[] wi, double sign) {
        ref double ra = ref MemoryMarshal.GetReference(re), rb = ref Unsafe.Add(ref ra, half);
        ref double ia = ref MemoryMarshal.GetReference(im), ib = ref Unsafe.Add(ref ia, half);
        ref double cs = ref wr[half], ss = ref wi[half];
        nuint k = 0;
        for (; k + 4 <= (nuint)half; k += 4) {
            var c = Vector256.LoadUnsafe(ref cs, k);
            var s = Vector256.LoadUnsafe(ref ss, k) * sign;
            var r = Vector256.LoadUnsafe(ref rb, k);
            var i = Vector256.LoadUnsafe(ref ib, k);
            var tr = Vector256.FusedMultiplyAdd(r, c, -(i * s));
            var ti = Vector256.FusedMultiplyAdd(r, s, i * c);
            var pr = Vector256.LoadUnsafe(ref ra, k);
            var pi = Vector256.LoadUnsafe(ref ia, k);
            (pr - tr).StoreUnsafe(ref rb, k);
            (pi - ti).StoreUnsafe(ref ib, k);
            (pr + tr).StoreUnsafe(ref ra, k);
            (pi + ti).StoreUnsafe(ref ia, k);
        }
        for (int a = (int)k; a < half; a++) {
            int b = a + half;
            double c = wr[half + a], s = sign * wi[half + a];
            double tr = re[b] * c - im[b] * s;
            double ti = re[b] * s + im[b] * c;
            re[b] = re[a] - tr;
            im[b] = im[a] - ti;
            re[a] = re[a] + tr;
            im[a] = im[a] + ti;
        }
    }

    static void Fft(double[] re, double[] im, double[] wr, double[] wi, bool inverse) {
        int n = re.Length;
        int j = 0;
        for (int i = 1; i < n; i++) {
            int bit = n / 2;
            while ((j & bit) != 0) { j ^= bit; bit /= 2; }
            j |= bit;
            if (i < j) {
                (re[i], re[j]) = (re[j], re[i]);
                (im[i], im[j]) = (im[j], im[i]);
            }
        }
        double sign = inverse ? -1.0 : 1.0;
        for (int half = 1; half < n; half *= 2) {
            for (int start = 0; start < n; start += 2 * half) {
                Butterflies(re.AsSpan(start, 2 * half), im.AsSpan(start, 2 * half), half, wr, wi, sign);
            }
        }
    }

    // The factors of the pass over `half` places, at `half` and after it.
    static double[] Passes(double[] w, int n) {
        var result = new double[n];
        for (int half = n / 2; half >= 1; half /= 2) {
            for (int k = 0; k < half; k++) result[half + k] = w[k * (n / 2 / half)];
        }
        return result;
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1024;
        double[] re = new double[n], im = new double[n];
        long x = 1;
        for (int k = 0; k < n; k++) {
            x = x * 48271 % 2147483647;
            re[k] = (double)(x % 2001 - 1000) / 1000.0;
        }
        double c = -1.0, s = 0.0;
        for (int m = 2; m < n; m *= 2) {
            double half = Math.Sqrt((1.0 + c) / 2.0);
            s = m == 2 ? 1.0 : s / (2.0 * half);
            c = half;
        }
        double[] wr = new double[n / 2], wi = new double[n / 2];
        double r = 1.0, i = 0.0;
        for (int k = 0; k < n / 2; k++) {
            wr[k] = r;
            wi[k] = i;
            double next = r * c + i * s;
            i = i * c - r * s;
            r = next;
        }
        double[] pr = Passes(wr, n), pi = Passes(wi, n);
        double scale = 1.0 / n;
        for (int round = 0; round < Rounds; round++) {
            Fft(re, im, pr, pi, false);
            Fft(re, im, pr, pi, true);
            for (int k = 0; k < n; k++) { re[k] *= scale; im[k] *= scale; }
        }
        Fft(re, im, pr, pi, false);
        double energy = 0.0;
        for (int k = 0; k < n; k++) energy += re[k] * re[k] + im[k] * im[k];
        Console.WriteLine($"{energy:R} {re[1]:R} {im[1]:R}");
    }
}
