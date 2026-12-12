// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Java, written as main.dovy is, with HashMap.

import java.util.HashMap;

public class Main {
    static HashMap<Long, Long> count(long[] seq, int k) {
        HashMap<Long, Long> counts = new HashMap<>();
        long mask = (1L << (2 * k)) - 1, key = 0;
        for (int i = 0; i < seq.length; i++) {
            key = ((key << 2) | seq[i]) & mask;
            if (i >= k - 1) counts.merge(key, 1L, Long::sum);
        }
        return counts;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long[] seq = new long[size];
        long x = 1;
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            seq[i] = x / 8 % 4;
        }
        long[] target = {2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3};
        for (int k : new int[] {1, 2, 3, 4, 6, 12, 18}) {
            HashMap<Long, Long> counts = count(seq, k);
            long best = 0;
            for (long n : counts.values()) if (n > best) best = n;
            long key = 0;
            for (int j = 0; j < k; j++) key = (key << 2) | target[j];
            System.out.println(k + " " + counts.size() + " " + best + " " + counts.getOrDefault(key, 0L));
        }
    }
}
