// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping an array of float between two bounds, 200 times over, in Java: a
// plain loop with Math.min and Math.max, which the JIT compiles to vectors.

public class Main {
    static void clampAll(float[] xs, float lo, float hi) {
        for (int i = 0; i < xs.length; i++) xs[i] = Math.min(Math.max(xs[i], lo), hi);
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        float[] xs = new float[n];
        for (int i = 0; i < n; i++) xs[i] = (float) (i % 23) - 11.0f;
        double total = 0;
        for (int k = 0; k < 200; k++) {
            float bound = (float) (10 - k % 10);
            clampAll(xs, -bound, bound);
            total += xs[k % n];
        }
        double sum = 0;
        for (float x : xs) sum += x;
        System.out.println(total);
        System.out.println(sum);
    }
}
