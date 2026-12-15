// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Java, written as main.dovy is.

public class Main {
    static long distance(String a, String b) {
        String s = a.length() <= b.length() ? a : b;
        String t = a.length() <= b.length() ? b : a;
        int m = s.length(), n = t.length();
        long[] prev = new long[m + 1], curr = new long[m + 1];
        for (int j = 0; j <= m; j++) prev[j] = j;
        for (int i = 1; i <= n; i++) {
            curr[0] = i;
            char c = t.charAt(i - 1);
            for (int j = 1; j <= m; j++) {
                long cost = s.charAt(j - 1) == c ? 0 : 1;
                curr[j] = Math.min(Math.min(prev[j] + 1, curr[j - 1] + 1), prev[j - 1] + cost);
            }
            long[] tmp = prev; prev = curr; curr = tmp;
        }
        return prev[m];
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 60;
        String[] letters = {"a", "b", "c", "d"};
        java.util.ArrayList<String> words = new java.util.ArrayList<>();
        long x = 1;
        for (int k = 0; k < size; k++) {
            x = x * 48271 % 2147483647;
            long len = 8 + x % 57;
            StringBuilder w = new StringBuilder();
            for (long q = 0; q < len; q++) {
                x = x * 48271 % 2147483647;
                w.append(letters[(int) (x % 4)]);
            }
            words.add(w.toString());
        }
        long sum = 0, pairs = 0;
        for (int i = 0; i < words.size(); i++)
            for (int j = i + 1; j < words.size(); j++) {
                sum += distance(words.get(i), words.get(j));
                pairs++;
            }
        System.out.println(pairs + " " + sum);
    }
}
