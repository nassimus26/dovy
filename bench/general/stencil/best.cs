// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in C# at its best: four inner cells of a row at a time.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

static class Program {
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void Inner(double[] result, double[] up, double[] mid, double[] down) {
        ref double o = ref MemoryMarshal.GetArrayDataReference(result);
        ref double u = ref MemoryMarshal.GetArrayDataReference(up);
        ref double m = ref MemoryMarshal.GetArrayDataReference(mid);
        ref double d = ref MemoryMarshal.GetArrayDataReference(down);
        nuint n = (nuint)result.Length, j = 1;
        for (; j + 4 <= n - 1; j += 4) {
            var sides = Vector256.LoadUnsafe(ref m, j - 1) + Vector256.LoadUnsafe(ref m, j + 1);
            var cells = Vector256.LoadUnsafe(ref u, j) + Vector256.LoadUnsafe(ref d, j) + sides + Vector256.LoadUnsafe(ref m, j);
            (cells * 0.2).StoreUnsafe(ref o, j);
        }
        for (; j < n - 1; j++) result[j] = (up[j] + down[j] + mid[j - 1] + mid[j + 1] + mid[j]) * 0.2;
    }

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
                Inner(next[i], grid[i - 1], grid[i], grid[i + 1]);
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
