// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Java at its best: the records in an array sorted by the standard
// stable sort, the numbers in an array of long, without a box each.

import java.util.Arrays;
import java.util.Comparator;

class Main {
    record Record(long id, long score) {}

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long x = 1;
        Record[] records = new Record[size];
        long[] numbers = new long[size];
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            records[i] = new Record(i, x % 1000);
            numbers[i] = x;
        }
        Record[] byScore = records.clone();
        Arrays.sort(byScore, Comparator.comparingLong(Record::score));
        long check = 0;
        for (Record r : byScore) check = (check * 31 + r.id()) % 1000000007;
        long[] sorted = numbers.clone();
        Arrays.sort(sorted);
        System.out.println(check + " " + sorted[0] + " " + sorted[size / 2] + " " + sorted[size - 1]);
    }
}
