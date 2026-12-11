<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in PHP, written as main.dovy is, with three arrays.

$n = $argc > 1 ? (int)$argv[1] : 20;
$a = [];
$b = [];
$c = [];
for ($i = 0; $i < $n * $n; $i++) {
    $a[] = (float)($i % 7 + 1);
    $b[] = (float)($i % 5 - 1);
    $c[] = 0.0;
}
for ($i = 0; $i < $n; $i++) {
    for ($k = 0; $k < $n; $k++) {
        $x = $a[$i * $n + $k];
        for ($j = 0; $j < $n; $j++) {
            $c[$i * $n + $j] = $c[$i * $n + $j] + $x * $b[$k * $n + $j];
        }
    }
}
$sum = 0.0;
$trace = 0.0;
foreach ($c as $v) {
    $sum += $v;
}
for ($i = 0; $i < $n; $i++) {
    $trace += $c[$i * $n + $i];
}
echo (int)$sum, " ", (int)$trace, "\n";
