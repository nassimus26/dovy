// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in Java, written as main.dovy is: virtual threads and bounded
// blocking queues, with a sentinel for the end.

import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;

public class Main {
    static final long END = Long.MIN_VALUE;

    public static void main(String[] args) throws Exception {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        BlockingQueue<Long> first = new ArrayBlockingQueue<>(64);
        BlockingQueue<Long> last = first;
        for (int s = 0; s < 4; s++) {
            BlockingQueue<Long> in = last, out = new ArrayBlockingQueue<>(64);
            Thread.ofVirtual().start(() -> {
                try {
                    for (long v; (v = in.take()) != END; ) out.put(v + 1);
                    out.put(END);
                } catch (InterruptedException e) {
                    throw new RuntimeException(e);
                }
            });
            last = out;
        }
        Thread.ofVirtual().start(() -> {
            try {
                for (long i = 0; i < size; i++) first.put(i);
                first.put(END);
            } catch (InterruptedException e) {
                throw new RuntimeException(e);
            }
        });
        long sum = 0;
        for (long v; (v = last.take()) != END; ) sum += v;
        System.out.println(sum);
    }
}
