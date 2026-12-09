<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in PHP, written as main.dovy is. PHP has only 64-bit
// floats.

function dot(array $a, array $b): float {
    $sum = 0.0;
    $n = count($a);
    for ($i = 0; $i < $n; $i++) $sum += $a[$i] * $b[$i];
    return $sum;
}

ini_set('precision', '17');
$n = $argc > 1 ? (int)$argv[1] : 1000;
$a = [];
$b = [];
for ($i = 0; $i < $n; $i++) {
    $a[] = ($i % 7) * 0.5;
    $b[] = ($i % 5) * 0.25;
}
$total = 0.0;
for ($k = 0; $k < 200; $k++) $total += dot($a, $b);
echo $total, "\n";
