// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// y = a * x + y over float, 200 times over, in Java: a plain loop, which the
// JIT compiles to vectors.

public class Main {
    static void saxpy(float a, float[] x, float[] y) {
        for (int i = 0; i < y.length; i++) y[i] = a * x[i] + y[i];
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        float[] x = new float[n], y = new float[n];
        for (int i = 0; i < n; i++) {
            x[i] = (float) (i % 13) * 0.25f;
            y[i] = (float) (i % 7);
        }
        for (int k = 0; k < 200; k++) saxpy(k % 2 == 0 ? 0.5f : -0.5f, x, y);
        double sum = 0;
        for (float v : y) sum += v;
        System.out.println(sum);
    }
}
