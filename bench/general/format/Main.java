// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in Java, written as main.dovy is: string concatenation, split,
// Long.parseLong.

public class Main {
    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        long total = 0, bytes = 0;
        for (long i = 0; i < size; i++) {
            String line = "item-" + i + ":" + (i * 7 % 1000);
            bytes += line.length();
            String[] fields = line.split(":");
            total += Long.parseLong(fields[1]);
        }
        System.out.println(total + " " + bytes);
    }
}
