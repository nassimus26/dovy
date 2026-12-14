// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in Java, written as main.dovy is: SIZE numbers split into
// four equal ranges, one platform thread each. A worker tests each of its
// numbers for primality by trial division and counts the primes per bucket
// in a HashMap of its own; the main thread joins them and merges the maps.

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;

public class Main {
    static final int WORKERS = 4;
    static final long BUCKETS = 5000;

    static boolean isPrime(long v) {
        if (v < 2) return false;
        if (v % 2 == 0) return v == 2;
        for (long d = 3; d * d <= v; d += 2)
            if (v % d == 0) return false;
        return true;
    }

    static HashMap<Long, Long> work(long lo, long hi) {
        HashMap<Long, Long> counts = new HashMap<>();
        for (long i = lo; i < hi; i++) {
            long x = (i + 1) * 2654435761L % 4294967291L;
            if (isPrime(x % 100000000L)) counts.merge(x % BUCKETS, 1L, Long::sum);
        }
        return counts;
    }

    public static void main(String[] args) throws InterruptedException {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        List<HashMap<Long, Long>> parts = new ArrayList<>();
        Thread[] threads = new Thread[WORKERS];
        for (int w = 0; w < WORKERS; w++) parts.add(null);
        for (int w = 0; w < WORKERS; w++) {
            final int k = w;
            threads[w] = new Thread(() -> parts.set(k, work(k * size / WORKERS, (k + 1) * size / WORKERS)));
            threads[w].start();
        }
        HashMap<Long, Long> merged = new HashMap<>();
        for (int w = 0; w < WORKERS; w++) {
            threads[w].join();
            for (var e : parts.get(w).entrySet()) merged.merge(e.getKey(), e.getValue(), Long::sum);
        }
        long primes = 0, best = 0, check = 0;
        for (long n : merged.values()) {
            primes += n;
            best = Math.max(best, n);
        }
        List<Long> keys = new ArrayList<>(merged.keySet());
        Collections.sort(keys);
        for (long key : keys) check = (check * 31 + key * merged.get(key)) % 1000000007L;
        System.out.println(merged.size() + " " + primes + " " + best + " " + check);
    }
}
