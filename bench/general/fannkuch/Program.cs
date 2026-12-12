// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fannkuch in C#, written as main.dovy is.

using System;

static class Program {
    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 7;
        int[] perm = new int[n], perm1 = new int[n], count = new int[n];
        for (int i = 0; i < n; i++) {
            perm1[i] = i;
        }
        long maxFlips = 0, checksum = 0, permCount = 0;
        int r = n;
        while (true) {
            while (r != 1) {
                count[r - 1] = r;
                r--;
            }
            Array.Copy(perm1, perm, n);
            long flips = 0;
            int k;
            while ((k = perm[0]) != 0) {
                for (int lo = 0, hi = k; lo < hi; lo++, hi--) {
                    int t = perm[lo];
                    perm[lo] = perm[hi];
                    perm[hi] = t;
                }
                flips++;
            }
            if (flips > maxFlips) {
                maxFlips = flips;
            }
            checksum += permCount % 2 == 0 ? flips : -flips;
            while (true) {
                if (r == n) {
                    Console.WriteLine($"{checksum} {maxFlips}");
                    return;
                }
                int first = perm1[0];
                for (int i = 0; i < r; i++) {
                    perm1[i] = perm1[i + 1];
                }
                perm1[r] = first;
                if (--count[r] > 0) {
                    break;
                }
                r++;
            }
            permCount++;
        }
    }
}
