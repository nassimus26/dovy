// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Java at its best: Java cannot hold objects inline in an array,
// so the shapes are three arrays, the kind and the two numbers, and a switch.

class Main {
    static final byte CIRCLE = 0, SQUARE = 1, RECT = 2;

    static double total(byte[] kinds, double[] as, double[] bs) {
        double sum = 0;
        for (int i = 0; i < kinds.length; i++) {
            double a = as[i];
            sum += switch (kinds[i]) {
                case CIRCLE -> 3.141592653589793 * a * a;
                case SQUARE -> a * a;
                default -> a * bs[i];
            };
        }
        return sum;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        byte[] kinds = new byte[size];
        double[] as = new double[size], bs = new double[size];
        long x = 1;
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            double d = (double) (x % 100) / 10.0;
            kinds[i] = (byte) (x % 3);
            as[i] = d;
            bs[i] = d / 2.0;
        }
        double sum = 0;
        for (int k = 0; k < 10; k++) sum += total(kinds, as, bs);
        System.out.println(sum);
    }
}
