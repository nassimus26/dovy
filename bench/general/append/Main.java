// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Java, written as main.dovy is, with a StringBuilder: `+=` on
// a Java String copies the whole text each time, and Java programs do not
// grow a text that way.

public class Main {
    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < size; i++) {
            b.append("x" + i + ",");
        }
        String text = b.toString();
        long sevens = 0;
        for (int i = 0; i < text.length(); i++) {
            if (text.charAt(i) == '7') sevens++;
        }
        System.out.println(text.length() + " " + sevens);
    }
}
