// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Java at its best: every line written over one StringBuilder, and
// the field read where it is.

class Main {
    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        long total = 0, bytes = 0;
        StringBuilder line = new StringBuilder(64);
        for (long i = 0; i < size; i++) {
            line.setLength(0);
            line.append("item-").append(i).append(':').append(i * 7 % 1000);
            bytes += line.length();
            total += Long.parseLong(line, line.indexOf(":") + 1, line.length(), 10);
        }
        System.out.println(total + " " + bytes);
    }
}
