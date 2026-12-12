// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in C#, written as main.dovy is, with two arrays of rows.

using System;

static class Program {
    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 20;
        double[][] grid = new double[n][], next = new double[n][];
        for (int i = 0; i < n; i++) {
            grid[i] = new double[n];
            next[i] = new double[n];
            for (int j = 0; j < n; j++) {
                grid[i][j] = (i * 31 + j * 17) % 10;
            }
        }
        for (int step = 0; step < 20; step++) {
            for (int i = 1; i < n - 1; i++) {
                for (int j = 1; j < n - 1; j++) {
                    next[i][j] =
                        (grid[i - 1][j] + grid[i + 1][j] + grid[i][j - 1] + grid[i][j + 1] + grid[i][j]) * 0.2;
                }
            }
            (grid, next) = (next, grid);
        }
        double sum = 0;
        foreach (double[] row in grid) {
            foreach (double v in row) {
                sum += v;
            }
        }
        Console.WriteLine(sum);
        Console.WriteLine(grid[n / 2][n / 2]);
    }
}
