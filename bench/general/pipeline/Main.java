// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in Java, written as main.dovy is, with streams.

import java.util.ArrayList;
import java.util.List;

public class Main {
    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long x = 1;
        List<Long> xs = new ArrayList<>(size);
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            xs.add(x % 100000);
        }
        long result = 0;
        for (long round = 1; round <= 10; round++) {
            final long k = round;
            long r = xs.stream().map(v -> v * k + 1).filter(v -> v % 2 == 0).map(v -> v / 2)
                .reduce(0L, (a, b) -> (a + b) % 1000000007);
            result = (result + r) % 1000000007;
        }
        System.out.println(result);
    }
}
