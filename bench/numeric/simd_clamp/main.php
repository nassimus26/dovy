<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping an array of numbers between two bounds, 200 times over, in PHP. It
// has no vectors; its floats have 64 bits.

function clampAll(array &$xs, float $lo, float $hi): void {
    $n = count($xs);
    for ($i = 0; $i < $n; $i++) {
        $x = $xs[$i];
        if ($x < $lo) $xs[$i] = $lo;
        elseif ($x > $hi) $xs[$i] = $hi;
    }
}

$n = $argc > 1 ? (int)$argv[1] : 1000;
$xs = [];
for ($i = 0; $i < $n; $i++) $xs[] = (float)($i % 23 - 11);
$total = 0.0;
for ($k = 0; $k < 200; $k++) {
    $bound = (float)(10 - $k % 10);
    clampAll($xs, -$bound, $bound);
    $total += $xs[$k % $n];
}
echo (int)$total, "\n", (int)array_sum($xs), "\n";
