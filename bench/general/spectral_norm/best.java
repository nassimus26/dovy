// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in Java at its best: the quotients of a row in one loop, which
// the JIT compiles to vectors, and their sum in another. This is ahead of
// `jdk.incubator.vector`, whose code takes longer to be compiled.

class Main {
    static double sum(double[] xs) {
        double s0 = 0, s1 = 0, s2 = 0, s3 = 0;
        int i = 0;
        for (; i + 4 <= xs.length; i += 4) {
            s0 += xs[i];
            s1 += xs[i + 1];
            s2 += xs[i + 2];
            s3 += xs[i + 3];
        }
        for (; i < xs.length; i++) s0 += xs[i];
        return s0 + s1 + s2 + s3;
    }

    static void times(double[] v, double[] out) {
        double[] parts = new double[v.length], columns = new double[v.length];
        for (int j = 0; j < columns.length; j++) columns[j] = j;
        for (int i = 0; i < v.length; i++) {
            timesRow(i, v, columns, parts);
            out[i] = sum(parts);
        }
    }

    static void timesRow(double row, double[] v, double[] columns, double[] parts) {
        for (int j = 0; j < parts.length; j++) {
            double d = row + columns[j];
            parts[j] = v[j] / (d * (d + 1.0) * 0.5 + row + 1.0);
        }
    }

    static void timesTransposed(double[] v, double[] out) {
        double[] parts = new double[v.length], columns = new double[v.length];
        for (int j = 0; j < columns.length; j++) columns[j] = j;
        for (int i = 0; i < v.length; i++) {
            timesTransposedRow(i, v, columns, parts);
            out[i] = sum(parts);
        }
    }

    static void timesTransposedRow(double row, double[] v, double[] columns, double[] parts) {
        for (int j = 0; j < parts.length; j++) {
            double d = row + columns[j];
            parts[j] = v[j] / (d * (d + 1.0) * 0.5 + columns[j] + 1.0);
        }
    }

    static void timesAtA(double[] v, double[] out, double[] tmp) {
        times(v, tmp);
        timesTransposed(tmp, out);
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 100;
        double[] u = new double[n], v = new double[n], tmp = new double[n];
        java.util.Arrays.fill(u, 1.0);
        for (int k = 0; k < 10; k++) {
            timesAtA(u, v, tmp);
            timesAtA(v, u, tmp);
        }
        double vbv = 0, vv = 0;
        for (int i = 0; i < n; i++) {
            vbv += u[i] * v[i];
            vv += v[i] * v[i];
        }
        System.out.println(Math.sqrt(vbv / vv));
    }
}
