// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in Java at its best: the same steps in one loop over an array of
// long, without streams and boxed numbers.

class Main {
    static long pass(long[] xs, long round) {
        long r = 0;
        for (long x : xs) {
            long v = x * round + 1;
            if (v % 2 == 0) r = (r + v / 2) % 1000000007;
        }
        return r;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long x = 1;
        long[] xs = new long[size];
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            xs[i] = x % 100000;
        }
        long result = 0;
        for (long round = 1; round <= 10; round++) result = (result + pass(xs, round)) % 1000000007;
        System.out.println(result);
    }
}
