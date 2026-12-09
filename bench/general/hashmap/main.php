<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in PHP, written as main.dovy is, with an array as the map.

$size = $argc > 1 ? (int)$argv[1] : 1000;
$range = intdiv($size, 2) + 1;
$counts = [];
$x = 1;
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $k = $x % $range;
    $counts[$k] = ($counts[$k] ?? 0) + 1;
}
$hits = 0;
$total = 0;
for ($k = 0; $k < $range; $k++) {
    if (isset($counts[$k])) {
        $hits++;
        $total += $counts[$k] * $k % 1000;
    }
}
echo count($counts), " ", $hits, " ", $total, "\n";
