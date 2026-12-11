// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Java, written as main.dovy is, with two arrays of rows.

public class Main {
    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 20;
        double[][] grid = new double[n][n], next = new double[n][n];
        for (int i = 0; i < n; i++) {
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
            double[][] t = grid;
            grid = next;
            next = t;
        }
        double sum = 0;
        for (double[] row : grid) {
            for (double v : row) {
                sum += v;
            }
        }
        System.out.println(sum);
        System.out.println(grid[n / 2][n / 2]);
    }
}
