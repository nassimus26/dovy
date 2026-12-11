// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in C#, written as main.dovy is.

using System;

static class Program {
    static double A(long i, long j) => 1.0 / ((i + j) * (i + j + 1) / 2 + i + 1);

    static void Times(double[] v, double[] result) {
        for (int i = 0; i < v.Length; i++) {
            double sum = 0;
            for (int j = 0; j < v.Length; j++) sum += A(i, j) * v[j];
            result[i] = sum;
        }
    }

    static void TimesTransposed(double[] v, double[] result) {
        for (int i = 0; i < v.Length; i++) {
            double sum = 0;
            for (int j = 0; j < v.Length; j++) sum += A(j, i) * v[j];
            result[i] = sum;
        }
    }

    static void TimesAtA(double[] v, double[] result, double[] tmp) {
        Times(v, tmp);
        TimesTransposed(tmp, result);
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 100;
        double[] u = new double[n], v = new double[n], tmp = new double[n];
        Array.Fill(u, 1.0);
        for (int k = 0; k < 10; k++) {
            TimesAtA(u, v, tmp);
            TimesAtA(v, u, tmp);
        }
        double vbv = 0, vv = 0;
        for (int i = 0; i < n; i++) {
            vbv += u[i] * v[i];
            vv += v[i] * v[i];
        }
        Console.WriteLine(Math.Sqrt(vbv / vv));
    }
}
