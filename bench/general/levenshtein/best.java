// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Java at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.
// Vectors come from `jdk.incubator.vector`.

import jdk.incubator.vector.IntVector;
import jdk.incubator.vector.VectorOperators;
import jdk.incubator.vector.VectorShuffle;
import jdk.incubator.vector.VectorSpecies;

class Main {
    static final VectorSpecies<Integer> S = IntVector.SPECIES_256;
    static final VectorShuffle<Integer> BY1 = VectorShuffle.fromValues(S, 0, 0, 1, 2, 3, 4, 5, 6);
    static final VectorShuffle<Integer> BY2 = VectorShuffle.fromValues(S, 0, 0, 0, 1, 2, 3, 4, 5);
    static final VectorShuffle<Integer> BY4 = VectorShuffle.fromValues(S, 0, 0, 0, 0, 0, 1, 2, 3);
    static final VectorShuffle<Integer> LAST = VectorShuffle.fromValues(S, 7, 7, 7, 7, 7, 7, 7, 7);
    static final int[] STEPS = {1, 2, 3, 4, 5, 6, 7, 8};

    // No word is longer than 64 letters; a row has room for whole vectors.
    static final int ROOM = 80;

    static long distance(byte[] a, byte[] b, int[] letters, int[] prev, int[] curr) {
        byte[] s = a.length <= b.length ? a : b;
        byte[] t = a.length <= b.length ? b : a;
        int m = s.length;
        for (int j = 0; j < m; j++) letters[j] = s[j];
        for (int j = 0; j <= m; j++) prev[j] = j;
        for (int i = 0; i < t.length; i++) {
            fromAbove(m, t[i], letters, prev, curr);
            curr[0] = i + 1;
            fromLeft(m, curr);
            int[] tmp = prev; prev = curr; curr = tmp;
        }
        return prev[m];
    }

    static void fromAbove(int m, int letter, int[] letters, int[] prev, int[] curr) {
        for (int j = 0; j < m; j += 8) {
            IntVector diagonal = IntVector.fromArray(S, prev, j);
            var changed = IntVector.fromArray(S, letters, j).compare(VectorOperators.NE, letter);
            IntVector up = IntVector.fromArray(S, prev, j + 1).add(1);
            up.min(diagonal.add(1, changed)).intoArray(curr, j + 1);
        }
    }

    // The smallest so far, plus one for each step from it, by steps of one,
    // two and four, then from the eight cells before.
    static void fromLeft(int m, int[] curr) {
        IntVector steps = IntVector.fromArray(S, STEPS, 0), left = IntVector.broadcast(S, curr[0]);
        for (int j = 1; j <= m; j += 8) {
            IntVector x = IntVector.fromArray(S, curr, j);
            x = x.min(x.rearrange(BY1).add(1));
            x = x.min(x.rearrange(BY2).add(2));
            x = x.min(x.rearrange(BY4).add(4));
            x = x.min(left.add(steps));
            x.intoArray(curr, j);
            left = x.rearrange(LAST);
        }
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 60;
        byte[] letters = {'a', 'b', 'c', 'd'};
        byte[][] words = new byte[size][];
        long x = 1;
        for (int k = 0; k < size; k++) {
            x = x * 48271 % 2147483647;
            byte[] w = new byte[(int) (8 + x % 57)];
            for (int q = 0; q < w.length; q++) {
                x = x * 48271 % 2147483647;
                w[q] = letters[(int) (x % 4)];
            }
            words[k] = w;
        }
        int[] row = new int[ROOM], prev = new int[ROOM], curr = new int[ROOM];
        long sum = 0, pairs = 0;
        for (int i = 0; i < words.length; i++)
            for (int j = i + 1; j < words.length; j++) {
                sum += distance(words[i], words[j], row, prev, curr);
                pairs++;
            }
        System.out.println(pairs + " " + sum);
    }
}
