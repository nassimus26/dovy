// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The f32 dot product in Java, written as main.dovy is.

public class Main {
    static float dot(float[] a, float[] b) {
        float sum = 0;
        for (int i = 0; i < a.length; i++) sum += a[i] * b[i];
        return sum;
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        float[] a = new float[n], b = new float[n];
        for (int i = 0; i < n; i++) {
            a[i] = (float) (i % 7) * 0.5f;
            b[i] = (float) (i % 5) * 0.25f;
        }
        double total = 0;
        for (int k = 0; k < 200; k++) total += dot(a, b);
        System.out.println(total);
    }
}
