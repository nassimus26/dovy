// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Java at its best: a base in a byte, HashMap made large enough
// from the start (there are no more k-mers than places in the sequence, nor
// than 4^k), and each count in an object of its own.

import java.util.HashMap;

class Main {
    static final class Count { long n; }

    static HashMap<Long, Count> count(byte[] seq, int k) {
        HashMap<Long, Count> counts = HashMap.newHashMap((int) Math.min(seq.length, 1L << (2 * k)));
        long mask = (1L << (2 * k)) - 1, key = 0;
        for (int i = 0; i < seq.length; i++) {
            key = ((key << 2) | seq[i]) & mask;
            if (i >= k - 1) counts.computeIfAbsent(key, at -> new Count()).n++;
        }
        return counts;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        byte[] seq = new byte[size];
        long x = 1;
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            seq[i] = (byte) (x / 8 % 4);
        }
        long[] target = {2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3};
        for (int k : new int[] {1, 2, 3, 4, 6, 12, 18}) {
            HashMap<Long, Count> counts = count(seq, k);
            long best = 0;
            for (Count c : counts.values()) if (c.n > best) best = c.n;
            long key = 0;
            for (int j = 0; j < k; j++) key = (key << 2) | target[j];
            Count found = counts.get(key);
            System.out.println(k + " " + counts.size() + " " + best + " " + (found == null ? 0 : found.n));
        }
    }
}
