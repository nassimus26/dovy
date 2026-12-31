// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Java at its best: the same radix-2 passes, the factors of each pass
// side by side, so that they are read in order. `jdk.incubator.vector` is no
// faster here: its code takes longer to be compiled than it saves.

class Main {
    static final int ROUNDS = 5;

    static void butterflies(double[] re, double[] im, int start, int half, double[] wr, double[] wi, double sign) {
        for (int k = 0; k < half; k++) {
            int a = start + k, b = a + half;
            double c = wr[half + k], s = sign * wi[half + k];
            double tr = re[b] * c - im[b] * s;
            double ti = re[b] * s + im[b] * c;
            re[b] = re[a] - tr;
            im[b] = im[a] - ti;
            re[a] = re[a] + tr;
            im[a] = im[a] + ti;
        }
    }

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
        for (int half = 1; half < n; half *= 2) {
            for (int start = 0; start < n; start += 2 * half) butterflies(re, im, start, half, wr, wi, sign);
        }
    }

    // The factors of the pass over `half` places, at `half` and after it.
    static double[] passes(double[] w, int n) {
        double[] out = new double[n];
        for (int half = n / 2; half >= 1; half /= 2) {
            for (int k = 0; k < half; k++) out[half + k] = w[k * (n / 2 / half)];
        }
        return out;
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
        double[] pr = passes(wr, n), pi = passes(wi, n);
        double scale = 1.0 / n;
        for (int round = 0; round < ROUNDS; round++) {
            fft(re, im, pr, pi, false);
            fft(re, im, pr, pi, true);
            for (int k = 0; k < n; k++) { re[k] *= scale; im[k] *= scale; }
        }
        fft(re, im, pr, pi, false);
        double energy = 0.0;
        for (int k = 0; k < n; k++) energy += re[k] * re[k] + im[k] * im[k];
        System.out.println(energy + " " + re[1] + " " + im[1]);
    }
}
