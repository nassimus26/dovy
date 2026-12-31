// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Java at its best: every word cut out by position, counted behind an
// object so that it is looked for once, and upper-cased letter by letter over
// one buffer, since all of it is ASCII. A Java String cannot share a text.

import java.util.ArrayList;
import java.util.HashMap;
import java.util.Map;

class Main {
    static final class Count { long n; }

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
        String all = text.toString().trim();
        ArrayList<String> words = new ArrayList<>();
        for (int from = 0; from <= all.length();) {
            int to = all.indexOf(' ', from);
            if (to < 0) to = all.length();
            words.add(all.substring(from, to));
            from = to + 1;
        }
        HashMap<String, Count> counts = new HashMap<>();
        for (String w : words) counts.computeIfAbsent(w, k -> new Count()).n++;
        long best = 0, once = 0;
        for (Map.Entry<String, Count> e : counts.entrySet()) {
            if (e.getValue().n > best) {
                best = e.getValue().n;
            }
            if (e.getValue().n == 1) {
                once += e.getKey().length();
            }
        }
        long upper = 0;
        byte[] buffer = new byte[8]; // no word is longer than 6 letters
        for (String w : words) {
            int n = w.length();
            w.getBytes(0, n, buffer, 0);
            for (int k = 0; k < n; k++) {
                byte c = buffer[k];
                if (c >= 'a' && c <= 'z') buffer[k] = (byte) (c - 32);
            }
            if (n >= 2 && buffer[0] == 'K' && buffer[1] == 'A') upper++;
        }
        System.out.println(words.size() + " " + counts.size() + " " + best + " " + once + " " + upper);
    }
}
