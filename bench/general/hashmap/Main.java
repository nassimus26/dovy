// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Java, written as main.dovy is, with HashMap.

import java.util.HashMap;

public class Main {
    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000, range = size / 2 + 1;
        HashMap<Long, Long> counts = new HashMap<>();
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            counts.merge(x % range, 1L, Long::sum);
        }
        long hits = 0, total = 0;
        for (long k = 0; k < range; k++) {
            Long c = counts.get(k);
            if (c != null) {
                hits++;
                total += c * k % 1000;
            }
        }
        System.out.println(counts.size() + " " + hits + " " + total);
    }
}
