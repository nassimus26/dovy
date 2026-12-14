// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in Java, written as main.dovy is: SIZE virtual threads, one per
// job, each computing the Collatz length of its number and putting it on
// an ArrayBlockingQueue of 1024, while the main thread takes every result.

import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;

public class Main {
    static long collatz(long n) {
        long steps = 0;
        while (n != 1) {
            n = n % 2 == 0 ? n / 2 : 3 * n + 1;
            steps++;
        }
        return steps;
    }

    public static void main(String[] args) throws InterruptedException {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        BlockingQueue<Long> results = new ArrayBlockingQueue<>(1024);
        Thread spawner = Thread.ofVirtual().start(() -> {
            for (long i = 0; i < size; i++) {
                long n = i + 1;
                Thread.ofVirtual().start(() -> {
                    try {
                        results.put(collatz(n));
                    } catch (InterruptedException e) {
                        Thread.currentThread().interrupt();
                    }
                });
            }
        });
        long total = 0, longest = 0;
        for (long i = 0; i < size; i++) {
            long steps = results.take();
            total += steps;
            longest = Math.max(longest, steps);
        }
        spawner.join();
        System.out.println(total + " " + longest);
    }
}
