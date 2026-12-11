<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fannkuch in PHP, written as main.dovy is.

$n = $argc > 1 ? (int)$argv[1] : 7;
$perm = array_fill(0, $n, 0);
$perm1 = range(0, $n - 1);
$count = array_fill(0, $n, 0);
$maxFlips = 0;
$checksum = 0;
$permCount = 0;
$r = $n;
while (true) {
    while ($r != 1) {
        $count[$r - 1] = $r;
        $r--;
    }
    for ($i = 0; $i < $n; $i++) {
        $perm[$i] = $perm1[$i];
    }
    $flips = 0;
    while (($k = $perm[0]) != 0) {
        for ($lo = 0, $hi = $k; $lo < $hi; $lo++, $hi--) {
            $t = $perm[$lo];
            $perm[$lo] = $perm[$hi];
            $perm[$hi] = $t;
        }
        $flips++;
    }
    if ($flips > $maxFlips) {
        $maxFlips = $flips;
    }
    $checksum += $permCount % 2 == 0 ? $flips : -$flips;
    while (true) {
        if ($r == $n) {
            echo $checksum, " ", $maxFlips, "\n";
            exit(0);
        }
        $first = $perm1[0];
        for ($i = 0; $i < $r; $i++) {
            $perm1[$i] = $perm1[$i + 1];
        }
        $perm1[$r] = $first;
        if (--$count[$r] > 0) {
            break;
        }
        $r++;
    }
    $permCount++;
}
