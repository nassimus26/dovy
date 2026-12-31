// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in Java at its best: virtual threads and the standard blocking
// queue; a reader takes all that is waiting at once.

import java.util.ArrayDeque;
import java.util.concurrent.ArrayBlockingQueue;

class Main {
    static final Long END = Long.MIN_VALUE;

    interface Body {
        void run() throws InterruptedException;
    }

    static void start(Body body) {
        Thread.ofVirtual().start(() -> {
            try {
                body.run();
            } catch (InterruptedException e) {
                throw new RuntimeException(e);
            }
        });
    }

    static final class Reader {
        final ArrayBlockingQueue<Long> queue;
        final ArrayDeque<Long> taken = new ArrayDeque<>(64);

        Reader(ArrayBlockingQueue<Long> queue) {
            this.queue = queue;
        }

        long next() throws InterruptedException {
            Long v = taken.poll();
            if (v != null) return v;
            v = queue.take();
            queue.drainTo(taken);
            return v;
        }
    }

    public static void main(String[] args) throws Exception {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        var first = new ArrayBlockingQueue<Long>(64);
        var last = first;
        for (int s = 0; s < 4; s++) {
            var in = new Reader(last);
            var out = new ArrayBlockingQueue<Long>(64);
            start(() -> {
                for (long v; (v = in.next()) != END; ) out.put(v + 1);
                out.put(END);
            });
            last = out;
        }
        start(() -> {
            for (long i = 0; i < size; i++) first.put(i);
            first.put(END);
        });
        var reader = new Reader(last);
        long sum = 0;
        for (long v; (v = reader.next()) != END; ) sum += v;
        System.out.println(sum);
    }
}
