// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in C#, written as main.dovy is, with three double arrays.

using System;

static class Program {
    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 20;
        double[] a = new double[n * n], b = new double[n * n], c = new double[n * n];
        for (int i = 0; i < n * n; i++) {
            a[i] = i % 7 + 1;
            b[i] = i % 5 - 1;
        }
        for (int i = 0; i < n; i++) {
            for (int k = 0; k < n; k++) {
                double x = a[i * n + k];
                for (int j = 0; j < n; j++) {
                    c[i * n + j] = c[i * n + j] + x * b[k * n + j];
                }
            }
        }
        double sum = 0, trace = 0;
        foreach (double v in c) {
            sum += v;
        }
        for (int i = 0; i < n; i++) {
            trace += c[i * n + i];
        }
        Console.WriteLine($"{(long)sum} {(long)trace}");
    }
}
