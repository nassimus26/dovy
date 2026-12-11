// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes in Java, summed in 32
// bits as main.dovy's lanes are.

public class Main {
    static long dot(byte[] a, byte[] b) {
        int sum = 0;
        for (int i = 0; i < a.length; i++) sum += a[i] * b[i];
        return sum;
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        byte[] a = new byte[n], b = new byte[n];
        for (int i = 0; i < n; i++) {
            a[i] = (byte) (i % 251 - 125);
            b[i] = (byte) (i % 241 - 120);
        }
        long total = 0;
        for (int k = 0; k < 1000; k++) total += dot(a, b);
        System.out.println(total);
    }
}
