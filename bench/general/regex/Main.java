// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// regex in Java, written as main.dovy is, with a StringBuilder and
// java.util.regex.

import java.util.regex.Matcher;
import java.util.regex.Pattern;

public class Main {
    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        StringBuilder text = new StringBuilder();
        long x = 1;
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647L;
            long k = x % 7;
            if (k == 0) {
                text.append("user").append(x % 1000).append("@mail").append(x % 50).append(".example.com ");
            } else if (k == 1) {
                text.append("2026-12-").append(10 + x % 20).append(" ");
            } else if (k == 2) {
                text.append("call +33 6 ").append(1000 + x % 9000).append(" now ");
            } else {
                text.append("lorem ipsum dolor ").append(x % 100000).append(" sit amet ");
            }
        }
        String all = text.toString();
        long mails = 0, mailBytes = 0;
        Matcher m = Pattern.compile("[a-z0-9]+@[a-z0-9]+\\.[a-z.]+").matcher(all);
        while (m.find()) {
            mails++;
            mailBytes += m.group().length();
        }
        long days = 0;
        m = Pattern.compile("([0-9]{4})-([0-9]{2})-([0-9]{2})").matcher(all);
        while (m.find()) {
            days += Integer.parseInt(m.group(3));
        }
        long words = 0, digits = 0;
        m = Pattern.compile("(lorem|dolor|amet) ([0-9]+)").matcher(all);
        while (m.find()) {
            words++;
            digits += m.group(2).length();
        }
        System.out.println(all.length() + " " + mails + " " + mailBytes + " " + days + " " + words + " " + digits);
    }
}
