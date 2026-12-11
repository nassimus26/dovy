<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of small integers in PHP, written as
// main.dovy is. PHP has only 64-bit integers.

function dot(array $a, array $b): int {
    $sum = 0;
    $n = count($a);
    for ($i = 0; $i < $n; $i++) $sum += $a[$i] * $b[$i];
    return $sum;
}

$n = $argc > 1 ? (int)$argv[1] : 1000;
$a = [];
$b = [];
for ($i = 0; $i < $n; $i++) {
    $a[] = $i % 251 - 125;
    $b[] = $i % 241 - 120;
}
$total = 0;
for ($k = 0; $k < 1000; $k++) $total += dot($a, $b);
echo $total, "\n";
