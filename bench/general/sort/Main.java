// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in Java, written as main.dovy is, with the standard stable sort.

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;

public class Main {
    record Record(long id, long score) {}

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long x = 1;
        List<Record> records = new ArrayList<>();
        List<Long> numbers = new ArrayList<>();
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            records.add(new Record(i, x % 1000));
            numbers.add(x);
        }
        List<Record> byScore = new ArrayList<>(records);
        byScore.sort(Comparator.comparingLong(Record::score));
        long check = 0;
        for (Record r : byScore) check = (check * 31 + r.id()) % 1000000007;
        List<Long> sorted = new ArrayList<>(numbers);
        Collections.sort(sorted);
        System.out.println(check + " " + sorted.get(0) + " " + sorted.get(size / 2) + " " + sorted.get(size - 1));
    }
}
