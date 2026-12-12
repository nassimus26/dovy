// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Java, written as main.dovy is, over two double arrays.

public class Main {
    static final int ROUNDS = 5;

    static void fft(double[] re, double[] im, double[] wr, double[] wi, boolean inverse) {
        int n = re.length;
        int j = 0;
        for (int i = 1; i < n; i++) {
            int bit = n / 2;
            while ((j & bit) != 0) { j ^= bit; bit /= 2; }
            j |= bit;
            if (i < j) {
                double tr = re[i]; re[i] = re[j]; re[j] = tr;
                double ti = im[i]; im[i] = im[j]; im[j] = ti;
            }
        }
        double sign = inverse ? -1.0 : 1.0;
        for (int size = 2; size <= n; size *= 2) {
            int half = size / 2, step = n / size;
            for (int start = 0; start < n; start += size) {
                for (int k = 0; k < half; k++) {
                    int a = start + k, b = a + half;
                    double c = wr[k * step], s = sign * wi[k * step];
                    double tr = re[b] * c - im[b] * s;
                    double ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] = re[a] + tr;
                    im[a] = im[a] + ti;
                }
            }
        }
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1024;
        double[] re = new double[n], im = new double[n];
        long x = 1;
        for (int k = 0; k < n; k++) {
            x = x * 48271 % 2147483647;
            re[k] = (double) (x % 2001 - 1000) / 1000.0;
        }
        double c = -1.0, s = 0.0;
        for (int m = 2; m < n; m *= 2) {
            double half = Math.sqrt((1.0 + c) / 2.0);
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
        double scale = 1.0 / n;
        for (int round = 0; round < ROUNDS; round++) {
            fft(re, im, wr, wi, false);
            fft(re, im, wr, wi, true);
            for (int k = 0; k < n; k++) { re[k] *= scale; im[k] *= scale; }
        }
        fft(re, im, wr, wi, false);
        double energy = 0.0;
        for (int k = 0; k < n; k++) energy += re[k] * re[k] + im[k] * im[k];
        System.out.println(energy + " " + re[1] + " " + im[1]);
    }
}
