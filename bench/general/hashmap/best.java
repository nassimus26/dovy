// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Java at its best: HashMap, made large enough for every key of the
// range, which is known, and each count in an object of its own, so that a
// key is looked for once.

import java.util.HashMap;

class Main {
    static final class Count { long n; }

    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000, range = size / 2 + 1;
        HashMap<Long, Count> counts = HashMap.newHashMap((int) range);
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            counts.computeIfAbsent(x % range, k -> new Count()).n++;
        }
        long hits = 0, total = 0;
        for (long k = 0; k < range; k++) {
            Count c = counts.get(k);
            if (c != null) {
                hits++;
                total += c.n * k % 1000;
            }
        }
        System.out.println(counts.size() + " " + hits + " " + total);
    }
}
