// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Java, written as main.dovy is, with StringBuilder and a HashMap.

import java.util.HashMap;
import java.util.Map;

public class Main {
    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        String[] syllables = {"ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"};
        StringBuilder text = new StringBuilder();
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            long parts = 1 + x % 3, y = x;
            for (long k = 0; k < parts; k++) {
                text.append(syllables[(int) (y % 12)]);
                y /= 12;
            }
            text.append(" ");
        }
        String[] words = text.toString().trim().split(" ");
        HashMap<String, Long> counts = new HashMap<>();
        for (String w : words) {
            counts.merge(w, 1L, Long::sum);
        }
        long best = 0, once = 0;
        for (Map.Entry<String, Long> e : counts.entrySet()) {
            if (e.getValue() > best) {
                best = e.getValue();
            }
            if (e.getValue() == 1) {
                once += e.getKey().length();
            }
        }
        long upper = 0;
        for (String w : words) {
            if (w.toUpperCase().startsWith("KA")) {
                upper++;
            }
        }
        System.out.println(words.length + " " + counts.size() + " " + best + " " + once + " " + upper);
    }
}
