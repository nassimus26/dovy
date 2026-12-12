// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in Java, the loop of main.dovy.

public class Main {
    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        long x = 1, inside = 0, under = 0;
        double distance = 0.0;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            double u = (double) x / 2147483647.0;
            x = x * 48271 % 2147483647;
            double v = (double) x / 2147483647.0;
            double d2 = u * u + v * v;
            if (d2 < 1.0) {
                inside++;
                distance += Math.sqrt(d2);
            }
            if (v < u * u) under++;
        }
        double pi = 4.0 * inside / size;
        System.out.println(inside + " " + pi + " " + distance + " " + under);
    }
}
